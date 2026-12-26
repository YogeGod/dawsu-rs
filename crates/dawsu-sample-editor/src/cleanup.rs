//! Core Phase D1 hitsound cleanup DSP pipeline.

use crate::dynamics::{apply_compressor, apply_transient_shaper};
use crate::eq::apply_filters_and_eq;
use crate::layer::blend_layers;
use crate::pitch_time::apply_pitch_and_time;
use crate::recipe::{FadeCurve, NormalizeMode, SampleEditRecipe};
use crate::resample::{SampleEditError, sanitize_and_prepare};
use dawsu_audio::{AudioClip, true_peak_4x_interleaved};

/// Leading silence detection threshold: -60 dBFS.
const LEADING_SILENCE_LINEAR: f32 = 0.001;
/// Zero-crossing snap search radius (ms).
const ZERO_CROSS_RADIUS_MS: f64 = 5.0;
/// osu! Ranking Criteria safe true-peak ceiling: -0.3 dBTP.
pub const OSU_SAFE_TRUE_PEAK_DB: f32 = -0.3;
/// Linear ceiling corresponding to -0.3 dBTP.
const OSU_SAFE_TRUE_PEAK_LINEAR: f32 = 0.966_050_87;
/// Silence warning threshold: -90 dBFS.
const SILENT_OUTPUT_LINEAR: f32 = 3.162_277_7e-5;

/// Measured audio statistics for a rendered sample.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SampleMetrics {
    pub sample_peak_db: f32,
    pub true_peak_dbtp: f32,
    pub rms_db: f32,
    pub duration_ms: f64,
    pub frames: usize,
    pub sample_rate: u32,
    pub channels: usize,
    pub is_silent: bool,
    pub was_downsampled: bool,
    pub was_downmixed: bool,
    pub trim_start_frame: usize,
    pub trim_end_frame: usize,
    pub comp_peak_gr_db: f32,
}

/// Intermediate output of `render_pre_fx` (Stages 0–9), ready for optional VST3 insert processing
/// before `finalize_post_fx` (Stages 10–12).
#[derive(Debug, Clone)]
pub struct PreFxSample {
    pub clip: AudioClip,
    pub layer_b_aligned: Option<AudioClip>,
    pub was_downsampled: bool,
    pub was_downmixed: bool,
    pub trim_start_frame: usize,
    pub trim_end_frame: usize,
    pub comp_peak_gr_db: f32,
}

/// Output of `render_sample` / `render_sample_with_layer`: processed `AudioClip`, measured metrics,
/// and optional aligned Layer B clip for waveform overlay.
#[derive(Debug, Clone)]
pub struct RenderedSample {
    pub clip: AudioClip,
    pub metrics: SampleMetrics,
    pub layer_b_aligned: Option<AudioClip>,
}

/// Runs the full offline sample editing pipeline (Cleanup D1 + Pitch/EQ/Dynamics D2 + Layer B D3).
pub fn render_sample(source: &AudioClip, recipe: &SampleEditRecipe) -> Result<RenderedSample, SampleEditError> {
    render_sample_with_layer(source, None, recipe)
}

/// Runs the full offline sample editing pipeline with an optional Layer B clip (without external VST3 FX).
pub fn render_sample_with_layer(source: &AudioClip, layer_b: Option<&AudioClip>, recipe: &SampleEditRecipe) -> Result<RenderedSample, SampleEditError> {
    let pre = render_pre_fx(source, layer_b, recipe)?;
    Ok(finalize_post_fx(pre, None, recipe))
}

/// Runs Stages 0–9 of the offline sample editing pipeline:
/// 0. Sanitize A (<= 30 s, <= 2 ch, <= 48 kHz Kaiser-sinc)
/// 1. Leading-silence trim + manual trim + ±5 ms stereo zero-crossing snap
/// 2. Reverse
/// 3. Pitch transpose & time stretch (signalsmith-stretch, identity bypass when unchanged)
/// 4. Layer B blend (Kaiser-sinc rate match, -100..+100 ms offset, gain/invert/mute/solo)
/// 5. DC offset remove (strictly before fades & EQ)
/// 6. PRE 12/24 dB/oct HP/LP cut filters & 4-band RBJ Parametric EQ
/// 7. Dual-envelope transient/punch shaper
/// 8. Single-band feed-forward compressor (+ peak gain reduction metric)
/// 9. Fade-In / Fade-Out (runs after DC/EQ/dynamics so endpoints stay exact 0.0)
pub fn render_pre_fx(source: &AudioClip, layer_b: Option<&AudioClip>, recipe: &SampleEditRecipe) -> Result<PreFxSample, SampleEditError> {
    let prepared = sanitize_and_prepare(source)?;
    let recipe = recipe.sanitized();
    let sr = prepared.clip.sample_rate;
    let ch = prepared.clip.channels;
    let total_frames = prepared.clip.samples.len() / ch;

    let (mut start_frame, mut end_frame) = compute_trim_bounds(&prepared.clip, &recipe);
    if recipe.zero_cross_snap {
        let radius = ((ZERO_CROSS_RADIUS_MS * sr as f64) / 1000.0).round() as usize;
        if start_frame > 0 {
            start_frame = snap_to_zero_crossing(&prepared.clip.samples, ch, total_frames, start_frame, radius, 0, end_frame.saturating_sub(1));
        }
        if end_frame < total_frames {
            end_frame = snap_to_zero_crossing(&prepared.clip.samples, ch, total_frames, end_frame, radius, start_frame + 1, total_frames);
        }
    }
    if end_frame <= start_frame {
        end_frame = (start_frame + 1).min(total_frames);
        start_frame = end_frame.saturating_sub(1);
    }

    let mut samples = prepared.clip.samples[start_frame * ch..end_frame * ch].to_vec();
    let trim_frames = samples.len() / ch;

    // 2. Reverse (frame-wise, preserving channel interleaving).
    if recipe.reverse && trim_frames > 1 {
        for i in 0..(trim_frames / 2) {
            let j = trim_frames - 1 - i;
            for c in 0..ch {
                samples.swap(i * ch + c, j * ch + c);
            }
        }
    }

    let stretched =
        apply_pitch_and_time(AudioClip { samples, channels: ch, sample_rate: sr }, recipe.pitch_semitones, recipe.pitch_cents, recipe.time_stretch)?;

    let blended = blend_layers(stretched, layer_b, &recipe.layer_b)?;
    let mut samples = blended.clip.samples;
    let ch = blended.clip.channels;
    let sr = blended.clip.sample_rate;
    let out_frames = samples.len() / ch;

    if recipe.dc_remove && out_frames > 0 {
        remove_dc_offset(&mut samples, ch, out_frames);
    }

    apply_filters_and_eq(&mut samples, ch, sr, &recipe);

    apply_transient_shaper(&mut samples, ch, sr, recipe.transient_attack, recipe.transient_sustain);

    let comp_metrics = apply_compressor(&mut samples, ch, sr, &recipe);

    let fade_in_frames = ((f64::from(recipe.fade_in_ms) * sr as f64) / 1000.0).round() as usize;
    let fade_out_frames = ((f64::from(recipe.fade_out_ms) * sr as f64) / 1000.0).round() as usize;
    apply_fade_in(&mut samples, ch, out_frames, fade_in_frames, recipe.fade_in_curve);
    apply_fade_out(&mut samples, ch, out_frames, fade_out_frames, recipe.fade_out_curve);

    Ok(PreFxSample {
        clip: AudioClip { samples, channels: ch, sample_rate: sr },
        layer_b_aligned: blended.layer_b_aligned,
        was_downsampled: prepared.was_downsampled,
        was_downmixed: prepared.was_downmixed,
        trim_start_frame: start_frame,
        trim_end_frame: end_frame,
        comp_peak_gr_db: comp_metrics.peak_gr_db,
    })
}

/// Runs Stages 10–12 (Gain dB, Normalize, Safety True-Peak Limiter, NaN/Inf sanitize, Metrics)
/// on `processed_clip` (if VST3 FX ran) or `pre.clip`.
pub fn finalize_post_fx(pre: PreFxSample, processed_clip: Option<AudioClip>, recipe: &SampleEditRecipe) -> RenderedSample {
    let recipe = recipe.sanitized();
    let AudioClip { mut samples, channels: ch, sample_rate: sr } = processed_clip.unwrap_or(pre.clip);
    let ch = ch.max(1);
    let out_frames = samples.len() / ch;
    for s in &mut samples {
        if !s.is_finite() {
            *s = 0.0;
        }
    }

    // 10. Gain dB + Peak / TruePeak Normalize.
    if recipe.gain_db.abs() > 1e-4 {
        let gain = db_to_linear(recipe.gain_db);
        for s in &mut samples {
            *s *= gain;
        }
    }
    match recipe.normalize_mode {
        NormalizeMode::Off => {}
        NormalizeMode::Peak => {
            let peak = sample_peak(&samples);
            if peak > SILENT_OUTPUT_LINEAR {
                let target = db_to_linear(recipe.normalize_target_db);
                let scale = target / peak;
                for s in &mut samples {
                    *s *= scale;
                }
            }
        }
        NormalizeMode::TruePeakOsuSafe => {
            let target_db = recipe.normalize_target_db.min(OSU_SAFE_TRUE_PEAK_DB);
            let target = db_to_linear(target_db);
            let tp = true_peak_4x_interleaved(&samples, ch, 0, out_frames);
            if tp > SILENT_OUTPUT_LINEAR {
                let scale = target / tp;
                for s in &mut samples {
                    *s *= scale;
                }
                // Second refinement pass in case scaling pushed sample peak across the 0.65 FIR gate.
                let tp2 = true_peak_4x_interleaved(&samples, ch, 0, out_frames);
                if tp2 > target && tp2 > SILENT_OUTPUT_LINEAR {
                    let refine = target / tp2;
                    for s in &mut samples {
                        *s *= refine;
                    }
                }
            }
        }
    }

    // 11. Safety True-Peak Limiter (<= -0.3 dBTP).
    if recipe.safety_limiter {
        apply_safety_limiter(&mut samples, ch, out_frames, OSU_SAFE_TRUE_PEAK_LINEAR);
    }

    // 12. Final NaN/Inf sanitize and measure metrics.
    for s in &mut samples {
        if !s.is_finite() {
            *s = 0.0;
        }
    }

    let sp = sample_peak(&samples);
    let tp = true_peak_4x_interleaved(&samples, ch, 0, out_frames);
    let rms = compute_rms(&samples);
    let clip = AudioClip { samples, channels: ch, sample_rate: sr };
    let metrics = SampleMetrics {
        sample_peak_db: linear_to_db(sp),
        true_peak_dbtp: linear_to_db(tp),
        rms_db: linear_to_db(rms),
        duration_ms: clip.duration_ms(),
        frames: out_frames,
        sample_rate: sr,
        channels: ch,
        is_silent: sp < SILENT_OUTPUT_LINEAR,
        was_downsampled: pre.was_downsampled,
        was_downmixed: pre.was_downmixed,
        trim_start_frame: pre.trim_start_frame,
        trim_end_frame: pre.trim_end_frame,
        comp_peak_gr_db: pre.comp_peak_gr_db,
    };
    RenderedSample { clip, metrics, layer_b_aligned: pre.layer_b_aligned }
}

fn compute_trim_bounds(clip: &AudioClip, recipe: &SampleEditRecipe) -> (usize, usize) {
    let ch = clip.channels.max(1);
    let sr = clip.sample_rate.max(1) as f64;
    let total_frames = clip.samples.len() / ch;

    let mut start = ((f64::from(recipe.trim_start_ms) * sr) / 1000.0).round() as usize;
    let end = match recipe.trim_end_ms {
        Some(ms) => (((f64::from(ms) * sr) / 1000.0).round() as usize).min(total_frames),
        None => total_frames,
    };

    // No margin: Mapset Verifier shows half a ms as a delay. A few frames are the wave's own start.
    let audible = |f: &usize| clip.samples[f * ch..(f + 1) * ch].iter().any(|s| s.abs() >= LEADING_SILENCE_LINEAR);
    if recipe.remove_leading_silence
        && let Some(first) = (start..end).find(audible)
        && first > start + dawsu_audio::hit_start::ON_TIME_FRAMES
    {
        start = first;
    }

    let start = start.min(total_frames.saturating_sub(1));
    let end = end.max(start + 1).min(total_frames);
    (start, end)
}

fn snap_to_zero_crossing(samples: &[f32], channels: usize, total_frames: usize, target: usize, radius: usize, min_frame: usize, max_frame: usize) -> usize {
    if total_frames < 2 || radius == 0 {
        return target.clamp(min_frame, max_frame);
    }
    let lo = target.saturating_sub(radius).max(min_frame);
    let hi = target.saturating_add(radius).min(max_frame).min(total_frames.saturating_sub(1));
    if lo > hi {
        return target.clamp(min_frame, max_frame);
    }

    let mut best_frame = target.clamp(lo, hi);
    let mut best_score = f32::INFINITY;
    for f in lo..=hi {
        let base = f * channels;
        let mut mag_sum = 0.0_f32;
        let mut any_cross = false;
        for c in 0..channels {
            let cur = samples[base + c];
            mag_sum += cur.abs();
            if f > 0 {
                let prev = samples[(f - 1) * channels + c];
                if (prev <= 0.0 && cur >= 0.0) || (prev >= 0.0 && cur <= 0.0) {
                    any_cross = true;
                }
            }
        }
        // Prefer actual zero crossings, breaking ties by amplitude then distance from user target.
        let dist_penalty = (f.abs_diff(target) as f32) * 1e-4;
        let cross_bonus = if any_cross { 0.0 } else { 0.5 };
        let score = cross_bonus + mag_sum + dist_penalty;
        if score < best_score {
            best_score = score;
            best_frame = f;
        }
    }
    best_frame
}

fn remove_dc_offset(samples: &mut [f32], channels: usize, frames: usize) {
    for c in 0..channels {
        let mut sum = 0.0_f64;
        for f in 0..frames {
            sum += f64::from(samples[f * channels + c]);
        }
        let mean = (sum / frames as f64) as f32;
        for f in 0..frames {
            samples[f * channels + c] -= mean;
        }
    }
}

fn apply_fade_in(samples: &mut [f32], channels: usize, frames: usize, fade_frames: usize, curve: FadeCurve) {
    let n = fade_frames.min(frames);
    if n == 0 {
        return;
    }
    if n == 1 {
        for s in samples.iter_mut().take(channels) {
            *s = 0.0;
        }
        return;
    }
    let denom = (n - 1) as f32;
    for f in 0..n {
        let g = if f == 0 { 0.0 } else { curve.eval(f as f32 / denom) };
        let base = f * channels;
        for c in 0..channels {
            samples[base + c] *= g;
        }
    }
}

fn apply_fade_out(samples: &mut [f32], channels: usize, frames: usize, fade_frames: usize, curve: FadeCurve) {
    let n = fade_frames.min(frames);
    if n == 0 {
        return;
    }
    if n == 1 {
        let base = (frames - 1) * channels;
        for c in 0..channels {
            samples[base + c] = 0.0;
        }
        return;
    }
    let start = frames - n;
    let denom = (n - 1) as f32;
    for i in 0..n {
        let f = start + i;
        let g = if i == n - 1 { 0.0 } else { curve.eval((n - 1 - i) as f32 / denom) };
        let base = f * channels;
        for c in 0..channels {
            samples[base + c] *= g;
        }
    }
}

fn apply_safety_limiter(samples: &mut [f32], channels: usize, frames: usize, ceiling: f32) {
    if frames == 0 || ceiling <= 0.0 {
        return;
    }
    // First apply transparent soft-clipping for any hard overs above ceiling,
    // then verify true peak with 4x BS.1770 oversampling and scale down if inter-sample peaks exceed ceiling.
    let knee = ceiling * 0.92;
    let span = (ceiling - knee).max(1e-5);
    for s in samples.iter_mut() {
        let a = s.abs();
        if a > knee {
            let excess = (a - knee) / span;
            let shaped = knee + span * excess.tanh();
            *s = shaped.copysign(*s);
        }
    }
    let tp = true_peak_4x_interleaved(samples, channels, 0, frames);
    if tp > ceiling && tp.is_finite() {
        let scale = (ceiling * 0.999) / tp;
        for s in samples.iter_mut() {
            *s *= scale;
        }
    }
}

fn sample_peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0_f32, |m, &s| if s.is_finite() { m.max(s.abs()) } else { m })
}

fn compute_rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f64 = samples.iter().map(|&s| if s.is_finite() { f64::from(s) * f64::from(s) } else { 0.0 }).sum();
    (sum_sq / samples.len() as f64).sqrt() as f32
}

pub fn db_to_linear(db: f32) -> f32 {
    10.0_f32.powf(db / 20.0)
}

pub fn linear_to_db(linear: f32) -> f32 {
    if !linear.is_finite() || linear <= 1e-6 { -120.0 } else { 20.0 * linear.log10() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shown_true_peak_counts_what_lies_between_the_samples_of_a_quiet_sound() {
        // A sine of 0.8 whose samples all lie at 0.57, between its peaks.
        let samples = (0..128).map(|i| ((f64::from(i) * std::f64::consts::FRAC_PI_2) + std::f64::consts::FRAC_PI_4).sin() as f32 * 0.8).collect();
        let clip = AudioClip { samples, channels: 1, sample_rate: 48_000 };
        let shown = render_sample(&clip, &SampleEditRecipe { safety_limiter: false, ..Default::default() }).unwrap().metrics;
        assert!((shown.sample_peak_db + 4.95).abs() < 0.05, "sample peak {}", shown.sample_peak_db);
        assert!((shown.true_peak_dbtp + 1.9).abs() < 0.15, "true peak {} dBTP", shown.true_peak_dbtp);
    }
}

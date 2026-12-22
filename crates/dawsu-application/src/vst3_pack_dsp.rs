//! DSP shaping, per-instrument layering gain, envelope/trim, normalization, and waveform preview
//! math for VST3 hitsound packs (`vst3_pack.rs`).

use crate::bounce_plan::{self, SILENT_PEAK_THRESHOLD};
use dawsu_audio_instruments::bounce::relative_tail_threshold;

/// Minimum per-instrument gain in dB.
pub const GAIN_DB_MIN: f32 = -24.0;
/// Maximum per-instrument gain in dB.
pub const GAIN_DB_MAX: f32 = 12.0;
/// Maximum manual start offset trimmed after optional leading-silence trim (ms).
pub const START_OFFSET_MAX_MS: u32 = 500;
/// Minimum allowed sample max-length cap (ms).
pub const MAX_LENGTH_MIN_MS: u32 = 50;
/// Maximum allowed sample max-length cap (ms): as long as the offline renderer records.
pub const MAX_LENGTH_MAX_MS: u32 = 10_000;
/// Default sample max-length cap (ms), matching `PACK_MAX_MS`.
pub const DEFAULT_MAX_LENGTH_MS: u32 = super::PACK_MAX_MS;
/// Maximum fade-in duration (ms).
pub const FADE_IN_MAX_MS: u32 = 200;
/// Maximum fade-out duration (ms).
pub const FADE_OUT_MAX_MS: u32 = 1_000;
/// Default anti-click fade-out duration (ms).
pub const DEFAULT_FADE_OUT_MS: u32 = 10;
/// Fade-out of a sound still ringing at the default length limit, when length and fade are untouched (ms).
const RINGING_FADE_OUT_MS: u32 = 250;
/// Minimum normalization target ceiling (dBFS).
pub const TARGET_PEAK_MIN_DBFS: f32 = -12.0;
/// Maximum normalization target ceiling (dBFS).
pub const TARGET_PEAK_MAX_DBFS: f32 = 0.0;
/// Default normalization target ceiling (dBFS).
pub const DEFAULT_TARGET_PEAK_DBFS: f32 = -1.0;
/// Leading-silence auto-trim threshold (`-60 dBFS`).
pub const AUTO_TRIM_LEADING_THRESHOLD: f32 = 0.001;
/// Quietest tail counted as audible (`-80 dBFS`), as the offline renderer's floor.
const TAIL_FLOOR: f32 = 1e-4;
/// Number of waveform preview bars extracted for the Sample Editor canvas.
pub const PREVIEW_WAVEFORM_BARS: usize = 64;

/// One instrument layer rendered and mixed into a [`super::PackFile`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PackLayer {
    /// Zero-based MIDI channel (GM drums: 9).
    pub channel: u8,
    /// MIDI pitch (`0..=127`).
    pub note: u8,
    /// MIDI velocity (`1..=127`).
    pub velocity: u8,
    /// Per-instrument gain in dB (`-24.0..=12.0`, default `0.0`), applied before layering.
    pub gain_db: f32,
}

impl PackLayer {
    /// Layer render signature `(channel, note, velocity)` independent of post-render DSP gain.
    pub const fn render_key(self) -> (u8, u8, u8) {
        (self.channel, self.note, self.velocity)
    }
}

/// Envelope and trim parameters shared across all layers targeting the same output file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PackSampleSettings {
    /// Trim leading silence below `-60 dBFS` before applying `start_offset_ms`.
    pub auto_trim_silence: bool,
    /// Manual start offset trimmed after optional leading-silence trim (`0..=500` ms).
    pub start_offset_ms: u32,
    /// Maximum length cap (`50..=10_000` ms, default `10_000`).
    pub max_length_ms: u32,
    /// Linear fade-in duration (`0..=200` ms, default `0`).
    pub fade_in_ms: u32,
    /// Linear fade-out duration (`0..=1_000` ms, default `10`).
    pub fade_out_ms: u32,
    /// Sample Editor bands in dB. All zero bypasses EQ.
    pub eq_db: [i8; 4],
    /// Print the Sample Editor compressor at its default settings.
    pub compressor: bool,
}

impl Default for PackSampleSettings {
    fn default() -> Self {
        Self {
            auto_trim_silence: false,
            start_offset_ms: 0,
            max_length_ms: DEFAULT_MAX_LENGTH_MS,
            fade_in_ms: 0,
            fade_out_ms: DEFAULT_FADE_OUT_MS,
            eq_db: [0; 4],
            compressor: false,
        }
    }
}

impl PackSampleSettings {
    /// Returns a copy with all fields clamped to their valid DSP ranges.
    pub fn clamped(self) -> Self {
        Self {
            eq_db: self.eq_db.map(|gain| gain.clamp(-12, 12)),
            compressor: self.compressor,
            auto_trim_silence: self.auto_trim_silence,
            start_offset_ms: self.start_offset_ms.min(START_OFFSET_MAX_MS),
            max_length_ms: self.max_length_ms.clamp(MAX_LENGTH_MIN_MS, MAX_LENGTH_MAX_MS),
            fade_in_ms: self.fade_in_ms.min(FADE_IN_MAX_MS),
            fade_out_ms: self.fade_out_ms.min(FADE_OUT_MAX_MS),
        }
    }
}

impl PackSampleSettings {
    /// The fade-out the sound gets: a longer one when it still rings at the limit and the mapper
    /// left length and fade alone.
    pub fn applied_fade_out_ms(self, cut: bool) -> u32 {
        let untouched = self.max_length_ms == DEFAULT_MAX_LENGTH_MS && self.fade_out_ms == DEFAULT_FADE_OUT_MS;
        if cut && untouched { RINGING_FADE_OUT_MS } else { self.fade_out_ms }
    }
}

/// Pack-wide normalization strategy applied when shaping output files.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PackNormalizeMode {
    /// Normalize each shaped output file to `target_peak_dbfs`, then apply its loudness gain.
    #[default]
    PerSampleThenGain,
    /// Apply per-instrument gain and shape every file, then uniformly normalize across the whole kit.
    WholeKit,
    /// Apply per-instrument gain and shape every file with no automatic normalization.
    Off,
}

impl PackNormalizeMode {
    pub const ALL: [Self; 3] = [Self::PerSampleThenGain, Self::WholeKit, Self::Off];

    pub const fn label(self) -> &'static str {
        match self {
            Self::PerSampleThenGain => "Per-sample + Gain",
            Self::WholeKit => "Whole-kit",
            Self::Off => "Off",
        }
    }
}

/// Pack-level normalization settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PackExportSettings {
    pub normalize_mode: PackNormalizeMode,
    /// Sample-peak ceiling in dBFS (`-12.0..=0.0`, default `-1.0`).
    pub target_peak_dbfs: f32,
}

impl Default for PackExportSettings {
    fn default() -> Self {
        Self { normalize_mode: PackNormalizeMode::PerSampleThenGain, target_peak_dbfs: DEFAULT_TARGET_PEAK_DBFS }
    }
}

/// Shaped audio and metering data for the Sample Editor preview canvas and edited audition.
#[derive(Debug, Clone, PartialEq)]
pub struct PackPreviewClip {
    pub waveform_peaks: Vec<f32>,
    pub peak_dbfs: f32,
    pub rms_dbfs: f32,
    pub duration_ms: u32,
    pub pcm_stereo: Vec<f32>,
    pub silent: bool,
    /// The fade-out that was applied (`PackSampleSettings::applied_fade_out_ms`).
    pub fade_out_ms: u32,
}

/// Shaped output clips for all files in a pack along with the indices of any silent files.
#[derive(Debug, Clone, PartialEq)]
pub struct ShapedPack {
    pub clips: Vec<Vec<f32>>,
    pub silent_indices: Vec<usize>,
    /// Files whose audible tail the length limit cut.
    pub cut_indices: Vec<usize>,
}

/// Clamps a dB gain to `[GAIN_DB_MIN, GAIN_DB_MAX]`, treating non-finite values as `0.0`.
pub fn clamp_gain_db(db: f32) -> f32 {
    if db.is_finite() { db.clamp(GAIN_DB_MIN, GAIN_DB_MAX) } else { 0.0 }
}

/// Clamps a normalization ceiling to `[TARGET_PEAK_MIN_DBFS, TARGET_PEAK_MAX_DBFS]`.
pub fn clamp_target_peak_dbfs(dbfs: f32) -> f32 {
    if dbfs.is_finite() { dbfs.clamp(TARGET_PEAK_MIN_DBFS, TARGET_PEAK_MAX_DBFS) } else { DEFAULT_TARGET_PEAK_DBFS }
}

/// Converts decibels to linear amplitude gain (`NaN`/`Inf` -> `1.0`).
pub fn db_to_linear(db: f32) -> f32 {
    if db.is_finite() { 10.0f32.powf(db / 20.0) } else { 1.0 }
}

/// Converts linear amplitude to dBFS (`<= 0` or non-finite -> `-inf`).
pub fn linear_to_dbfs(linear: f32) -> f32 {
    if linear.is_finite() && linear > 0.0 { 20.0 * linear.log10() } else { f32::NEG_INFINITY }
}

/// Ensures stereo pair alignment and replaces any `NaN`/`Inf` samples with `0.0`.
pub fn sanitize_stereo(stereo: &mut Vec<f32>) {
    if !stereo.len().is_multiple_of(2) {
        stereo.pop();
    }
    for s in stereo.iter_mut() {
        if !s.is_finite() {
            *s = 0.0;
        }
    }
}

/// Peak absolute sample amplitude across an interleaved stereo buffer (ignoring non-finite values).
pub fn clip_peak(stereo: &[f32]) -> f32 {
    stereo.iter().fold(0.0f32, |acc, &s| if s.is_finite() { acc.max(s.abs()) } else { acc })
}

/// RMS amplitude across an interleaved stereo buffer (treating non-finite values as `0.0`).
pub fn clip_rms(stereo: &[f32]) -> f32 {
    if stereo.is_empty() {
        return 0.0;
    }
    let sum_sq: f64 = stereo
        .iter()
        .map(|&s| {
            let v = if s.is_finite() { f64::from(s) } else { 0.0 };
            v * v
        })
        .sum();
    (sum_sq / stereo.len() as f64).sqrt() as f32
}

/// Replaces any non-finite samples with `0.0` and clamps every sample to `[-1.0, 1.0]`.
fn sanitize_and_clamp(stereo: &mut [f32]) {
    for s in stereo.iter_mut() {
        *s = if s.is_finite() { s.clamp(-1.0, 1.0) } else { 0.0 };
    }
}

/// Mixes raw per-layer interleaved stereo buffers using `gains_linear`, sanitizing non-finite
/// inputs and outputs to `0.0` without prematurely clipping headroom before normalization.
pub fn mix_layers(raw_layers: &[Vec<f32>], gains_linear: &[f32]) -> Vec<f32> {
    let max_len = raw_layers.iter().map(|c| c.len() & !1).max().unwrap_or(0);
    let mut out = vec![0.0f32; max_len];
    for (clip, &raw_gain) in raw_layers.iter().zip(gains_linear) {
        let gain = if raw_gain.is_finite() { raw_gain } else { 0.0 };
        let len = clip.len() & !1;
        for (dst, &raw_sample) in out[..len].iter_mut().zip(&clip[..len]) {
            let sample = if raw_sample.is_finite() { raw_sample } else { 0.0 };
            let sum = *dst + sample * gain;
            *dst = if sum.is_finite() { sum } else { 0.0 };
        }
    }
    out
}

/// Applies auto-trim leading silence, start offset, max length cap, fade-in, and fade-out to an
/// interleaved stereo clip in place.
pub fn apply_envelope_and_trim(clip: &mut Vec<f32>, sample_rate: u32, settings: PackSampleSettings) {
    trim_and_fade(clip, sample_rate, settings);
}

fn trim_and_fade(clip: &mut Vec<f32>, sample_rate: u32, settings: PackSampleSettings) -> bool {
    sanitize_stereo(clip);
    let s = settings.clamped();
    let rate = f64::from(sample_rate.max(1));
    let total_frames = clip.len() / 2;
    if total_frames == 0 {
        return false;
    }
    // Raw clips end where they fall silent, so one that fills the render was still ringing (10 ms slack).
    let render_full = total_frames as f64 >= rate * (f64::from(MAX_LENGTH_MAX_MS) - 10.0) / 1000.0;

    if s.auto_trim_silence
        && let Some(first_audible) =
            (0..total_frames).find(|&f| clip[f * 2].abs() >= AUTO_TRIM_LEADING_THRESHOLD || clip[f * 2 + 1].abs() >= AUTO_TRIM_LEADING_THRESHOLD)
        && first_audible > 0
    {
        clip.drain(..first_audible * 2);
    }

    if s.start_offset_ms > 0 {
        let offset_frames = ((f64::from(s.start_offset_ms) / 1000.0) * rate).round() as usize;
        let drop_frames = offset_frames.min(clip.len() / 2);
        if drop_frames > 0 {
            clip.drain(..drop_frames * 2);
        }
    }

    let max_frames = ((f64::from(s.max_length_ms) / 1000.0) * rate).round() as usize;
    // Inspect the discarded signal before the end fade masks the cut. Audible is relative to the
    // sound's own peak: the pack is normalized afterwards, which lifts a quiet cymbal's tail.
    let audible = relative_tail_threshold(clip, AUTO_TRIM_LEADING_THRESHOLD, TAIL_FLOOR);
    let frames = clip.len() / 2;
    let end = if render_full && max_frames >= frames {
        // Nothing is discarded here: the renderer itself stopped. Look past its 3 ms closing fade.
        frames.saturating_sub((rate * 0.02).round() as usize)
    } else {
        max_frames
    };
    let cut = clip.get(end * 2..).is_some_and(|tail| tail.iter().any(|v| v.abs() >= audible));
    if max_frames < clip.len() / 2 {
        clip.truncate(max_frames * 2);
    }

    if !clip.is_empty() && (s.eq_db != [0; 4] || s.compressor) {
        let mut recipe = dawsu_sample_editor::SampleEditRecipe { eq_enabled: s.eq_db != [0; 4], comp_enabled: s.compressor, ..Default::default() };
        if recipe.eq_enabled {
            for (band, gain) in recipe.eq_bands.iter_mut().zip(s.eq_db) {
                band.gain_db = f32::from(gain);
            }
            dawsu_sample_editor::eq::apply_filters_and_eq(clip, 2, sample_rate, &recipe);
        }
        if recipe.comp_enabled {
            dawsu_sample_editor::dynamics::apply_compressor(clip, 2, sample_rate, &recipe);
        }
    }

    if s.fade_in_ms > 0 {
        let cur_frames = clip.len() / 2;
        let fade_frames = ((f64::from(s.fade_in_ms) / 1000.0) * rate).round() as usize;
        let len = fade_frames.min(cur_frames);
        if len > 0 && cur_frames > 1 {
            for f in 0..len {
                let gain = f as f32 / len as f32;
                clip[f * 2] *= gain;
                clip[f * 2 + 1] *= gain;
            }
        }
    }

    let fade_out_ms = s.applied_fade_out_ms(cut);
    if fade_out_ms > 0 {
        let cur_frames = clip.len() / 2;
        let fade_frames = ((f64::from(fade_out_ms) / 1000.0) * rate).round() as usize;
        let len = fade_frames.min(cur_frames);
        if len > 0 && cur_frames > 1 {
            let start = cur_frames - len;
            for f in 0..len {
                let gain = if len == cur_frames { 1.0 - (f as f32 / (len - 1) as f32) } else { 1.0 - ((f + 1) as f32 / len as f32) };
                let base = (start + f) * 2;
                clip[base] *= gain;
                clip[base + 1] *= gain;
            }
        }
    }

    sanitize_stereo(clip);
    cut
}

/// Mixes raw per-layer stereo clips, applies per-file trim/envelope, and applies pack-level
/// normalization according to `export_settings`.
pub fn shape_pack_clips(files: &[super::PackFile], raw_layer_clips: &[Vec<Vec<f32>>], sample_rate: u32, export_settings: PackExportSettings) -> ShapedPack {
    let target_dbfs = clamp_target_peak_dbfs(export_settings.target_peak_dbfs);
    let mut clips = Vec::with_capacity(files.len());
    let mut silent_indices = Vec::new();
    let mut cut_indices = Vec::new();

    match export_settings.normalize_mode {
        PackNormalizeMode::PerSampleThenGain => {
            let target_linear = db_to_linear(target_dbfs);
            for (idx, file) in files.iter().enumerate() {
                let layers_pcm = raw_layer_clips.get(idx).map(Vec::as_slice).unwrap_or(&[]);
                if file.layers.is_empty() || layers_pcm.is_empty() {
                    clips.push(Vec::new());
                    silent_indices.push(idx);
                    continue;
                }
                let max_gain_db = file.layers.iter().map(|l| clamp_gain_db(l.gain_db)).fold(f32::NEG_INFINITY, f32::max);
                let rel_gains: Vec<f32> = file.layers.iter().map(|l| db_to_linear(clamp_gain_db(l.gain_db) - max_gain_db)).collect();
                let mut clip = mix_layers(layers_pcm, &rel_gains);
                if trim_and_fade(&mut clip, sample_rate, file.settings) {
                    cut_indices.push(idx);
                }
                let peak = clip_peak(&clip);
                if clip.is_empty() || peak < SILENT_PEAK_THRESHOLD {
                    sanitize_and_clamp(&mut clip);
                    silent_indices.push(idx);
                } else {
                    let overall_gain = (target_linear / peak) * db_to_linear(max_gain_db);
                    for s in &mut clip {
                        let scaled = *s * overall_gain;
                        *s = if scaled.is_finite() { scaled.clamp(-1.0, 1.0) } else { 0.0 };
                    }
                }
                clips.push(clip);
            }
        }
        PackNormalizeMode::WholeKit => {
            for (idx, file) in files.iter().enumerate() {
                let layers_pcm = raw_layer_clips.get(idx).map(Vec::as_slice).unwrap_or(&[]);
                let gains: Vec<f32> = file.layers.iter().map(|l| db_to_linear(clamp_gain_db(l.gain_db))).collect();
                let mut clip = mix_layers(layers_pcm, &gains);
                if trim_and_fade(&mut clip, sample_rate, file.settings) {
                    cut_indices.push(idx);
                }
                clips.push(clip);
            }
            let report = bounce_plan::uniform_batch_normalize(&mut clips, target_dbfs);
            for (idx, clip) in clips.iter_mut().enumerate() {
                sanitize_and_clamp(clip);
                if report.silent_clip_indices.contains(&idx) || clip.is_empty() || clip_peak(clip) < SILENT_PEAK_THRESHOLD {
                    silent_indices.push(idx);
                }
            }
        }
        PackNormalizeMode::Off => {
            for (idx, file) in files.iter().enumerate() {
                let layers_pcm = raw_layer_clips.get(idx).map(Vec::as_slice).unwrap_or(&[]);
                let gains: Vec<f32> = file.layers.iter().map(|l| db_to_linear(clamp_gain_db(l.gain_db))).collect();
                let mut clip = mix_layers(layers_pcm, &gains);
                if trim_and_fade(&mut clip, sample_rate, file.settings) {
                    cut_indices.push(idx);
                }
                sanitize_and_clamp(&mut clip);
                if clip.is_empty() || clip_peak(&clip) < SILENT_PEAK_THRESHOLD {
                    silent_indices.push(idx);
                }
                clips.push(clip);
            }
        }
    }

    ShapedPack { clips, silent_indices, cut_indices }
}

/// Shapes a single file (or a cached subset of kit files for Whole-kit context) into a
/// [`PackPreviewClip`] ready for the Sample Editor waveform canvas and edited audition.
pub fn shape_file_preview(file: &super::PackFile, raw_layers: &[Vec<f32>], sample_rate: u32, export_settings: PackExportSettings) -> PackPreviewClip {
    let shaped = shape_pack_clips(std::slice::from_ref(file), &[raw_layers.to_vec()], sample_rate, export_settings);
    let silent = !shaped.silent_indices.is_empty();
    let pcm = shaped.clips.into_iter().next().unwrap_or_default();
    build_preview_clip(pcm, sample_rate, silent, file.settings.applied_fade_out_ms(!shaped.cut_indices.is_empty()))
}

/// Builds waveform peaks, peak/RMS dBFS meters, duration, and playable stereo PCM from a shaped clip.
pub fn build_preview_clip(mut pcm_stereo: Vec<f32>, sample_rate: u32, silent: bool, fade_out_ms: u32) -> PackPreviewClip {
    sanitize_stereo(&mut pcm_stereo);
    for s in &mut pcm_stereo {
        *s = s.clamp(-1.0, 1.0);
    }
    let frames = pcm_stereo.len() / 2;
    let duration_ms = ((frames as f64 * 1000.0) / f64::from(sample_rate.max(1))).round() as u32;
    let peak = clip_peak(&pcm_stereo);
    let rms = clip_rms(&pcm_stereo);
    let waveform_peaks = bounce_plan::extract_waveform_peaks(&pcm_stereo, PREVIEW_WAVEFORM_BARS);
    PackPreviewClip {
        waveform_peaks,
        peak_dbfs: linear_to_dbfs(peak),
        rms_dbfs: linear_to_dbfs(rms),
        duration_ms,
        pcm_stereo,
        silent: silent || peak < SILENT_PEAK_THRESHOLD || frames == 0,
        fade_out_ms,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bounce_plan::vst3_pack::PackFile;

    fn make_file(name: &str, layers: Vec<PackLayer>, settings: PackSampleSettings) -> PackFile {
        PackFile {
            file_name: name.into(),
            slot_key: format!("BeatmapFile|{name}"),
            names: (0..layers.len()).map(|i| format!("Inst {i}")).collect(),
            layers,
            settings,
        }
    }

    fn layer(note: u8, gain_db: f32) -> PackLayer {
        PackLayer { channel: 9, note, velocity: 100, gain_db }
    }

    fn constant_stereo(frames: usize, amp: f32) -> Vec<f32> {
        vec![amp; frames * 2]
    }

    #[test]
    fn per_sample_then_gain_minus_6_db_is_half_peak_of_0_db() {
        let rate = 1_000;
        let settings = PackSampleSettings { fade_out_ms: 0, ..PackSampleSettings::default() };
        let f_zero = make_file("kick.wav", vec![layer(36, 0.0)], settings);
        let f_minus6 = make_file("snare.wav", vec![layer(38, -6.0206)], settings);
        let raw = vec![vec![constant_stereo(200, 0.2)], vec![constant_stereo(200, 0.2)]];
        let export = PackExportSettings { normalize_mode: PackNormalizeMode::PerSampleThenGain, target_peak_dbfs: -1.0 };

        let shaped = shape_pack_clips(&[f_zero, f_minus6], &raw, rate, export);
        assert!(shaped.silent_indices.is_empty());
        let p0 = clip_peak(&shaped.clips[0]);
        let p1 = clip_peak(&shaped.clips[1]);
        let target = db_to_linear(-1.0);
        assert!((p0 - target).abs() < 1e-4, "0 dB should hit target ceiling {target}, got {p0}");
        assert!((p1 - target * 0.5).abs() < 1e-3, "-6 dB should be half the peak of 0 dB ({} vs {})", p1, target * 0.5);
    }

    #[test]
    fn per_sample_then_gain_positive_boost_clamps_safely_at_unity() {
        let rate = 1_000;
        let settings = PackSampleSettings { fade_out_ms: 0, ..PackSampleSettings::default() };
        let f = make_file("kick.wav", vec![layer(36, 6.0)], settings);
        let raw = vec![vec![constant_stereo(200, 0.25)]];
        let export = PackExportSettings { normalize_mode: PackNormalizeMode::PerSampleThenGain, target_peak_dbfs: -1.0 };

        let shaped = shape_pack_clips(&[f], &raw, rate, export);
        assert!(shaped.clips[0].iter().all(|s| s.is_finite() && (-1.0..=1.0).contains(s)));
        assert!((clip_peak(&shaped.clips[0]) - 1.0).abs() < 1e-5, "+6 dB from -1 dBFS saturates cleanly at 1.0");
    }

    #[test]
    fn layered_files_respect_per_instrument_gain_across_all_normalize_modes() {
        let rate = 1_000;
        let settings = PackSampleSettings { fade_out_ms: 0, ..PackSampleSettings::default() };
        // Non-overlapping impulses so we can read each layer's exact peak after mixing:
        // Layer 0 active in frames 0..50 at 0.4; Layer 1 active in frames 50..100 at 0.4.
        let mut l0 = vec![0.0f32; 100 * 2];
        let mut l1 = vec![0.0f32; 100 * 2];
        for f in 0..50 {
            l0[f * 2] = 0.4;
            l0[f * 2 + 1] = 0.4;
        }
        for f in 50..100 {
            l1[f * 2] = 0.4;
            l1[f * 2 + 1] = 0.4;
        }
        // Layer 0 at -3 dB, Layer 1 at -9.0206 dB (6.0206 dB quieter -> exact 0.5 ratio).
        let file = make_file("drum-hitnormal.wav", vec![layer(36, -3.0), layer(35, -9.0206)], settings);

        for mode in PackNormalizeMode::ALL {
            let export = PackExportSettings { normalize_mode: mode, target_peak_dbfs: -1.0 };
            let shaped = shape_pack_clips(std::slice::from_ref(&file), &[vec![l0.clone(), l1.clone()]], rate, export);
            assert!(shaped.silent_indices.is_empty(), "mode {mode:?} should not be silent");
            let clip = &shaped.clips[0];
            let p_layer0 = clip_peak(&clip[..50 * 2]);
            let p_layer1 = clip_peak(&clip[50 * 2..]);
            assert!(((p_layer1 / p_layer0) - 0.5).abs() < 1e-3, "mode {mode:?}: layer 1 should be 6 dB below layer 0 ({p_layer1} / {p_layer0})");
            if mode == PackNormalizeMode::PerSampleThenGain {
                let want = db_to_linear(-4.0); // target -1.0 dBFS + max_layer_gain -3.0 dB
                assert!((p_layer0 - want).abs() < 1e-3, "PerSampleThenGain max layer peak should land at -4 dBFS ({want}), got {p_layer0}");
            }
        }
    }

    #[test]
    fn whole_kit_preserves_relative_loudness_and_gain_tweaks_across_files() {
        let rate = 1_000;
        let settings = PackSampleSettings { fade_out_ms: 0, ..PackSampleSettings::default() };
        // File 0 natural peak 0.8 at 0 dB -> 0.8
        // File 1 natural peak 0.4 at 0 dB -> 0.4 (half of File 0)
        // File 2 natural peak 0.4 at +6.0206 dB -> ~0.8 (matches File 0 after per-instrument gain!)
        let files = vec![
            make_file("kick.wav", vec![layer(36, 0.0)], settings),
            make_file("hat.wav", vec![layer(42, 0.0)], settings),
            make_file("snare.wav", vec![layer(38, 6.0206)], settings),
        ];
        let raw = vec![vec![constant_stereo(100, 0.8)], vec![constant_stereo(100, 0.4)], vec![constant_stereo(100, 0.4)]];
        let export = PackExportSettings { normalize_mode: PackNormalizeMode::WholeKit, target_peak_dbfs: -1.0 };

        let shaped = shape_pack_clips(&files, &raw, rate, export);
        assert!(shaped.silent_indices.is_empty());
        let p_kick = clip_peak(&shaped.clips[0]);
        let p_hat = clip_peak(&shaped.clips[1]);
        let p_snare = clip_peak(&shaped.clips[2]);
        let target = db_to_linear(-1.0);
        assert!((p_kick - target).abs() < 1e-3, "loudest file hits target ceiling");
        assert!(((p_hat / p_kick) - 0.5).abs() < 1e-3, "natural relative loudness preserved");
        assert!((p_snare - p_kick).abs() < 1e-3, "per-instrument +6 dB gain lifts snare to match kick");
    }

    #[test]
    fn pack_fx_match_one_sample_editor_pass_and_leave_dry_audio_untouched() {
        let dry = constant_stereo(4800, 0.7);
        let mut expected = dry.clone();
        let mut recipe = dawsu_sample_editor::SampleEditRecipe { eq_enabled: true, comp_enabled: true, ..Default::default() };
        recipe.eq_bands[0].gain_db = -6.;
        dawsu_sample_editor::eq::apply_filters_and_eq(&mut expected, 2, 48000, &recipe);
        dawsu_sample_editor::dynamics::apply_compressor(&mut expected, 2, 48000, &recipe);
        let mut settings = PackSampleSettings { fade_out_ms: 0, ..Default::default() };
        let mut preview = dry.clone();
        apply_envelope_and_trim(&mut preview, 48000, settings);
        assert_eq!(dry, preview);
        settings.eq_db[0] = -6;
        settings.compressor = true;
        apply_envelope_and_trim(&mut preview, 48000, settings);
        assert!(preview == expected && preview != dry);
        let file = make_file("kit.wav", vec![layer(36, 0.)], settings);
        let export = PackExportSettings { normalize_mode: PackNormalizeMode::Off, ..Default::default() };
        let output = shape_pack_clips(&[file], &[vec![dry]], 48000, export);
        assert!(output.clips[0] == expected);
    }

    #[test]
    fn tail_warning_ignores_silence_after_a_natural_decay() {
        let settings = PackSampleSettings { max_length_ms: 100, ..Default::default() };
        let mut clip = vec![0.00001; 600];
        clip[..180].fill(0.5);
        assert!(!trim_and_fade(&mut clip, 1000, settings));
        assert_eq!(clip.len(), 200);
    }

    #[test]
    fn a_cymbal_that_rings_for_nine_seconds_is_kept_whole_by_default() {
        let mut clip = constant_stereo(9_000, 0.5);
        assert!(!trim_and_fade(&mut clip, 1_000, PackSampleSettings::default()));
        assert_eq!(clip.len(), 9_000 * 2);
    }

    #[test]
    fn a_quiet_cymbal_cut_short_is_reported() {
        // Soft raw render: the tail is under -60 dBFS but only 40 dB below the hit, so it is heard once normalized.
        let settings = PackSampleSettings { max_length_ms: 100, ..Default::default() };
        let mut clip = constant_stereo(300, 0.0005);
        clip[..20].fill(0.05);
        assert!(trim_and_fade(&mut clip, 1_000, settings));
    }

    #[test]
    fn a_sound_longer_than_the_render_limit_is_reported_and_fades_out_gently() {
        // The renderer stops at the limit, so the clip arrives exactly full.
        let mut clip = constant_stereo(10_000, 0.5);
        assert!(trim_and_fade(&mut clip, 1_000, PackSampleSettings::default()));
        assert_eq!(clip.len(), 10_000 * 2);
        assert!((clip[9_740 * 2] - 0.5).abs() < 1e-6, "untouched before the fade");
        assert!((clip[9_875 * 2] - 0.25).abs() < 0.01, "halfway down a 250 ms fade, got {}", clip[9_875 * 2]);
        // A length or fade the mapper chose is used as it is.
        let chosen = PackSampleSettings { max_length_ms: 800, ..Default::default() };
        let mut chop = constant_stereo(2_000, 0.5);
        assert!(trim_and_fade(&mut chop, 1_000, chosen));
        assert!((chop[780 * 2] - 0.5).abs() < 1e-6, "only the short 10 ms fade");
        let mut own_fade = constant_stereo(10_000, 0.5);
        assert!(trim_and_fade(&mut own_fade, 1_000, PackSampleSettings { fade_out_ms: 50, ..Default::default() }));
        assert!((own_fade[9_940 * 2] - 0.5).abs() < 1e-6, "only the 50 ms fade the mapper set");
    }

    #[test]
    fn a_full_length_render_with_an_inaudible_end_is_not_reported() {
        // A loud kick layered with a quiet cymbal that is inaudible next to it after 10 s.
        let kick = constant_stereo(400, 0.9);
        let mut cymbal = constant_stereo(10_000, 0.0002);
        cymbal[..200].fill(0.05);
        let file = make_file("kick.wav", vec![layer(36, 0.0), layer(49, 0.0)], PackSampleSettings::default());
        for mode in PackNormalizeMode::ALL {
            let export = PackExportSettings { normalize_mode: mode, ..Default::default() };
            let shaped = shape_pack_clips(std::slice::from_ref(&file), &[vec![kick.clone(), cymbal.clone()]], 1_000, export);
            assert!(shaped.cut_indices.is_empty(), "{mode:?}");
        }
        // The same clip shortened by the mapper, and a tone followed by silence.
        let settings = PackSampleSettings { max_length_ms: 1_000, ..Default::default() };
        assert!(!trim_and_fade(&mut mix_layers(&[kick, cymbal], &[1.0, 1.0]), 1_000, settings));
        let mut silence_after = constant_stereo(10_000, 0.0);
        silence_after[..5_000 * 2].fill(0.5);
        assert!(!trim_and_fade(&mut silence_after, 1_000, PackSampleSettings::default()));
    }

    #[test]
    fn the_preview_reports_the_fade_it_applied() {
        let export = PackExportSettings::default();
        let file = make_file("crash.wav", vec![layer(49, 0.0)], PackSampleSettings::default());
        assert_eq!(shape_file_preview(&file, &[constant_stereo(10_000, 0.5)], 1_000, export).fade_out_ms, 250);
        assert_eq!(shape_file_preview(&file, &[constant_stereo(9_000, 0.5)], 1_000, export).fade_out_ms, DEFAULT_FADE_OUT_MS);
    }

    #[test]
    fn envelope_and_trim_apply_exact_auto_trim_offset_length_and_fades() {
        let rate = 1_000; // 1 frame == 1 ms
        // 40 ms leading near-silence (0.0001 < -60 dBFS) + 200 ms tone at 0.8.
        let mut clip = Vec::with_capacity(240 * 2);
        for _ in 0..40 {
            clip.extend_from_slice(&[0.0001, -0.0001]);
        }
        for _ in 0..200 {
            clip.extend_from_slice(&[0.8, -0.8]);
        }
        let settings =
            PackSampleSettings { auto_trim_silence: true, start_offset_ms: 20, max_length_ms: 100, fade_in_ms: 10, fade_out_ms: 20, ..Default::default() };
        apply_envelope_and_trim(&mut clip, rate, settings);
        // 40 ms auto-trimmed -> 200 ms left -> 20 ms offset -> 180 ms left -> capped to 100 ms.
        assert_eq!(clip.len(), 100 * 2, "exact 100 frames after auto-trim, offset, and max length");
        assert!(clip[0].abs() < 1e-6, "fade-in starts at 0.0");
        assert!((clip[5 * 2] - 0.4).abs() < 1e-4, "fade-in midpoint at frame 5 is 50% (0.4)");
        assert!((clip[10 * 2] - 0.8).abs() < 1e-4, "frame 10 after 10 ms fade-in is full level");
        assert!((clip[79 * 2] - 0.8).abs() < 1e-4, "frame before 20 ms fade-out is untouched");
        assert!(clip[99 * 2].abs() < 1e-6, "final frame fades cleanly to 0.0");
        assert!(clip[90 * 2] < clip[85 * 2] && clip[85 * 2] < 0.8, "fade-out monotonically decays");
    }

    #[test]
    fn non_finite_inputs_are_sanitized_to_zero_before_and_after_dsp() {
        let rate = 1_000;
        let settings = PackSampleSettings { auto_trim_silence: true, fade_in_ms: 2, fade_out_ms: 2, ..PackSampleSettings::default() };
        let file = make_file("kick.wav", vec![layer(36, f32::NAN)], settings);
        let mut raw_clip = vec![f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.0];
        raw_clip.extend(constant_stereo(60, 0.5));
        raw_clip.push(f32::NAN); // odd trailing sample too

        for mode in PackNormalizeMode::ALL {
            let export = PackExportSettings { normalize_mode: mode, target_peak_dbfs: f32::NAN };
            let shaped = shape_pack_clips(std::slice::from_ref(&file), &[vec![raw_clip.clone()]], rate, export);
            assert!(shaped.silent_indices.is_empty(), "valid frames survive sanitization in {mode:?}");
            assert!(shaped.clips[0].len().is_multiple_of(2));
            assert!(shaped.clips[0].iter().all(|s| s.is_finite() && (-1.0..=1.0).contains(s)), "all samples finite & clamped in {mode:?}");
        }
    }

    #[test]
    fn preview_clip_reports_waveform_peak_rms_duration_and_off_mode_preserves_gain() {
        let rate = 1_000;
        let settings = PackSampleSettings { max_length_ms: 250, fade_out_ms: 0, ..PackSampleSettings::default() };
        let file = make_file("hat.wav", vec![layer(42, -6.0206)], settings);
        let raw = vec![constant_stereo(500, 0.5)];
        let export = PackExportSettings { normalize_mode: PackNormalizeMode::Off, target_peak_dbfs: -1.0 };

        let preview = shape_file_preview(&file, &raw, rate, export);
        assert!(!preview.silent);
        assert_eq!(preview.duration_ms, 250);
        assert_eq!(preview.waveform_peaks.len(), PREVIEW_WAVEFORM_BARS);
        // 0.5 * -6.0206 dB = 0.25 -> -12.04 dBFS peak & RMS for constant DC signal.
        assert!((preview.peak_dbfs - linear_to_dbfs(0.25)).abs() < 0.05, "peak dBFS {}", preview.peak_dbfs);
        assert!((preview.rms_dbfs - linear_to_dbfs(0.25)).abs() < 0.05, "rms dBFS {}", preview.rms_dbfs);
    }

    #[test]
    fn start_offset_past_clip_length_marks_file_silent_without_panicking() {
        let rate = 1_000;
        let settings = PackSampleSettings { start_offset_ms: 300, ..PackSampleSettings::default() };
        let file = make_file("short.wav", vec![layer(36, 0.0)], settings);
        let raw = vec![constant_stereo(100, 0.5)];
        let shaped = shape_pack_clips(&[file], &[raw], rate, PackExportSettings::default());
        assert_eq!(shaped.silent_indices, vec![0]);
        assert!(shaped.clips[0].is_empty());
    }
}

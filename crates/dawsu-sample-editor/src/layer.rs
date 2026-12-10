//! Phase D3 two-sample layering (Layer A + Layer B) with Kaiser-sinc rate matching,
//! timing offset (-100..+100 ms), gain, polarity invert, and mute/solo.

use crate::cleanup::db_to_linear;
use crate::pitch_time::MAX_STRETCHED_DURATION_SECS;
use crate::recipe::LayerBRecipe;
use crate::resample::{SampleEditError, resample_kaiser_sinc, sanitize_and_prepare};
use dawsu_audio::AudioClip;

/// Output of Layer A + Layer B blending, including an aligned Layer B clip for waveform overlay.
#[derive(Debug, Clone)]
pub struct LayerBlendResult {
    pub clip: AudioClip,
    pub layer_b_aligned: Option<AudioClip>,
}

/// Blends `layer_a` with optional `layer_b_raw` using `cfg`.
/// Resamples Layer B to Layer A's sample rate when needed and shifts Layer A forward when
/// `cfg.offset_ms < 0` so negative offsets never truncate Layer B's attack.
pub fn blend_layers(layer_a: AudioClip, layer_b_raw: Option<&AudioClip>, cfg: &LayerBRecipe) -> Result<LayerBlendResult, SampleEditError> {
    let sr = layer_a.sample_rate.max(1);
    let a_ch = layer_a.channels.max(1);
    let a_frames = layer_a.samples.len() / a_ch;

    let Some(raw_b) = layer_b_raw else {
        let a_active = if cfg.layer_a_solo { true } else { !cfg.layer_a_mute };
        if a_active {
            return Ok(LayerBlendResult { clip: layer_a, layer_b_aligned: None });
        }
        return Ok(LayerBlendResult { clip: AudioClip { samples: vec![0.0; a_frames * a_ch], channels: a_ch, sample_rate: sr }, layer_b_aligned: None });
    };

    let mut b_clip = sanitize_and_prepare(raw_b)?.clip;
    if b_clip.sample_rate != sr {
        b_clip = resample_kaiser_sinc(&b_clip, sr);
    }
    let b_ch = b_clip.channels.max(1);
    let b_frames = b_clip.samples.len() / b_ch;
    let out_ch = a_ch.max(b_ch).clamp(1, 2);

    let any_solo = cfg.layer_a_solo || cfg.solo;
    let a_active = if any_solo { cfg.layer_a_solo } else { !cfg.layer_a_mute };
    let b_active = if any_solo { cfg.solo } else { !cfg.mute };

    let offset_frames = ((f64::from(cfg.offset_ms) * f64::from(sr)) / 1000.0).round() as isize;
    let (a_start, b_start) = if offset_frames >= 0 { (0usize, offset_frames as usize) } else { ((-offset_frames) as usize, 0usize) };
    let total_frames = (a_start + a_frames).max(b_start + b_frames).max(1);
    let out_secs = total_frames as f64 / f64::from(sr);
    if out_secs > MAX_STRETCHED_DURATION_SECS + 1e-6 {
        return Err(SampleEditError::TooLong { duration_secs: out_secs, max_secs: MAX_STRETCHED_DURATION_SECS });
    }

    let b_gain = db_to_linear(cfg.gain_db) * if cfg.invert_polarity { -1.0 } else { 1.0 };
    let mut mixed = vec![0.0_f32; total_frames * out_ch];
    let mut b_aligned = vec![0.0_f32; total_frames * out_ch];

    if a_active {
        for f in 0..a_frames {
            let dst = (a_start + f) * out_ch;
            let src = f * a_ch;
            for c in 0..out_ch {
                let s = layer_a.samples[src + c.min(a_ch - 1)];
                mixed[dst + c] += if s.is_finite() { s } else { 0.0 };
            }
        }
    }

    for f in 0..b_frames {
        let dst = (b_start + f) * out_ch;
        let src = f * b_ch;
        for c in 0..out_ch {
            let raw = b_clip.samples[src + c.min(b_ch - 1)];
            let scaled = if raw.is_finite() { raw * b_gain } else { 0.0 };
            b_aligned[dst + c] = if b_active { scaled } else { 0.0 };
            if b_active {
                mixed[dst + c] += scaled;
            }
        }
    }

    Ok(LayerBlendResult {
        clip: AudioClip { samples: mixed, channels: out_ch, sample_rate: sr },
        layer_b_aligned: Some(AudioClip { samples: b_aligned, channels: out_ch, sample_rate: sr }),
    })
}

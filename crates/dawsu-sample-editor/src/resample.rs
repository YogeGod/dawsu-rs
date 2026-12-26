//! Input sanitization, stereo downmix, duration cap, and Kaiser-windowed sinc resampling.

use dawsu_audio::{AudioClip, bessel_i0};

/// Maximum editable sample duration in Phase D1 (seconds).
pub const MAX_DURATION_SECS: f64 = 30.0;

/// Maximum osu! Ranking Criteria sample rate (Hz).
pub const MAX_OUTPUT_SAMPLE_RATE: u32 = 48_000;

/// Errors returned by the offline sample editor pipeline.
#[derive(Debug, Clone, PartialEq)]
pub enum SampleEditError {
    EmptyClip,
    TooLong { duration_secs: f64, max_secs: f64 },
    ProcessingFailed(String),
}

impl std::fmt::Display for SampleEditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SampleEditError::EmptyClip => write!(f, "Sample has no audio frames."),
            SampleEditError::TooLong { duration_secs, max_secs } => {
                write!(f, "Sample is {duration_secs:.1}s long (maximum supported length is {max_secs:.0}s).")
            }
            SampleEditError::ProcessingFailed(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for SampleEditError {}

/// Prepared clip after Phase 0 sanitization (finite samples, <= 2 ch, <= 48 kHz, <= 30 s).
#[derive(Debug, Clone)]
pub struct PreparedClip {
    pub clip: AudioClip,
    pub was_downsampled: bool,
    pub was_downmixed: bool,
    pub original_sample_rate: u32,
    pub original_channels: usize,
}

/// Validates duration, sanitizes non-finite values, downmixes `> 2` channels to stereo,
/// and anti-alias resamples `> 48 kHz` sources down to `48 kHz`.
pub fn sanitize_and_prepare(source: &AudioClip) -> Result<PreparedClip, SampleEditError> {
    let orig_channels = source.channels.max(1);
    let orig_sr = source.sample_rate.max(1);
    let frames = source.samples.len() / orig_channels;
    if frames == 0 {
        return Err(SampleEditError::EmptyClip);
    }
    let duration_secs = frames as f64 / orig_sr as f64;
    if duration_secs > MAX_DURATION_SECS + 1e-6 {
        return Err(SampleEditError::TooLong { duration_secs, max_secs: MAX_DURATION_SECS });
    }

    let (samples, channels, was_downmixed) = if orig_channels > 2 {
        (downmix_to_stereo(&source.samples[..frames * orig_channels], orig_channels), 2, true)
    } else {
        let mut clean = Vec::with_capacity(frames * orig_channels);
        for &s in &source.samples[..frames * orig_channels] {
            clean.push(if s.is_finite() { s } else { 0.0 });
        }
        (clean, orig_channels, false)
    };

    let mut clip = AudioClip { samples, channels, sample_rate: orig_sr };
    let was_downsampled = orig_sr > MAX_OUTPUT_SAMPLE_RATE;
    if was_downsampled {
        clip = resample_kaiser_sinc(&clip, MAX_OUTPUT_SAMPLE_RATE);
    }

    Ok(PreparedClip { clip, was_downsampled, was_downmixed, original_sample_rate: orig_sr, original_channels: orig_channels })
}

/// Folds multi-channel audio (`channels > 2`) into stereo while preventing gain buildup.
fn downmix_to_stereo(samples: &[f32], channels: usize) -> Vec<f32> {
    let frames = samples.len() / channels;
    let mut out = Vec::with_capacity(frames * 2);
    // Standard center-weighted folddown normalized by channel weight sum.
    let mut weight_l = 0.0_f32;
    let mut weight_r = 0.0_f32;
    for ch in 0..channels {
        match ch {
            0 => weight_l += 1.0,
            1 => weight_r += 1.0,
            2 => {
                weight_l += 0.707_106_77;
                weight_r += 0.707_106_77;
            }
            c if c % 2 == 0 => weight_l += 0.5,
            _ => weight_r += 0.5,
        }
    }
    let inv_l = 1.0 / weight_l.max(1.0);
    let inv_r = 1.0 / weight_r.max(1.0);

    for f in 0..frames {
        let base = f * channels;
        let mut l = 0.0_f32;
        let mut r = 0.0_f32;
        for ch in 0..channels {
            let v = samples[base + ch];
            let s = if v.is_finite() { v } else { 0.0 };
            match ch {
                0 => l += s,
                1 => r += s,
                2 => {
                    l += s * 0.707_106_77;
                    r += s * 0.707_106_77;
                }
                c if c % 2 == 0 => l += s * 0.5,
                _ => r += s * 0.5,
            }
        }
        out.push(l * inv_l);
        out.push(r * inv_r);
    }
    out
}

/// Anti-aliased Kaiser-windowed sinc resampler (also reusable for Layer B rate matching).
pub fn resample_kaiser_sinc(clip: &AudioClip, target_sr: u32) -> AudioClip {
    let src_sr = clip.sample_rate.max(1);
    let dst_sr = target_sr.max(1);
    let channels = clip.channels.max(1);
    let src_frames = clip.samples.len() / channels;
    if src_frames == 0 || src_sr == dst_sr {
        return clip.clone();
    }

    let ratio = dst_sr as f64 / src_sr as f64;
    let dst_frames = ((src_frames as f64 * ratio).round() as usize).max(1);
    let cutoff = if ratio < 1.0 { 0.92 * ratio } else { 0.96 };
    const HALF_TAPS: isize = 12;
    const BETA: f64 = 6.5;
    let i0_beta = bessel_i0(BETA);
    // Widen filter support proportionally when downsampling so the anti-aliasing lobe covers enough source taps.
    let support = if ratio < 1.0 { (HALF_TAPS as f64 / ratio).ceil() as isize } else { HALF_TAPS };
    let support = support.min(64);
    let half_width = support as f64;

    let mut out = vec![0.0_f32; dst_frames * channels];
    let mut acc = vec![0.0_f64; channels];
    for dst_f in 0..dst_frames {
        let src_pos = dst_f as f64 / ratio;
        let center = src_pos.floor() as isize;
        let mut weight_sum = 0.0_f64;
        acc.fill(0.0);

        for k in (center - support)..=(center + support) {
            let x = src_pos - k as f64;
            let norm = x / half_width;
            if norm.abs() >= 1.0 {
                continue;
            }
            let cx = cutoff * x;
            let sinc = if cx.abs() < 1e-12 {
                cutoff
            } else {
                let pi_cx = std::f64::consts::PI * cx;
                cutoff * (pi_cx.sin() / pi_cx)
            };
            let win = bessel_i0(BETA * (1.0 - norm * norm).sqrt()) / i0_beta;
            let w = sinc * win;
            weight_sum += w;

            if k >= 0 && (k as usize) < src_frames {
                let base = (k as usize) * channels;
                for (ch, slot) in acc.iter_mut().take(channels).enumerate() {
                    let s = clip.samples[base + ch];
                    if s.is_finite() {
                        *slot += f64::from(s) * w;
                    }
                }
            }
        }

        let inv_w = if weight_sum.abs() > 1e-12 { 1.0 / weight_sum } else { 0.0 };
        let dst_base = dst_f * channels;
        for (ch, slot) in acc.iter().take(channels).enumerate() {
            let v = (*slot * inv_w) as f32;
            out[dst_base + ch] = if v.is_finite() { v } else { 0.0 };
        }
    }

    AudioClip { samples: out, channels, sample_rate: dst_sr }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The left and right side of a sound that has `frame` in its channels.
    fn opened(frame: &[f32]) -> [f32; 2] {
        let source = AudioClip { samples: frame.repeat(16), channels: frame.len(), sample_rate: 48_000 };
        let clip = sanitize_and_prepare(&source).unwrap().clip;
        [clip.samples[0], clip.samples[1]]
    }

    #[test]
    fn the_centre_of_a_5_1_sound_is_as_loud_on_both_sides() {
        let [left, right] = opened(&[0.0, 0.0, 0.8, 0.0, 0.0, 0.0]);
        assert!(left > 0.1);
        assert_eq!(left, right);
    }

    #[test]
    fn the_front_of_a_5_1_sound_is_as_loud_on_both_sides() {
        let [left, right] = opened(&[0.8, 0.8, 0.0, 0.0, 0.0, 0.0]);
        assert!(left > 0.1);
        assert_eq!(left, right);
    }

    #[test]
    fn the_bass_channel_of_a_5_1_sound_is_left_out() {
        assert_eq!(opened(&[0.0, 0.0, 0.0, 0.8, 0.0, 0.0]), [0.0, 0.0]);
    }

    #[test]
    fn the_back_of_a_four_channel_sound_stays_on_its_side() {
        let [left, right] = opened(&[0.0, 0.0, 0.0, 0.8]);
        assert!(left == 0.0 && right > 0.1, "back right: {left} and {right}");
        let [left, right] = opened(&[0.0, 0.0, 0.8, 0.0]);
        assert!(left > 0.1 && right == 0.0, "back left: {left} and {right}");
    }
}

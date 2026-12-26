//! Pure-Rust stereo WAV writer (16-bit PCM) with silence-tail trimming
//! for bouncing rendered VST3 hits and clips to mapset `.wav` files.

use dawsu_foundation::Error;
use dawsu_foundation::safe_write;
use std::path::Path;

const CHANNELS: u16 = 2;
const FORMAT_PCM: u16 = 1;

/// Default 3 ms raised-cosine tail micro-fade applied after silence trimming to prevent clicks.
pub const DEFAULT_TAIL_FADE_MS: f32 = 3.0;

/// Trims trailing stereo frames whose peak amplitude (`max(|L|, |R|)`) is strictly below `threshold`.
///
/// If `interleaved_stereo` has an odd length, the incomplete trailing sample is dropped first.
/// When `threshold <= 0.0`, only an odd trailing sample (if any) is dropped.
pub fn trim_silence_tail(interleaved_stereo: &[f32], threshold: f32) -> &[f32] {
    let aligned_len = interleaved_stereo.len() & !1;
    let aligned = &interleaved_stereo[..aligned_len];
    if threshold <= 0.0 {
        return aligned;
    }

    let mut keep_frames = aligned_len / 2;
    while keep_frames > 0 {
        let idx = (keep_frames - 1) * 2;
        let l = sanitize_f32(aligned[idx]).abs();
        let r = sanitize_f32(aligned[idx + 1]).abs();
        if l.max(r) >= threshold {
            break;
        }
        keep_frames -= 1;
    }
    &aligned[..keep_frames * 2]
}

/// Computes a peak-relative silence-tail trim threshold so quiet instruments (such as un-normalized
/// cymbals or low-velocity hits) keep their natural decay before normalization while loud hits still
/// trim at `-60 dB` below their own peak.
///
/// Clamped to `[floor_threshold, relative_ratio]` (falls back to `relative_ratio` for silence).
pub fn relative_tail_threshold(interleaved_stereo: &[f32], relative_ratio: f32, floor_threshold: f32) -> f32 {
    if !relative_ratio.is_finite() || relative_ratio <= 0.0 {
        return 0.0;
    }
    let floor = if floor_threshold.is_finite() && floor_threshold > 0.0 { floor_threshold.min(relative_ratio) } else { 0.0 };
    let peak = interleaved_stereo.iter().copied().map(|s| sanitize_f32(s).abs()).fold(0.0_f32, f32::max);
    if peak <= 0.0 { relative_ratio } else { (peak * relative_ratio).clamp(floor, relative_ratio) }
}

/// Trims trailing silence below `threshold` and applies a `fade_out_ms` raised-cosine micro-fade
/// (`0.0` ms bypasses the fade bit-identically).
pub fn trim_and_fade_tail(interleaved_stereo: &[f32], threshold: f32, sample_rate: u32, fade_out_ms: f32) -> Vec<f32> {
    let trimmed = trim_silence_tail(interleaved_stereo, threshold);
    let mut out: Vec<f32> = trimmed.iter().copied().map(sanitize_f32).collect();
    // A silent render keeps one silent frame: a WAV with no frames does not decode.
    if out.is_empty() && interleaved_stereo.len() >= 2 {
        return vec![0.0, 0.0];
    }
    if fade_out_ms <= 0.0 || !fade_out_ms.is_finite() || sample_rate == 0 || out.is_empty() {
        return out;
    }
    let total_frames = out.len() / 2;
    let fade_frames = ((f64::from(fade_out_ms) * f64::from(sample_rate) / 1000.0).round() as usize).min(total_frames);
    if fade_frames < 2 {
        if fade_frames == 1 {
            let last = (total_frames - 1) * 2;
            out[last] = 0.0;
            out[last + 1] = 0.0;
        }
        return out;
    }
    let start_frame = total_frames - fade_frames;
    let denom = (fade_frames - 1) as f64;
    for i in 0..fade_frames {
        let frac = i as f64 / denom;
        let gain = (0.5 * (1.0 + (std::f64::consts::PI * frac).cos())) as f32;
        let idx = (start_frame + i) * 2;
        out[idx] *= gain;
        out[idx + 1] *= gain;
    }
    out
}

/// Encodes interleaved stereo `f32` audio as a 16-bit signed PCM WAV buffer.
fn encode_wav_i16(interleaved_stereo: &[f32], sample_rate: u32, silence_threshold: Option<f32>) -> Vec<u8> {
    let samples = trim_and_fade_tail(interleaved_stereo, silence_threshold.unwrap_or(0.0), sample_rate, 0.0);
    let data_bytes = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    write_wav_header(&mut out, FORMAT_PCM, 16, sample_rate, data_bytes);
    for &sample in &samples {
        let clamped = sanitize_f32(sample).clamp(-1.0, 1.0);
        let quantized = (clamped * 32767.0).round() as i16;
        out.extend_from_slice(&quantized.to_le_bytes());
    }
    out
}

/// Writes interleaved stereo `f32` audio as a 16-bit PCM `.wav` file atomically.
///
/// Returns the number of stereo frames written after optional silence-tail trimming.
pub fn write_wav_i16(path: &Path, interleaved_stereo: &[f32], sample_rate: u32, silence_threshold: Option<f32>) -> Result<usize, Error> {
    let bytes = encode_wav_i16(interleaved_stereo, sample_rate, silence_threshold);
    let frames = (bytes.len() - 44) / 4;
    safe_write::write_new(path, &bytes)?;
    Ok(frames)
}

fn sanitize_f32(sample: f32) -> f32 {
    if sample.is_finite() { sample } else { 0.0 }
}

fn write_wav_header(out: &mut Vec<u8>, audio_format: u16, bits_per_sample: u16, sample_rate: u32, data_bytes: u32) {
    let block_align = CHANNELS * (bits_per_sample / 8);
    let byte_rate = sample_rate * u32::from(block_align);
    let riff_size = 36u32.saturating_add(data_bytes);

    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&audio_format.to_le_bytes());
    out.extend_from_slice(&CHANNELS.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&bits_per_sample.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_test_support::Scratch;

    #[test]
    fn trims_silence_tail_preserving_leading_and_middle_quiet() {
        let stereo = [
            0.0, 0.0, // leading silence kept
            0.5, -0.5, // loud frame
            0.0, 0.0, // quiet gap kept
            0.02, 0.0, // last loud frame
            0.0001, -0.0001, // tail trimmed
            0.0, 0.0, // tail trimmed
        ];
        let trimmed = trim_silence_tail(&stereo, 0.001);
        assert_eq!(trimmed.len(), 8);
        assert_eq!(trimmed[6], 0.02);
    }

    #[test]
    fn wav_i16_header_and_decode_round_trip() {
        let samples = vec![0.5f32, -0.5, 1.5, -1.5, 0.00001, 0.0];
        let bytes = encode_wav_i16(&samples, 48_000, Some(0.001));
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(u16::from_le_bytes([bytes[20], bytes[21]]), FORMAT_PCM);
        assert_eq!(u16::from_le_bytes([bytes[22], bytes[23]]), 2);
        assert_eq!(u32::from_le_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]), 48_000);
        assert_eq!(u16::from_le_bytes([bytes[34], bytes[35]]), 16);
        assert_eq!(u32::from_le_bytes([bytes[40], bytes[41], bytes[42], bytes[43]]), 8);

        let scratch = Scratch::new("bounce-i16");
        let path = scratch.path("bounce.wav");
        assert_eq!(write_wav_i16(&path, &samples, 48_000, Some(0.001)).unwrap(), 2);
        let decoded = dawsu_audio::decode(&path).unwrap();
        assert_eq!(decoded.channels, 2);
        assert_eq!(decoded.sample_rate, 48_000);
        assert_eq!(decoded.samples.len(), 4);
        let expected = [0.5f32, -0.5, 1.0, -1.0];
        for (got, exp) in decoded.samples.iter().zip(&expected) {
            assert!((got - exp).abs() < 1e-3, "got {got}, expected {exp}");
        }
    }

    // A note the instrument doesn't map renders silence; trimming it to nothing wrote a WAV with no
    // frames, which the decoder refuses, and that aborted the whole kit bounce preview.
    #[test]
    fn trim_and_fade_tail_keeps_one_silent_frame_of_a_silent_render() {
        assert_eq!(trim_and_fade_tail(&[0.0; 400], 0.001, 48_000, 5.0), vec![0.0, 0.0]);
        assert!(trim_and_fade_tail(&[], 0.001, 48_000, 5.0).is_empty());
    }

    #[test]
    fn trim_and_fade_tail_ramps_smoothly_to_zero_and_zero_ms_is_bit_identical() {
        let rate = 48_000u32;
        let frames = 2400; // 50 ms stereo sine at 0.5 amplitude + 200 trailing zero frames
        let mut stereo = Vec::with_capacity((frames + 200) * 2);
        for i in 0..frames {
            let v = (2.0 * std::f32::consts::PI * 220.0 * i as f32 / rate as f32).sin() * 0.5;
            stereo.push(v);
            stereo.push(v);
        }
        stereo.resize((frames + 200) * 2, 0.0);

        let bypassed = trim_and_fade_tail(&stereo, 0.001, rate, 0.0);
        assert_eq!(bypassed.as_slice(), trim_silence_tail(&stereo, 0.001));

        let faded = trim_and_fade_tail(&stereo, 0.001, rate, 3.0);
        assert_eq!(faded.len(), bypassed.len());
        let tail_start = (faded.len() / 2) - 144;
        // Untouched before fade window.
        assert_eq!(faded[(tail_start - 1) * 2], bypassed[(tail_start - 1) * 2]);
        // Starts at gain 1.0, ends at exact 0.0 with no step discontinuity.
        assert_eq!(faded[tail_start * 2], bypassed[tail_start * 2]);
        assert!(faded[faded.len() - 2].abs() < 1e-6);
        assert!(faded[faded.len() - 1].abs() < 1e-6);
    }

    #[test]
    fn relative_tail_threshold_scales_with_peak_and_preserves_quiet_tails() {
        let ratio = 1e-3_f32;
        let floor = 1e-4_f32;
        assert_eq!(relative_tail_threshold(&[1.0, -1.0], ratio, floor), ratio);
        assert!((relative_tail_threshold(&[0.25, -0.25], ratio, floor) - 2.5e-4).abs() < 1e-7);
        assert_eq!(relative_tail_threshold(&[0.03, -0.03], ratio, floor), floor);
        assert_eq!(relative_tail_threshold(&[0.0, 0.0], ratio, floor), ratio);
        assert_eq!(relative_tail_threshold(&[f32::NAN, f32::INFINITY, 0.25, 0.0], ratio, floor), 2.5e-4);
    }
}

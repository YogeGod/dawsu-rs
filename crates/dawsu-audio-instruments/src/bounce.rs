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
#[path = "../../../tests/crates/dawsu-audio-instruments/unit/bounce.rs"]
mod tests;

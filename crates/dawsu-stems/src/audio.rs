//! Stereo resampling, overlapping window crossfade, and atomic 16-bit PCM WAV writing.

use crate::{TARGET_SAMPLE_RATE, atomic_rename, unique_temp_path};
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// Extracts planar stereo `(left, right)` from interleaved samples and resamples to 44,100 Hz.
pub fn interleaved_to_stereo_44100(samples: &[f32], channels: usize, sample_rate: u32) -> (Vec<f32>, Vec<f32>) {
    let channels = channels.max(1);
    let frames = samples.len() / channels;
    let mut left = Vec::with_capacity(frames);
    let mut right = Vec::with_capacity(frames);
    if channels == 1 {
        for &s in &samples[..frames] {
            left.push(s);
            right.push(s);
        }
    } else {
        for frame in samples.chunks_exact(channels) {
            left.push(frame[0]);
            right.push(frame[1]);
        }
    }
    if sample_rate == TARGET_SAMPLE_RATE || frames == 0 {
        return (left, right);
    }
    resample_stereo_linear(&left, &right, sample_rate, TARGET_SAMPLE_RATE)
}

/// Linearly resamples planar stereo audio from `src_rate` to `dst_rate`.
pub fn resample_stereo_linear(left: &[f32], right: &[f32], src_rate: u32, dst_rate: u32) -> (Vec<f32>, Vec<f32>) {
    let src_len = left.len().min(right.len());
    if src_len == 0 || src_rate == 0 || dst_rate == 0 {
        return (Vec::new(), Vec::new());
    }
    if src_rate == dst_rate {
        return (left[..src_len].to_vec(), right[..src_len].to_vec());
    }
    let dst_len = ((src_len as f64) * (dst_rate as f64) / (src_rate as f64)).round() as usize;
    let dst_len = dst_len.max(1);
    let ratio = (src_rate as f64) / (dst_rate as f64);
    let mut out_l = Vec::with_capacity(dst_len);
    let mut out_r = Vec::with_capacity(dst_len);
    for i in 0..dst_len {
        let pos = (i as f64) * ratio;
        let idx = (pos.floor() as usize).min(src_len - 1);
        let next = (idx + 1).min(src_len - 1);
        let frac = (pos - idx as f64) as f32;
        out_l.push(left[idx] + (left[next] - left[idx]) * frac);
        out_r.push(right[idx] + (right[next] - right[idx]) * frac);
    }
    (out_l, out_r)
}

pub fn chunk_starts(total_frames: usize, chunk_len: usize, hop: usize) -> Vec<usize> {
    if total_frames == 0 || chunk_len == 0 || hop == 0 {
        return Vec::new();
    }
    if total_frames <= chunk_len {
        return vec![0];
    }
    let mut starts = Vec::new();
    let mut start = 0usize;
    while start + chunk_len < total_frames {
        starts.push(start);
        start += hop;
    }
    // Always include a final chunk covering the tail of the song.
    let tail_start = total_frames.saturating_sub(chunk_len);
    if starts.last().copied() != Some(tail_start) {
        starts.push(tail_start);
    }
    starts
}

/// Processes planar stereo audio in overlapping `chunk_len`-sample windows with smooth
/// linear/triangular crossfade overlap-add so chunk boundaries are seamless.
pub fn separate_stereo_chunks<F>(
    left: &[f32],
    right: &[f32],
    chunk_len: usize,
    hop: usize,
    cancel: &AtomicBool,
    mut process_chunk: F,
) -> Result<(Vec<f32>, Vec<f32>), String>
where
    F: FnMut(&[f32], &[f32], usize, usize) -> Result<(Vec<f32>, Vec<f32>), String>,
{
    let total_frames = left.len().min(right.len());
    if total_frames == 0 {
        return Ok((Vec::new(), Vec::new()));
    }
    let starts = chunk_starts(total_frames, chunk_len, hop);
    let total_chunks = starts.len();
    let overlap = chunk_len.saturating_sub(hop);

    let mut acc_l = vec![0.0f64; total_frames];
    let mut acc_r = vec![0.0f64; total_frames];
    let mut weight_sum = vec![0.0f64; total_frames];

    let mut in_l = vec![0.0f32; chunk_len];
    let mut in_r = vec![0.0f32; chunk_len];

    for (chunk_idx, &start) in starts.iter().enumerate() {
        if cancel.load(Ordering::SeqCst) {
            return Err("Cancelled".into());
        }

        let copy_len = (total_frames - start).min(chunk_len);
        in_l[..copy_len].copy_from_slice(&left[start..start + copy_len]);
        in_r[..copy_len].copy_from_slice(&right[start..start + copy_len]);
        if copy_len < chunk_len {
            in_l[copy_len..].fill(0.0);
            in_r[copy_len..].fill(0.0);
        }

        let (out_l, out_r) = process_chunk(&in_l, &in_r, chunk_idx + 1, total_chunks)?;
        if out_l.len() < copy_len || out_r.len() < copy_len {
            return Err("Stem model returned fewer samples than expected.".into());
        }

        let fade_in = if chunk_idx > 0 && overlap > 0 { overlap.min(copy_len) } else { 0 };
        let fade_out = if chunk_idx + 1 < total_chunks && overlap > 0 { overlap.min(copy_len) } else { 0 };

        for i in 0..copy_len {
            let mut w = 1.0f64;
            if fade_in > 0 && i < fade_in {
                w = w.min((i as f64 + 0.5) / (fade_in as f64));
            }
            if fade_out > 0 && i + fade_out >= copy_len {
                let rem = copy_len - i;
                w = w.min((rem as f64 - 0.5).max(0.0) / (fade_out as f64));
            }
            let pos = start + i;
            acc_l[pos] += (out_l[i] as f64) * w;
            acc_r[pos] += (out_r[i] as f64) * w;
            weight_sum[pos] += w;
        }
    }

    let mut result_l = Vec::with_capacity(total_frames);
    let mut result_r = Vec::with_capacity(total_frames);
    for i in 0..total_frames {
        let w = weight_sum[i];
        if w > 0.0 {
            result_l.push((acc_l[i] / w) as f32);
            result_r.push((acc_r[i] / w) as f32);
        } else {
            result_l.push(0.0);
            result_r.push(0.0);
        }
    }
    Ok((result_l, result_r))
}

/// Atomically writes a 16-bit PCM stereo WAV file at `sample_rate` Hz.
pub fn write_stereo_wav_atomic(path: &Path, left: &[f32], right: &[f32], sample_rate: u32) -> Result<(), String> {
    let frames = left.len().min(right.len());
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Could not create stems cache folder: {e}"))?;
    }

    let tmp = unique_temp_path(path);
    let write_res = (|| -> Result<(), String> {
        let mut out = BufWriter::new(File::create(&tmp).map_err(|e| format!("Could not create temp stem WAV: {e}"))?);
        let channels: u16 = 2;
        let bits_per_sample: u16 = 16;
        let block_align = channels * (bits_per_sample / 8);
        let byte_rate = sample_rate * (block_align as u32);
        let data_bytes = (frames as u64)
            .checked_mul(block_align as u64)
            .and_then(|n| u32::try_from(n).ok())
            .ok_or_else(|| "Separated stem is too large for WAV format.".to_string())?;
        let riff_size = 36u32.checked_add(data_bytes).ok_or_else(|| "Separated stem exceeds WAV size limit.".to_string())?;

        out.write_all(b"RIFF")
            .and_then(|_| out.write_all(&riff_size.to_le_bytes()))
            .and_then(|_| out.write_all(b"WAVE"))
            .and_then(|_| out.write_all(b"fmt "))
            .and_then(|_| out.write_all(&16u32.to_le_bytes()))
            .and_then(|_| out.write_all(&1u16.to_le_bytes())) // PCM
            .and_then(|_| out.write_all(&channels.to_le_bytes()))
            .and_then(|_| out.write_all(&sample_rate.to_le_bytes()))
            .and_then(|_| out.write_all(&byte_rate.to_le_bytes()))
            .and_then(|_| out.write_all(&block_align.to_le_bytes()))
            .and_then(|_| out.write_all(&bits_per_sample.to_le_bytes()))
            .and_then(|_| out.write_all(b"data"))
            .and_then(|_| out.write_all(&data_bytes.to_le_bytes()))
            .map_err(|e| format!("Could not write WAV header: {e}"))?;

        for i in 0..frames {
            let l = (left[i].clamp(-1.0, 1.0) * 32767.0).round() as i16;
            let r = (right[i].clamp(-1.0, 1.0) * 32767.0).round() as i16;
            out.write_all(&l.to_le_bytes()).and_then(|_| out.write_all(&r.to_le_bytes())).map_err(|e| format!("Could not write WAV samples: {e}"))?;
        }
        out.flush().map_err(|e| format!("Could not flush WAV file: {e}"))?;
        drop(out);
        atomic_rename(&tmp, path).map_err(|e| format!("Could not finalize stem WAV: {e}"))?;
        Ok(())
    })();

    if write_res.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    write_res
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-stems/unit/audio.rs"]
mod tests;

//! "Start at attack": cuts the silence before a sample's hit when the browser puts it in the map,
//! so the hit plays on the beat and never flams against the player's key (owner direction
//! 2026-12-12). The cut copy goes to dawsu!'s own data folder; the source file never changes.

use crate::sample_checks::{ANTI_CLICK_MARGIN_MS, encode_pcm16_wav};
use dawsu_media_pool::wave::LEAD_SILENCE_LINEAR;
use std::path::{Path, PathBuf};

/// Frames to cut from the start: everything before the first frame at or above -60 dBFS, less a
/// 0.5 ms margin so the cut never clicks. 0 for a sample that starts at once, or is silent.
pub fn lead_frames(samples: &[f32], channels: usize, sample_rate: u32) -> usize {
    let channels = channels.max(1);
    let Some(first) = samples.iter().position(|v| v.is_finite() && v.abs() >= LEAD_SILENCE_LINEAR) else {
        return 0;
    };
    let margin = (ANTI_CLICK_MARGIN_MS * f64::from(sample_rate) / 1000.0).round() as usize;
    (first / channels).saturating_sub(margin)
}

/// The copy of `source` to put in the map: `source` itself when it has no silence to cut, else a
/// 16-bit WAV without the lead-in under `data_root/trimmed/`. Reuses an earlier copy of the same
/// file (same path, size and time).
pub fn stage_trimmed(data_root: &Path, source: &Path) -> Result<PathBuf, String> {
    let clip = dawsu_audio::decode_with_cancel(source, &|| false)?;
    let cut = lead_frames(&clip.samples, clip.channels, clip.sample_rate);
    if cut == 0 {
        return Ok(source.to_path_buf());
    }
    let stamp = std::fs::metadata(source).map_err(|e| format!("Reading {}: {e}", source.display()))?;
    let mtime = stamp.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis());
    let seed = format!("{}|{}|{mtime}", source.display(), stamp.len());
    let hash = dawsu_foundation::digest::sha256_hex(seed.as_bytes());
    let stem = source.file_stem().and_then(|s| s.to_str()).unwrap_or("sample");
    let target = data_root.join("trimmed").join(&hash[..16]).join(format!("{stem}.wav"));
    if target.is_file() {
        return Ok(target);
    }
    let channels = clip.channels.max(1);
    let wav = encode_pcm16_wav(&clip.samples[cut * channels..], clip.sample_rate, channels)?;
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("Creating {}: {e}", parent.display()))?;
    }
    dawsu_foundation::safe_write::write_new(&target, &wav).map_err(|e| format!("Saving the trimmed sample: {e}"))?;
    Ok(target)
}

/// What the browser imports for `source`: the trimmed copy when "Start at attack" is on.
pub fn prepare_import(app: &crate::Application, source: &Path) -> Result<PathBuf, String> {
    if !app.preferences().media_trim_to_attack {
        return Ok(source.to_path_buf());
    }
    stage_trimmed(app.data_root(), source)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_test_support::Scratch;

    fn hit(lead_frames: usize) -> Vec<f32> {
        let mut s = vec![0.0_f32; lead_frames];
        s.extend((0..2_000).map(|i| (i as f32 * 0.3).sin() * 0.8 * (-(i as f32) / 400.0).exp()));
        s
    }

    #[test]
    fn the_lead_in_is_cut_to_half_a_millisecond_before_the_hit() {
        // 48 kHz: 480 frames = 10 ms of silence; the first sound is frame 481 (sin(0) is 0).
        let s = hit(480);
        assert_eq!(lead_frames(&s, 1, 48_000), 481 - 24, "0.5 ms margin = 24 frames");
        let stereo: Vec<f32> = s.iter().flat_map(|v| [*v, 0.0]).collect();
        assert_eq!(lead_frames(&stereo, 2, 48_000), 481 - 24, "frames, not samples");
        assert_eq!(lead_frames(&hit(0), 1, 48_000), 0, "no lead-in: nothing to cut");
        assert_eq!(lead_frames(&hit(10), 1, 48_000), 0, "under the margin: nothing to cut");
        assert_eq!(lead_frames(&[0.0; 100], 1, 48_000), 0, "silence stays as it is");
    }

    #[test]
    fn a_late_sample_is_staged_as_a_trimmed_wav_and_an_on_time_one_is_not() {
        let scratch = Scratch::new("sample-trim");
        let late = scratch.path("pack/late kick.wav");
        std::fs::create_dir_all(late.parent().unwrap()).unwrap();
        std::fs::write(&late, encode_pcm16_wav(&hit(480), 48_000, 1).unwrap()).unwrap();
        let source_bytes = std::fs::read(&late).unwrap();
        let data = scratch.path("data");

        let staged = stage_trimmed(&data, &late).unwrap();
        assert!(staged.starts_with(data.join("trimmed")), "{}", staged.display());
        assert_eq!(staged.file_name().unwrap(), "late kick.wav");
        let clip = dawsu_audio::decode_with_cancel(&staged, &|| false).unwrap();
        let lead = clip.samples.iter().position(|v| v.abs() >= LEAD_SILENCE_LINEAR).unwrap();
        assert!(lead <= 25, "the hit now starts within 0.5 ms: frame {lead}");
        assert_eq!(std::fs::read(&late).unwrap(), source_bytes, "the pack file never changes");
        assert_eq!(stage_trimmed(&data, &late).unwrap(), staged, "the same copy is reused");

        let on_time = scratch.path("pack/tight.wav");
        std::fs::write(&on_time, encode_pcm16_wav(&hit(0), 48_000, 1).unwrap()).unwrap();
        assert_eq!(stage_trimmed(&data, &on_time).unwrap(), on_time);
    }

    #[test]
    fn the_setting_off_imports_the_original() {
        let scratch = Scratch::new("sample-trim-off");
        let late = scratch.path("late.wav");
        std::fs::write(&late, encode_pcm16_wav(&hit(480), 48_000, 1).unwrap()).unwrap();
        let mut app = crate::Application::with_data_root(scratch.path("data"));
        assert!(app.preferences().media_trim_to_attack, "on by default");
        assert_ne!(prepare_import(&app, &late).unwrap(), late);
        app.update_preferences(|p| p.media_trim_to_attack = false);
        assert_eq!(prepare_import(&app, &late).unwrap(), late);
    }
}

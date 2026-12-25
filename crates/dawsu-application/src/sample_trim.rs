//! "Start at attack": cuts the silence before a sample's hit when the browser puts it in the map,
//! so the hit plays on the beat and never flams against the player's key (owner direction
//! 2026-12-12). The cut copy goes to dawsu!'s own data folder; the source file never changes.

use crate::sample_checks::encode_pcm16_wav;
use dawsu_audio::hit_start::ON_TIME_FRAMES;
use dawsu_media_pool::wave::LEAD_SILENCE_LINEAR;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

/// Frames to cut from the start: everything before the first frame at or above -60 dBFS (60 dB
/// under the peak when that is lower, so a soft attack stays whole). No margin:
/// Mapset Verifier shows half a ms as a delay. 0 for a sample that starts at once, or is silent.
pub fn lead_frames(samples: &[f32], channels: usize) -> usize {
    let channels = channels.max(1);
    let samples = &samples[..samples.len() / channels * channels];
    let peak = samples.iter().filter(|v| v.is_finite()).fold(0.0f32, |p, v| p.max(v.abs()));
    if peak < LEAD_SILENCE_LINEAR {
        return 0;
    }
    let Some(first) = samples.iter().position(|v| v.is_finite() && v.abs() >= LEAD_SILENCE_LINEAR * peak.min(1.0)) else {
        return 0;
    };
    let first = first / channels;
    if first > ON_TIME_FRAMES { first } else { 0 }
}

/// A file to put in the map, and whether "Start at hit" may cut it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportSource {
    pub path: PathBuf,
    pub trim: bool,
}

/// What the browser imports for `source` (already checked against its place): cut when "Start at
/// hit" is on, unless `own_file` (a Mapset sample is the map's own file and stays as it is).
pub fn import_source(app: &crate::Application, source: PathBuf, own_file: bool) -> ImportSource {
    ImportSource { trim: !own_file && app.preferences().media_trim_to_attack, path: source }
}

/// Where the trimmed copy of `source` goes: one metadata read, no decode.
fn trimmed_target(data_root: &Path, source: &Path) -> Result<PathBuf, String> {
    let stamp = std::fs::metadata(source).map_err(|e| format!("Reading {}: {e}", source.display()))?;
    let mtime = stamp.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis());
    // "2": cut without the earlier half ms before the hit.
    let seed = format!("2|{}|{}|{mtime}", source.display(), stamp.len());
    let hash = dawsu_foundation::digest::sha256_hex(seed.as_bytes());
    let stem = source.file_stem().and_then(|s| s.to_str()).unwrap_or("sample");
    Ok(data_root.join("trimmed").join(&hash[..16]).join(format!("{stem}.wav")))
}

/// The file to import when that is known without decoding (cheap enough for the UI thread): the
/// source when it is not cut, or the copy an earlier import staged. `None`: [`stage_trimmed`] must
/// decode it, on a worker ([`StageJob`]).
pub fn staged_now(data_root: &Path, source: &ImportSource) -> Option<PathBuf> {
    if !source.trim {
        return Some(source.path.clone());
    }
    trimmed_target(data_root, &source.path).ok().filter(|t| t.is_file())
}

/// The copy of `source` to put in the map: `source` itself when it has no silence to cut, else a
/// 16-bit WAV without the lead-in under `data_root/trimmed/`. Reuses an earlier copy of the same
/// file (same path, size and time). Decodes: never call it on the UI thread.
pub fn stage_trimmed(data_root: &Path, source: &Path) -> Result<PathBuf, String> {
    let target = trimmed_target(data_root, source)?;
    if target.is_file() {
        return Ok(target);
    }
    let clip = dawsu_audio::decode_with_cancel(source, &|| false)?;
    let cut = lead_frames(&clip.samples, clip.channels);
    if cut == 0 {
        return Ok(source.to_path_buf());
    }
    let channels = clip.channels.max(1);
    let wav = encode_pcm16_wav(&clip.samples[cut * channels..], clip.sample_rate, channels)?;
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("Creating {}: {e}", parent.display()))?;
    }
    dawsu_foundation::safe_write::write_new(&target, &wav).map_err(|e| format!("Saving the trimmed sample: {e}"))?;
    Ok(target)
}

/// Stages import sources on a background thread, so the decode, encode and write never block the
/// UI. The results come back in the sources' order.
pub struct StageJob {
    rx: mpsc::Receiver<Vec<Result<PathBuf, String>>>,
}

impl StageJob {
    pub fn start(data_root: PathBuf, sources: Vec<ImportSource>) -> Self {
        let (tx, rx) = mpsc::channel();
        // A thread that cannot start drops `tx`: `try_take` then reports it.
        let _ = std::thread::Builder::new().name("dawsu-trim-stage".into()).spawn(move || {
            let staged = sources.iter().map(|s| if s.trim { stage_trimmed(&data_root, &s.path) } else { Ok(s.path.clone()) }).collect();
            let _ = tx.send(staged);
        });
        Self { rx }
    }

    /// A job that is already done: keeps a finished result in its place in a queue.
    pub fn done(staged: Vec<Result<PathBuf, String>>) -> Self {
        let (tx, rx) = mpsc::channel();
        let _ = tx.send(staged);
        Self { rx }
    }

    /// The staged files, once the worker is done; `None` while it runs. A worker that stopped
    /// without an answer (it panicked, or never started) gives one error.
    pub fn try_take(&self) -> Option<Vec<Result<PathBuf, String>>> {
        match self.rx.try_recv() {
            Ok(staged) => Some(staged),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(vec![Err("Preparing the sample stopped.".to_string())]),
        }
    }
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
    fn the_lead_in_is_cut_up_to_the_hit() {
        // 48 kHz: 480 frames = 10 ms of silence; the first sound is frame 481 (sin(0) is 0).
        let s = hit(480);
        assert_eq!(lead_frames(&s, 1), 481);
        let stereo: Vec<f32> = s.iter().flat_map(|v| [*v, 0.0]).collect();
        assert_eq!(lead_frames(&stereo, 2), 481, "frames, not samples");
        assert_eq!(lead_frames(&hit(0), 1), 0, "no lead-in: nothing to cut");
        assert_eq!(lead_frames(&hit(3), 1), 0, "a few frames: on time");
        assert_eq!(lead_frames(&[0.0; 100], 1), 0, "silence stays as it is");
        let quiet = [vec![0.0; 480], (1..=960).map(|i| 0.005 * (i as f32 / 144.0).min(1.0)).collect()].concat();
        assert_eq!(lead_frames(&quiet, 1), 480, "a soft attack stays whole");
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
        assert_eq!(lead, 0, "the hit now starts at once");
        assert_eq!(std::fs::read(&late).unwrap(), source_bytes, "the pack file never changes");
        assert_eq!(stage_trimmed(&data, &late).unwrap(), staged, "the same copy is reused");

        let on_time = scratch.path("pack/tight.wav");
        std::fs::write(&on_time, encode_pcm16_wav(&hit(0), 48_000, 1).unwrap()).unwrap();
        assert_eq!(stage_trimmed(&data, &on_time).unwrap(), on_time);
    }

    #[test]
    fn the_setting_off_imports_the_original_and_a_staged_copy_is_known_without_a_decode() {
        let scratch = Scratch::new("sample-trim-off");
        let late = scratch.path("late.wav");
        std::fs::write(&late, encode_pcm16_wav(&hit(480), 48_000, 1).unwrap()).unwrap();
        let data = scratch.path("data");
        let mut app = crate::Application::with_data_root(data.clone());
        assert!(app.preferences().media_trim_to_attack, "on by default");
        let source = import_source(&app, late.clone(), false);
        assert!(source.trim);
        assert!(!import_source(&app, late.clone(), true).trim, "the map's own file is never cut");
        assert_eq!(staged_now(&data, &source), None, "not staged yet: a worker must decode it");

        let job = StageJob::start(data.clone(), vec![source.clone(), ImportSource { path: late.clone(), trim: false }]);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        let staged = loop {
            if let Some(staged) = job.try_take() {
                break staged;
            }
            assert!(std::time::Instant::now() < deadline, "the stage worker never answered");
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        let trimmed = staged[0].clone().unwrap();
        assert_ne!(trimmed, late);
        assert_eq!(staged[1], Ok(late.clone()), "an uncut source comes back as it is, in order");
        assert_eq!(staged_now(&data, &source), Some(trimmed), "the staged copy is found with no decode");

        app.update_preferences(|p| p.media_trim_to_attack = false);
        let off = import_source(&app, late.clone(), false);
        assert_eq!(staged_now(&data, &off), Some(late));
    }
}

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
#[path = "../../../tests/crates/dawsu-application/unit/sample_trim.rs"]
mod tests;

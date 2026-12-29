//! Worker-only, in-memory drum monitor. The input already has the session's time origin.
use dawsu_audio::AudioClip;
use dawsu_stems::{self as stems, TARGET_SAMPLE_RATE};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[cfg(test)]
mod tests;

fn check(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Relaxed) { Err("Cancelled".into()) } else { Ok(()) }
}

fn verified(path: &Path, hash: &str, size: u64) -> bool {
    path.parent().is_some_and(|p| p.symlink_metadata().is_ok_and(|m| m.is_dir()))
        && path.symlink_metadata().is_ok_and(|m| m.is_file() && m.len() == size)
        && stems::file_matches_sha256(path, hash)
}

fn runtime_path(root: &Path) -> PathBuf {
    stems::models_dir(root).join(stems::onnxruntime_lib_filename())
}

// ensure_onnxruntime_library also searches beside the executable and honors ORT_DYLIB_PATH.
// Neither is a Timing download, even if it happens to contain the right bytes.
fn checked_runtime(root: &Path, path: &Path, hash: &str, size: u64) -> Result<(), String> {
    if path != runtime_path(root) || !verified(path, hash, size) {
        return Err("Timing needs a verified runtime in its models folder. Clear ORT_DYLIB_PATH for Timing and restart. \
                    If a runtime sits beside the app, use a clean installation and retry the download."
            .into());
    }
    Ok(())
}

fn assets(root: &Path, editor: Option<&Path>, allow_download: bool, cancel: &AtomicBool, progress: &dyn Fn(f32)) -> Result<Option<(PathBuf, PathBuf)>, String> {
    let (_, hash, size) = stems::onnxruntime_package_entry()?;
    let mut model = None;
    let mut runtime = None;
    for dir in [Some(root), editor].into_iter().flatten() {
        check(cancel)?;
        let dir = std::path::absolute(dir).map_err(|e| e.to_string())?;
        let file = stems::default_model_path(&dir);
        if model.is_none() && verified(&file, stems::DEFAULT_MODEL_SHA256, stems::DEFAULT_MODEL_SIZE) {
            model = Some(file);
        }
        check(cancel)?;
        let lib = runtime_path(&dir);
        if runtime.is_none() && verified(&lib, hash, size) {
            runtime = Some(lib);
        }
    }
    check(cancel)?;
    if !allow_download && (model.is_none() || runtime.is_none()) {
        return Ok(None);
    }
    let root = std::path::absolute(root).map_err(|e| e.to_string())?;
    if (model.is_none() || runtime.is_none()) && stems::models_dir(&root).symlink_metadata().is_ok_and(|m| !m.is_dir()) {
        return Err("Timing needs a local models folder for drum separation.".into());
    }
    let runtime = match runtime {
        Some(lib) => lib,
        None => {
            let lib = stems::ensure_onnxruntime_library(&root, cancel, |n, _| {
                progress(0.1 * (n.min(stems::ORT_PACKAGE_SIZE) as f32 / stems::ORT_PACKAGE_SIZE as f32))
            })?;
            check(cancel)?;
            checked_runtime(&root, &lib, hash, size)?;
            lib
        }
    };
    check(cancel)?;
    progress(0.1);
    let model = match model {
        Some(file) => file,
        None => {
            let file = stems::default_model_path(&root);
            let pin = (stems::DEFAULT_MODEL_SHA256, stems::DEFAULT_MODEL_SIZE);
            stems::download_file_atomic(stems::DEFAULT_MODEL_URL, &file, pin, cancel, |n, _| progress(0.1 + 0.15 * (n.min(pin.1) as f32 / pin.1 as f32)))?;
            check(cancel)?;
            if !verified(&file, pin.0, pin.1) {
                return Err("Could not verify the drum model.".into());
            }
            file
        }
    };
    check(cancel)?;
    Ok(Some((runtime, model)))
}

fn check_budget(frames: usize, rate: u32) -> Result<(), String> {
    if !(8000..=192000).contains(&rate) || frames == 0 || frames > rate as usize * 1800 {
        return Err("This song is outside the drum separator's length or sample rate limits.".into());
    }
    Ok(())
}

fn buffer(len: usize) -> Result<Vec<f32>, String> {
    let mut samples = Vec::new();
    samples.try_reserve_exact(len).map_err(|_| "Not enough memory for the drum monitor.")?;
    Ok(samples)
}

// Same linear interpolation as dawsu-stems, always relative to song frame zero.
fn planar(clip: &AudioClip, range: std::ops::Range<usize>, cancel: &AtomicBool) -> Result<(Vec<f32>, Vec<f32>), String> {
    check(cancel)?;
    let mut left = buffer(range.len())?;
    let mut right = buffer(range.len())?;
    let stride = clip.channels;
    let last = clip.samples.len() / stride - 1;
    let ratio = clip.sample_rate as f64 / TARGET_SAMPLE_RATE as f64;
    for i in range {
        if i.is_multiple_of(16384) {
            check(cancel)?;
        }
        let pos = i as f64 * ratio;
        let idx = (pos as usize).min(last);
        let frac = (pos - idx as f64) as f32;
        let sample = |channel: usize| {
            let a = clip.samples[idx * stride + channel];
            let b = clip.samples[(idx + 1).min(last) * stride + channel];
            a + (b - a) * frac
        };
        left.push(sample(0));
        right.push(sample(stride - 1));
    }
    check(cancel)?;
    Ok((left, right))
}

struct Grid {
    window: usize,
    hop: usize,
    limit: usize,
}

// 32 windows use at most 8,341,515 frames (~319 MiB for two input, two output
// and three f64 accumulator planes). Only the final monitor spans the song.
const MODEL: Grid = Grid { window: stems::CHUNK_SAMPLES, hop: stems::HOP_SAMPLES, limit: 32 };

impl Grid {
    fn run(
        &self,
        clip: &AudioClip,
        cancel: &AtomicBool,
        progress: &dyn Fn(f32),
        mut infer: impl FnMut(usize, &[f32], &[f32], &dyn Fn(usize)) -> Result<(Vec<f32>, Vec<f32>), String>,
    ) -> Result<Arc<AudioClip>, String> {
        check(cancel)?;
        if !(1..=2).contains(&clip.channels) || !clip.samples.len().is_multiple_of(clip.channels) {
            return Err("Expected mono or stereo audio.".into());
        }
        let source = clip.samples.len() / clip.channels;
        check_budget(source, clip.sample_rate)?;
        let frames = ((source as f64 * TARGET_SAMPLE_RATE as f64 / clip.sample_rate as f64).round() as usize).max(1);
        let starts = stems::chunk_starts(frames, self.window, self.hop);
        let mut samples = buffer(frames * 2)?;
        let repeats = starts.len().saturating_sub(self.limit).div_ceil(self.limit - 2);
        let work = starts.len() + 2 * repeats;
        let mut first = 0;
        let mut done = 0;
        loop {
            let end = (first + self.limit).min(starts.len());
            let start = starts[first];
            let stop = (starts[end - 1] + self.window).min(frames);
            let (left, right) = planar(clip, start..stop, cancel)?;
            let (l, r) = infer(first, &left, &right, &|i| progress((done + i - 1) as f32 / work as f32))?;
            drop((left, right));
            check(cancel)?;
            if l.len() != stop - start || r.len() != stop - start {
                return Err("Drum separation changed the song length.".into());
            }
            // Repeat two windows. Cut where the preceding window ends and the
            // next batch's first fade-in finishes, before this batch's last
            // window starts. The final batch includes the exact shifted tail.
            let last = end == starts.len();
            let cut = if last { frames } else { starts[end - 2] + (self.window - self.hop) };
            let keep = (samples.len() / 2 - start)..(cut - start);
            let clean = |x: f32| if x.is_finite() { x } else { 0. };
            for (a, b) in l[keep.clone()].chunks(65536).zip(r[keep].chunks(65536)) {
                check(cancel)?;
                for (&x, &y) in a.iter().zip(b) {
                    samples.extend([clean(x), clean(y)]);
                }
            }
            if last {
                break;
            }
            done += end - first;
            first = end - 2;
        }
        check(cancel)?;
        progress(1.);
        Ok(Arc::new(AudioClip { samples, channels: 2, sample_rate: TARGET_SAMPLE_RATE }))
    }
}

pub(super) fn separate(
    root: &Path,
    editor: Option<&Path>,
    clip: &AudioClip,
    allow_download: bool,
    cancel: &AtomicBool,
    progress: &dyn Fn(f32),
) -> Result<Option<Arc<AudioClip>>, String> {
    check(cancel)?;
    let Some((runtime, model)) = assets(root, editor, allow_download, cancel, progress)? else { return Ok(None) };
    progress(0.25);
    let monitor = MODEL.run(clip, cancel, &|p| progress(0.25 + 0.75 * p), |_, left, right, report| {
        stems::run_htdemucs_onnx(&runtime, &model, left, right, cancel, |i, _| report(i))
    })?;
    Ok(Some(monitor))
}

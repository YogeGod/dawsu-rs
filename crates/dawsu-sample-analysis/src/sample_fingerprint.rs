//! Offline sample fingerprinting, persistent cache (`.dawsufp`), tag classification, and
//! acoustic similarity for the Sample Browser.
use crate::drum_classify::{AcousticFeatures, extract_features, sample_tag};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Decode at most 1.5 seconds (@ 48 kHz) per sample so multi-minute background songs never OOM.
pub const MAX_FINGERPRINT_FRAMES: usize = 72_000;
pub const FINGERPRINT_DIM: usize = 11;
/// 4: the drum tags follow the new rules in `drum_classify`.
const CACHE_VERSION: u32 = 4;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SampleFingerprint {
    pub rel_path: String,
    pub size: u64,
    pub mtime_ms: i128,
    pub tag: String,
    pub duration_ms: f64,
    pub vector: [f32; FINGERPRINT_DIM],
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct PersistedCache {
    version: u32,
    entries: Vec<SampleFingerprint>,
}

#[derive(Clone, Debug, Default)]
pub struct SampleFingerprintIndex {
    entries: Vec<SampleFingerprint>,
    by_path: HashMap<String, usize>,
}

impl SampleFingerprintIndex {
    pub fn entry(&self, rel_path: &str) -> Option<&SampleFingerprint> {
        self.by_path.get(rel_path).and_then(|&idx| self.entries.get(idx))
    }

    pub fn similarity_between(&self, anchor_rel: &str, candidate_rel: &str) -> Option<f32> {
        let a = self.entry(anchor_rel)?;
        let b = self.entry(candidate_rel)?;
        Some(similarity_score(&a.vector, &b.vector))
    }

    pub fn from_entries(mut entries: Vec<SampleFingerprint>) -> Self {
        entries.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
        let mut by_path = HashMap::with_capacity(entries.len());
        for (idx, item) in entries.iter().enumerate() {
            by_path.insert(item.rel_path.clone(), idx);
        }
        Self { entries, by_path }
    }

    pub fn cache_file_path(root: &Path, cache_dir: &Path) -> PathBuf {
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        for byte in root.to_string_lossy().as_bytes() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        cache_dir.join(format!("{hash:016x}.dawsufp"))
    }

    /// Walks `root`, reuses cached fingerprints whose `(rel_path, size, mtime_ms)` match live
    /// `std::fs::metadata(&path)`, analyzes only new/changed files up to `MAX_FINGERPRINT_FRAMES`,
    /// and persists updated cache under `cache_dir`. A `root` that cannot be opened (an unplugged
    /// drive) gives back the saved analysis. So do the folders in it that cannot be listed.
    pub fn load_or_update(root: &Path, cache_dir: &Path, max_files: usize) -> Self {
        let mut existing: HashMap<String, SampleFingerprint> = HashMap::new();
        let cache_file = Self::cache_file_path(root, cache_dir);
        if let Ok(bytes) = std::fs::read(&cache_file)
            && let Ok(parsed) = serde_json::from_slice::<PersistedCache>(&bytes)
            && parsed.version == CACHE_VERSION
        {
            for entry in parsed.entries {
                existing.insert(entry.rel_path.clone(), entry);
            }
        }

        if std::fs::read_dir(root).is_err() {
            return Self::from_entries(existing.into_values().collect());
        }

        let mut next_entries = Vec::new();
        let mut unread: Vec<String> = Vec::new();
        let mut stack: Vec<(PathBuf, String)> = vec![(root.to_path_buf(), String::new())];
        while let Some((dir, rel_dir)) = stack.pop() {
            let Ok(read_dir) = std::fs::read_dir(&dir) else {
                unread.push(rel_dir);
                continue;
            };
            let mut subdirs = Vec::new();
            let mut files = Vec::new();
            for item in read_dir {
                let Ok(item) = item else {
                    unread.push(rel_dir.clone());
                    break;
                };
                // Never use `DirEntry::metadata()` on Windows NTFS ($I30 cache can be stale).
                let Ok(ft) = item.file_type() else { continue };
                let name = item.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') {
                    continue;
                }
                let rel = if rel_dir.is_empty() { name.clone() } else { format!("{rel_dir}/{name}") };
                if ft.is_dir() {
                    subdirs.push((item.path(), rel));
                } else if ft.is_file() && is_audio_file(&name) {
                    files.push((item.path(), rel));
                }
            }
            subdirs.sort_by(|a, b| b.1.cmp(&a.1));
            stack.extend(subdirs);
            files.sort_by(|a, b| a.1.cmp(&b.1));

            for (path, rel_path) in files {
                if next_entries.len() >= max_files {
                    break;
                }
                let Ok(meta) = std::fs::metadata(&path) else {
                    // It was listed a moment ago: more likely the drive is gone than the file.
                    next_entries.extend(existing.remove(&rel_path));
                    continue;
                };
                if !meta.is_file() {
                    continue;
                }
                let size = meta.len();
                let mtime_ms = meta.modified().ok().map_or(0, system_time_to_ms);
                if let Some(cached) = existing.remove(&rel_path)
                    && cached.size == size
                    && cached.mtime_ms == mtime_ms
                {
                    next_entries.push(cached);
                    continue;
                }
                let fp = fingerprint_file(&path, rel_path, size, mtime_ms);
                next_entries.push(fp);
            }
            if next_entries.len() >= max_files {
                break;
            }
        }

        let is_in = |rel: &str, dir: &String| dir.is_empty() || rel.strip_prefix(dir.as_str()).is_some_and(|rest| rest.starts_with('/'));
        next_entries.extend(existing.into_values().filter(|entry| unread.iter().any(|dir| is_in(&entry.rel_path, dir))));
        let index = Self::from_entries(next_entries);
        if let Some(parent) = cache_file.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let persisted = PersistedCache { version: CACHE_VERSION, entries: index.entries.clone() };
        if let Ok(json) = serde_json::to_vec(&persisted) {
            let _ = dawsu_foundation::safe_write::write_new(&cache_file, &json);
        }
        index
    }
}

pub(crate) fn features_to_vector(f: Option<AcousticFeatures>) -> [f32; FINGERPRINT_DIM] {
    let Some(f) = f else {
        return [0.0; FINGERPRINT_DIM];
    };
    let clean = |v: f32| if v.is_finite() { v } else { 0.0 };
    [
        clean((f.decay_ms.max(1.0).ln() / 7.5).clamp(0.0, 1.5)),
        clean(f.sub_low.clamp(0.0, 1.0)),
        clean(f.low_mid.clamp(0.0, 1.0)),
        clean(f.mid.clamp(0.0, 1.0)),
        clean(f.high_mid.clamp(0.0, 1.0)),
        clean(f.high.clamp(0.0, 1.0)),
        clean(((f.centroid_hz / 20.0).max(1.0).ln() / 7.0).clamp(0.0, 1.5)),
        clean(((f.peak_hz / 20.0).max(1.0).ln() / 6.0).clamp(0.0, 1.5)),
        clean(f.flatness.clamp(0.0, 1.0)),
        clean((f.zcr * 2.0).clamp(0.0, 1.0)),
        clean((f.crest_factor.max(1.0).ln() / 3.4).clamp(0.0, 1.2)),
    ]
}

fn similarity_score(a: &[f32; FINGERPRINT_DIM], b: &[f32; FINGERPRINT_DIM]) -> f32 {
    let dist_sq: f32 = a
        .iter()
        .zip(b.iter())
        .map(|(x, y)| {
            let d = x - y;
            d * d
        })
        .sum();
    1.0 / (1.0 + dist_sq.sqrt())
}

fn fingerprint_file(path: &Path, rel_path: String, size: u64, mtime_ms: i128) -> SampleFingerprint {
    let clip = dawsu_audio::decode_prefix(path, MAX_FINGERPRINT_FRAMES).ok();
    let features = clip.as_deref().and_then(extract_features);
    let title = dawsu_audio::read_wav_title(path);
    let tag = sample_tag(title.as_deref(), &rel_path, features).to_owned();
    let duration_ms = clip.as_deref().map_or(0.0, dawsu_audio::AudioClip::duration_ms);
    let vector = features_to_vector(features);
    SampleFingerprint { rel_path, size, mtime_ms, tag, duration_ms, vector }
}

fn is_audio_file(name: &str) -> bool {
    Path::new(name).extension().is_some_and(|ext| ["wav", "ogg", "mp3", "flac"].iter().any(|candidate| ext.eq_ignore_ascii_case(candidate)))
}

fn system_time_to_ms(ts: SystemTime) -> i128 {
    match ts.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_millis() as i128,
        Err(e) => -(e.duration().as_millis() as i128),
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-sample-analysis/unit/sample_fingerprint.rs"]
mod tests;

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
mod tests {
    use super::*;

    /// Same bytes as `dawsu_application::sample_checks::encode_pcm16_wav` for one channel.
    fn encode_test_wav(path: &Path, rate: u32, synth: impl FnMut(usize) -> f32, frames: usize) {
        let to_i16 = |value: f32| {
            let clamped = if value.is_finite() { value.clamp(-1.0, 1.0) } else { 0.0 };
            (clamped * 32768.0).round() as i16
        };
        let samples: Vec<i16> = (0..frames).map(synth).map(to_i16).collect();
        std::fs::write(path, dawsu_test_support::wav16(rate, 1, &samples)).unwrap();
    }

    #[test]
    fn cache_reuses_unchanged_and_invalidates_after_windows_mtime_bump() {
        let scratch = dawsu_test_support::Scratch::new("fp-mtime");
        let lib = scratch.path("library");
        let cache_dir = scratch.path("cache");
        std::fs::create_dir_all(&lib).unwrap();
        let kick_path = lib.join("punch.wav");
        encode_test_wav(
            &kick_path,
            44_100,
            |i| {
                let t = i as f32 / 44_100.0;
                (2.0 * std::f32::consts::PI * 65.0 * t).sin() * (-t * 18.0).exp() * 0.9
            },
            4410,
        );
        let idx1 = SampleFingerprintIndex::load_or_update(&lib, &cache_dir, 200);
        assert_eq!(idx1.entries.len(), 1);
        let fp1 = idx1.entry("punch.wav").unwrap().clone();
        assert_eq!(fp1.tag, "Kick");

        // Second scan reuses cached entry cleanly.
        let idx2 = SampleFingerprintIndex::load_or_update(&lib, &cache_dir, 200);
        assert_eq!(idx2.entry("punch.wav").unwrap(), &fp1);

        // Sleep > 30 ms for Windows ~15.6 ms NTFS clock granularity before rewriting with hi-hat audio.
        std::thread::sleep(std::time::Duration::from_millis(40));
        encode_test_wav(
            &kick_path,
            44_100,
            |i| {
                let t = i as f32 / 44_100.0;
                let noise = if i % 2 == 0 { 0.85 } else { -0.85 };
                noise * (-t * 40.0).exp()
            },
            4410,
        );
        let idx3 = SampleFingerprintIndex::load_or_update(&lib, &cache_dir, 200);
        let fp3 = idx3.entry("punch.wav").unwrap();
        assert_ne!(fp3.mtime_ms, fp1.mtime_ms, "expected live mtime change");
        assert_eq!(fp3.tag, "Hat", "updated file audio should re-classify tag");
    }

    #[test]
    fn indexes_flac_files_and_supports_similarity_anchor_lookup() {
        let scratch = dawsu_test_support::Scratch::new("fp-flac");
        let lib = scratch.path("library");
        let cache_dir = scratch.path("cache");
        std::fs::create_dir_all(&lib).unwrap();
        // Filename classification + index inclusion works for .flac even on minimal header-only fixtures.
        std::fs::write(lib.join("tight_snare.flac"), b"fLaC").unwrap();
        let idx = SampleFingerprintIndex::load_or_update(&lib, &cache_dir, 200);
        let entry = idx.entry("tight_snare.flac").expect("flac should be indexed");
        assert_eq!(entry.tag, "Snare");
        assert_eq!(idx.similarity_between("tight_snare.flac", "tight_snare.flac"), Some(1.0));
    }

    #[test]
    fn an_unplugged_library_keeps_its_saved_analysis() {
        let scratch = dawsu_test_support::Scratch::new("fp-unplugged");
        let (lib, away, cache_dir) = (scratch.path("library"), scratch.path("away"), scratch.path("cache"));
        std::fs::create_dir_all(&lib).unwrap();
        for name in ["kick.wav", "snare.wav"] {
            encode_test_wav(&lib.join(name), 44_100, |i| if i % 2 == 0 { 0.5 } else { -0.5 }, 441);
        }
        let entries = || SampleFingerprintIndex::load_or_update(&lib, &cache_dir, 200).entries;
        let saved = || std::fs::read(SampleFingerprintIndex::cache_file_path(&lib, &cache_dir)).unwrap();
        let (analysed, file) = (entries(), saved());
        assert_eq!(analysed.len(), 2);

        std::fs::rename(&lib, &away).unwrap();
        assert_eq!(entries(), analysed, "the saved analysis is still there without the drive");
        assert_eq!(saved(), file, "nothing is written without the drive");
        std::fs::rename(&away, &lib).unwrap();
        assert_eq!(entries(), analysed);
    }

    #[cfg(windows)]
    #[test]
    fn a_folder_that_cannot_be_listed_keeps_its_saved_analysis() {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        let scratch = dawsu_test_support::Scratch::new("fp-unreadable");
        let (drums, cache_dir) = (scratch.path("library/drums"), scratch.path("cache"));
        std::fs::create_dir_all(&drums).unwrap();
        for path in [scratch.path("library/kick.wav"), drums.join("snare.wav"), scratch.path("library/drums2.wav")] {
            encode_test_wav(&path, 44_100, |i| if i % 2 == 0 { 0.5 } else { -0.5 }, 441);
        }
        let entries = || SampleFingerprintIndex::load_or_update(&scratch.path("library"), &cache_dir, 200).entries;
        let analysed = entries();
        assert_eq!(analysed.len(), 3);

        let held = std::fs::File::options().read(true).share_mode(0).custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(&drums).unwrap();
        std::fs::remove_file(scratch.path("library/drums2.wav")).unwrap();
        let names = |entries: Vec<SampleFingerprint>| entries.into_iter().map(|e| e.rel_path).collect::<Vec<_>>();
        assert_eq!(names(entries()), ["drums/snare.wav", "kick.wav"], "only the deleted file is gone");
        drop(held);
        std::fs::remove_file(drums.join("snare.wav")).unwrap();
        assert_eq!(names(entries()), ["kick.wav"]);
    }
}

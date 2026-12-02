//! Background NTFS-safe audio metadata indexing, canonical root containment, and persistent
//! cache for the Cubase-style Media/Pool browser.

use crate::Application;
pub use dawsu_audio::{AudioCodec, AudioFileMetadata};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

/// Hard ceiling on indexed audio files per media root so huge folders stay bounded.
pub const MAX_MEDIA_POOL_FILES: usize = 8_000;
/// Maximum persisted user custom media folders in [`crate::Preferences`].
pub const MAX_CUSTOM_MEDIA_FOLDERS: usize = 16;
/// Explicit plain-English refusal shown when attempting to assign or import a FLAC into osu!.
pub const FLAC_IMPORT_NOTICE: &str =
    "osu! hitsounds require WAV, OGG, or MP3 — preview only for FLAC.";
const CACHE_VERSION: u32 = 1;

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MediaLocation {
    #[default]
    Mapset,
    HitsoundLibrary,
    Custom {
        path: PathBuf,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaSampleEntry {
    pub rel_path: String,
    pub file_name: String,
    pub size_bytes: u64,
    pub mtime_ms: i128,
    pub duration_ms: f64,
    pub sample_rate: u32,
    pub bit_depth: Option<u16>,
    pub channels: u16,
    pub codec: AudioCodec,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct PersistedPoolCache {
    version: u32,
    entries: Vec<MediaSampleEntry>,
}

#[derive(Clone, Debug)]
pub struct MediaPoolIndex {
    pub root: PathBuf,
    entries: Vec<MediaSampleEntry>,
    by_path: HashMap<String, usize>,
}

impl MediaPoolIndex {
    pub fn from_entries(root: PathBuf, mut entries: Vec<MediaSampleEntry>) -> Self {
        entries.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
        let mut by_path = HashMap::with_capacity(entries.len());
        for (idx, item) in entries.iter().enumerate() {
            by_path.insert(item.rel_path.clone(), idx);
        }
        Self {
            root,
            entries,
            by_path,
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn entries(&self) -> &[MediaSampleEntry] {
        &self.entries
    }

    pub fn entry(&self, rel_path: &str) -> Option<&MediaSampleEntry> {
        self.by_path
            .get(rel_path)
            .and_then(|&idx| self.entries.get(idx))
    }

    pub fn cache_file_path(root: &Path, cache_dir: &Path) -> PathBuf {
        let key = normalize_root_key(root);
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        for byte in key.as_bytes() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        cache_dir.join(format!("{hash:016x}.json"))
    }

    /// Walks `root` without following symlinks, reuses cached entries whose `(rel_path, size_bytes,
    /// mtime_ms)` match live `std::fs::metadata(&path)`, and probes headers for new/changed files.
    pub fn scan_with_cache(
        root: &Path,
        cache_dir: &Path,
        max_files: usize,
        progress: Option<&AtomicUsize>,
    ) -> Result<Self, String> {
        if !root.is_dir() {
            return Err(format!("Folder is unavailable: {}", root.display()));
        }
        let cache_file = Self::cache_file_path(root, cache_dir);
        let mut existing: HashMap<String, MediaSampleEntry> = HashMap::new();
        if let Ok(bytes) = std::fs::read(&cache_file)
            && let Ok(parsed) = serde_json::from_slice::<PersistedPoolCache>(&bytes)
            && parsed.version == CACHE_VERSION
        {
            for entry in parsed.entries {
                existing.insert(entry.rel_path.clone(), entry);
            }
        }

        let mut next_entries = Vec::new();
        let mut stack: Vec<(PathBuf, String)> = vec![(root.to_path_buf(), String::new())];
        while let Some((dir, rel_dir)) = stack.pop() {
            let Ok(read_dir) = std::fs::read_dir(&dir) else {
                continue;
            };
            let mut subdirs = Vec::new();
            let mut files = Vec::new();
            for item in read_dir.flatten() {
                // Never use `DirEntry::metadata()` on Windows NTFS ($I30 cache can be stale).
                // `file_type()` also does not follow symlinks, preventing symlink loops.
                let Ok(ft) = item.file_type() else { continue };
                let Ok(name) = item.file_name().into_string() else {
                    continue;
                };
                if name.starts_with('.') || name.contains('\\') {
                    continue;
                }
                let rel = if rel_dir.is_empty() {
                    name.clone()
                } else {
                    format!("{rel_dir}/{name}")
                };
                if ft.is_dir() {
                    subdirs.push((item.path(), rel));
                } else if ft.is_file() && AudioCodec::from_path(Path::new(&name)).is_some() {
                    files.push((item.path(), rel, name));
                }
            }
            subdirs.sort_by(|a, b| b.1.cmp(&a.1));
            stack.extend(subdirs);
            files.sort_by(|a, b| a.1.cmp(&b.1));

            for (path, rel_path, file_name) in files {
                if next_entries.len() >= max_files {
                    break;
                }
                let Ok(meta) = std::fs::metadata(&path) else {
                    continue;
                };
                if !meta.is_file() {
                    continue;
                }
                let size_bytes = meta.len();
                let mtime_ms = meta.modified().ok().map_or(0, system_time_to_ms);
                if let Some(cached) = existing.get(&rel_path)
                    && cached.size_bytes == size_bytes
                    && cached.mtime_ms == mtime_ms
                {
                    next_entries.push(cached.clone());
                } else if let Ok(audio) = dawsu_audio::probe_metadata(&path) {
                    next_entries.push(MediaSampleEntry {
                        rel_path,
                        file_name,
                        size_bytes,
                        mtime_ms,
                        duration_ms: audio.duration_ms,
                        sample_rate: audio.sample_rate,
                        bit_depth: audio.bit_depth,
                        channels: audio.channels,
                        codec: audio.codec,
                    });
                }
                if let Some(counter) = progress {
                    counter.store(next_entries.len(), Ordering::Relaxed);
                }
            }
            if next_entries.len() >= max_files {
                break;
            }
        }

        Ok(Self::from_entries(root.to_path_buf(), next_entries))
    }

    fn save_to_cache(&self, cache_dir: &Path) -> Result<(), String> {
        let cache_file = Self::cache_file_path(&self.root, cache_dir);
        if let Some(parent) = cache_file.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Creating media pool cache dir: {e}"))?;
        }
        let persisted = PersistedPoolCache {
            version: CACHE_VERSION,
            entries: self.entries.clone(),
        };
        let json = serde_json::to_vec(&persisted).map_err(|e| e.to_string())?;
        dawsu_foundation::safe_write::write_new(&cache_file, &json)
            .map_err(|e| format!("Saving media pool cache: {e}"))
    }
}

#[derive(Clone, Debug, Default)]
pub struct MediaPoolSnapshot {
    pub index: Option<Arc<MediaPoolIndex>>,
    pub scanning: bool,
    pub scanned_count: usize,
    pub error: Option<String>,
}

#[derive(Default)]
struct RootScanState {
    index: Option<Arc<MediaPoolIndex>>,
    error: Option<String>,
    generation: u64,
    in_flight_gen: Option<u64>,
    progress: Arc<AtomicUsize>,
}

/// Thread-safe, single-flight, generation-guarded background scanner cache for Media Pool folders.
#[derive(Clone)]
pub struct MediaPoolCache {
    cache_dir: PathBuf,
    inner: Arc<Mutex<HashMap<String, RootScanState>>>,
    write_lock: Arc<Mutex<()>>,
}

struct PoolScanGuard {
    inner: Arc<Mutex<HashMap<String, RootScanState>>>,
    key: String,
    my_gen: u64,
}

impl Drop for PoolScanGuard {
    fn drop(&mut self) {
        let mut map = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = map.get_mut(&self.key)
            && entry.in_flight_gen == Some(self.my_gen)
        {
            entry.in_flight_gen = None;
        }
    }
}

impl MediaPoolCache {
    pub fn new(cache_dir: PathBuf) -> Self {
        Self {
            cache_dir,
            inner: Arc::new(Mutex::new(HashMap::new())),
            write_lock: Arc::new(Mutex::new(())),
        }
    }

    pub fn invalidate(&self, root: &Path) {
        let key = normalize_root_key(root);
        let mut map = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let entry = map.entry(key).or_default();
        entry.generation = entry.generation.wrapping_add(1);
        entry.index = None;
        entry.error = None;
        entry.in_flight_gen = None;
        entry.progress.store(0, Ordering::Relaxed);
    }

    pub fn snapshot(&self, root: &Path) -> MediaPoolSnapshot {
        let key = normalize_root_key(root);
        let map = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let Some(entry) = map.get(&key) else {
            return MediaPoolSnapshot::default();
        };
        MediaPoolSnapshot {
            index: entry.index.clone(),
            scanning: entry.in_flight_gen.is_some(),
            scanned_count: entry.progress.load(Ordering::Relaxed),
            error: entry.error.clone(),
        }
    }

    pub fn ensure_scan(&self, root: PathBuf) -> bool {
        self.ensure_scan_with(root, |root, cache_dir, progress| {
            MediaPoolIndex::scan_with_cache(root, cache_dir, MAX_MEDIA_POOL_FILES, Some(progress))
        })
    }

    fn ensure_scan_with(
        &self,
        root: PathBuf,
        scan: impl FnOnce(&Path, &Path, &AtomicUsize) -> Result<MediaPoolIndex, String>
        + Send
        + 'static,
    ) -> bool {
        let key = normalize_root_key(&root);
        let (my_gen, progress) = {
            let mut map = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let entry = map.entry(key.clone()).or_default();
            if entry.in_flight_gen.is_some() {
                return true;
            }
            if entry.index.is_some() || entry.error.is_some() {
                return false;
            }
            let next_gen = entry.generation.wrapping_add(1);
            entry.generation = next_gen;
            entry.in_flight_gen = Some(next_gen);
            entry.progress.store(0, Ordering::Relaxed);
            (next_gen, Arc::clone(&entry.progress))
        };

        let guard = PoolScanGuard {
            inner: Arc::clone(&self.inner),
            key: key.clone(),
            my_gen,
        };
        let cache = self.clone();
        std::thread::Builder::new()
            .name("dawsu-media-scan".into())
            .spawn(move || {
                let _guard = guard;
                let result = scan(&root, &cache.cache_dir, &progress);
                let commit_arc = {
                    let mut map = cache.inner.lock().unwrap_or_else(|e| e.into_inner());
                    let Some(entry) = map.get_mut(&key) else {
                        return;
                    };
                    if entry.generation != my_gen {
                        return;
                    }
                    match result {
                        Ok(idx) => {
                            let arc = Arc::new(idx);
                            entry.index = Some(Arc::clone(&arc));
                            entry.error = None;
                            Some(arc)
                        }
                        Err(err) => {
                            entry.index = None;
                            entry.error = Some(err);
                            None
                        }
                    }
                };
                if let Some(index) = commit_arc {
                    cache.save_if_current(&key, my_gen, &index);
                }
            })
            .is_ok()
    }

    fn save_if_current(&self, key: &str, expected_gen: u64, index: &MediaPoolIndex) {
        let _write_guard = self.write_lock.lock().unwrap_or_else(|e| e.into_inner());
        let is_current = {
            let map = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            map.get(key)
                .is_some_and(|entry| entry.generation == expected_gen)
        };
        if is_current {
            let _ = index.save_to_cache(&self.cache_dir);
        }
    }
}

/// Validates that `rel_path` stays strictly inside canonical `root` and names a supported audio
/// file (`.wav`, `.ogg`, `.mp3`, or `.flac`). Rejects `..`, absolute segments, and escaping symlinks.
pub fn resolve_media_path(root: &Path, rel_path: &str) -> Result<PathBuf, String> {
    let normalized = rel_path.trim().replace('\\', "/");
    if normalized.is_empty() {
        return Err("Choose a sample file first.".into());
    }
    let rel = Path::new(&normalized);
    let mut has_normal = false;
    for part in rel.components() {
        match part {
            Component::Normal(_) => has_normal = true,
            _ => return Err("Choose a path inside the selected media folder.".into()),
        }
    }
    if !has_normal {
        return Err("Choose a path inside the selected media folder.".into());
    }
    let canonical_root = root
        .canonicalize()
        .map_err(|e| format!("Opening media folder: {e}"))?;
    let canonical_file = canonical_root
        .join(rel)
        .canonicalize()
        .map_err(|e| format!("Opening sample entry: {e}"))?;
    if !canonical_file.starts_with(&canonical_root) {
        return Err("The sample path leaves the selected media folder.".into());
    }
    if !canonical_file.is_file() || AudioCodec::from_path(&canonical_file).is_none() {
        return Err("Choose a WAV, OGG, MP3, or FLAC audio file.".into());
    }
    Ok(canonical_file)
}

/// Resolves an allowlisted media root from `app`'s open mapset, configured hitsound library, or
/// persisted custom media folders.
pub fn resolve_location_root(
    app: &Application,
    location: &MediaLocation,
) -> Result<PathBuf, String> {
    match location {
        MediaLocation::Mapset => app
            .document()
            .and_then(|d| d.path.parent().map(Path::to_path_buf))
            .ok_or_else(|| "Open a difficulty first.".into()),
        MediaLocation::HitsoundLibrary => app
            .preferences()
            .hitsound_library
            .clone()
            .ok_or_else(|| "Choose a hitsound library folder first.".into()),
        MediaLocation::Custom { path } => {
            let wanted = normalize_root_key(path);
            app.preferences()
                .custom_media_folders
                .iter()
                .find(|candidate| normalize_root_key(candidate) == wanted)
                .cloned()
                .ok_or_else(|| {
                    "That custom media folder is no longer configured. Choose the sample again."
                        .into()
                })
        }
    }
}

/// Resolves a sample for `Select` (assign to lane), `+ Import` (add lane), or drag-and-drop:
/// verifies root allowlist, canonical containment, and osu! hitsound format (`WAV`/`OGG`/`MP3`).
pub fn resolve_importable_sample(
    app: &Application,
    location: &MediaLocation,
    rel_path: &str,
) -> Result<PathBuf, String> {
    let root = resolve_location_root(app, location)?;
    let canonical = resolve_media_path(&root, rel_path)?;
    let codec = AudioCodec::from_path(&canonical)
        .ok_or_else(|| "Choose a WAV, OGG, or MP3 sample.".to_string())?;
    if !codec.is_osu_hitsound_format() {
        return Err(FLAC_IMPORT_NOTICE.into());
    }
    Ok(canonical)
}

/// Resolves an allowlisted custom or library root matching `root_path` (used when validating
/// `SampleDrag` payloads whose `library == true`).
pub fn resolve_library_or_custom_location(
    app: &Application,
    root_path: &Path,
) -> Result<MediaLocation, String> {
    let wanted = normalize_root_key(root_path);
    if app
        .preferences()
        .hitsound_library
        .as_deref()
        .is_some_and(|lib| normalize_root_key(lib) == wanted)
    {
        return Ok(MediaLocation::HitsoundLibrary);
    }
    if let Some(found) = app
        .preferences()
        .custom_media_folders
        .iter()
        .find(|dir| normalize_root_key(dir) == wanted)
    {
        return Ok(MediaLocation::Custom {
            path: found.clone(),
        });
    }
    Err("The media folder changed. Choose the sample again.".into())
}

/// Deduplicates and caps persisted custom media folders to [`MAX_CUSTOM_MEDIA_FOLDERS`].
pub fn normalize_custom_folders(folders: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for folder in folders {
        if folder.as_os_str().is_empty() {
            continue;
        }
        let key = normalize_root_key(&folder);
        if seen.insert(key) {
            out.push(folder);
            if out.len() >= MAX_CUSTOM_MEDIA_FOLDERS {
                break;
            }
        }
    }
    out
}

pub(crate) fn normalize_root_key(root: &Path) -> String {
    let resolved = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let mut s = resolved.to_string_lossy().replace('\\', "/");
    while s.len() > 1 && s.ends_with('/') {
        s.pop();
    }
    #[cfg(windows)]
    {
        s.make_ascii_lowercase();
    }
    s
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
    use std::sync::Barrier;
    use std::time::Duration;

    fn write_wav(path: &Path, rate: u32, channels: u16, frames: usize) {
        let samples = vec![0.25f32; frames * usize::from(channels)];
        let bytes = crate::sample_checks::encode_pcm16_wav(&samples, rate, usize::from(channels))
            .unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    #[test]
    fn ntfs_mtime_invalidation_reprobes_modified_sample_and_reuses_unchanged() {
        let scratch = dawsu_test_support::Scratch::new("media-pool-mtime");
        let lib = scratch.path("library");
        let cache_dir = scratch.path("cache");
        std::fs::create_dir_all(lib.join("drums")).unwrap();
        let snare = lib.join("drums/snare.wav");
        write_wav(&snare, 44_100, 1, 4_410);

        let idx1 = MediaPoolIndex::scan_with_cache(&lib, &cache_dir, 100, None).unwrap();
        idx1.save_to_cache(&cache_dir).unwrap();
        let e1 = idx1.entry("drums/snare.wav").unwrap().clone();
        assert_eq!(e1.sample_rate, 44_100);
        assert_eq!(e1.channels, 1);
        assert_eq!(e1.bit_depth, Some(16));
        assert!((e1.duration_ms - 100.0).abs() < 1.0);

        // Warm scan reuses identical entry.
        let idx2 = MediaPoolIndex::scan_with_cache(&lib, &cache_dir, 100, None).unwrap();
        assert_eq!(idx2.entry("drums/snare.wav").unwrap(), &e1);

        // Sleep >= 40 ms for Windows NTFS timestamp granularity before rewriting with 48 kHz stereo.
        std::thread::sleep(Duration::from_millis(45));
        write_wav(&snare, 48_000, 2, 12_000);
        let idx3 = MediaPoolIndex::scan_with_cache(&lib, &cache_dir, 100, None).unwrap();
        let e3 = idx3.entry("drums/snare.wav").unwrap();
        assert_ne!(e3.mtime_ms, e1.mtime_ms);
        assert_eq!(e3.sample_rate, 48_000);
        assert_eq!(e3.channels, 2);
        assert!((e3.duration_ms - 250.0).abs() < 1.0);
    }

    #[test]
    fn scan_guard_recovers_after_panic_and_mid_scan_invalidate_discards_stale_commit() {
        let scratch = dawsu_test_support::Scratch::new("media-pool-concurrency");
        let lib = scratch.path("library");
        let cache_dir = scratch.path("cache");
        std::fs::create_dir_all(&lib).unwrap();
        write_wav(&lib.join("a.wav"), 48_000, 1, 4_800);

        let cache = MediaPoolCache::new(cache_dir.clone());
        assert!(cache.ensure_scan_with(lib.clone(), |_, _, _| panic!("boom")));
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while cache.snapshot(&lib).scanning {
            assert!(std::time::Instant::now() < deadline, "wedged after panic");
            std::thread::sleep(Duration::from_millis(5));
        }

        // Mid-scan invalidate discards stale RAM and disk commit.
        let entered = Arc::new(Barrier::new(2));
        let release = Arc::new(Barrier::new(2));
        let e1 = Arc::clone(&entered);
        let r1 = Arc::clone(&release);
        assert!(cache.ensure_scan_with(lib.clone(), move |root, cdir, p| {
            let res = MediaPoolIndex::scan_with_cache(root, cdir, 100, Some(p));
            e1.wait();
            r1.wait();
            res
        }));
        entered.wait();
        cache.invalidate(&lib);
        release.wait();
        std::thread::sleep(Duration::from_millis(40));
        assert!(cache.snapshot(&lib).index.is_none());
        assert!(
            !MediaPoolIndex::cache_file_path(&lib, &cache_dir).exists(),
            "stale scan must not write cache JSON after invalidation"
        );
    }

    #[test]
    fn path_containment_and_flac_import_gate_enforce_safety() {
        let scratch = dawsu_test_support::Scratch::new("media-pool-safety");
        let lib = scratch.path("lib");
        let outside = scratch.path("outside");
        std::fs::create_dir_all(&lib).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        write_wav(&lib.join("ok.wav"), 44_100, 1, 441);
        write_wav(&outside.join("secret.wav"), 44_100, 1, 441);
        std::fs::write(lib.join("loop.flac"), b"fLaC").unwrap();

        assert!(resolve_media_path(&lib, "ok.wav").is_ok());
        assert!(resolve_media_path(&lib, "loop.flac").is_ok());
        assert!(resolve_media_path(&lib, "../outside/secret.wav").is_err());
        assert!(resolve_media_path(&lib, "").is_err());

        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.update_preferences(|p| p.hitsound_library = Some(lib.clone()));
        assert!(resolve_importable_sample(&app, &MediaLocation::HitsoundLibrary, "ok.wav").is_ok());
        let err = resolve_importable_sample(&app, &MediaLocation::HitsoundLibrary, "loop.flac")
            .unwrap_err();
        assert_eq!(err, FLAC_IMPORT_NOTICE);
        assert!(
            resolve_importable_sample(
                &app,
                &MediaLocation::Custom {
                    path: outside.clone()
                },
                "secret.wav"
            )
            .is_err(),
            "unconfigured custom folder must be rejected"
        );
    }

    #[test]
    fn probes_and_indexes_real_ogg_vorbis_with_lossy_bit_depth_none() {
        let scratch = dawsu_test_support::Scratch::new("media-pool-ogg");
        let lib = scratch.path("lib");
        let cache_dir = scratch.path("cache");
        std::fs::create_dir_all(&lib).unwrap();
        let stereo: Vec<f32> = (0..(44_100 / 2) * 2)
            .map(|i| (i as f32 * 0.03).sin() * 0.4)
            .collect();
        let ogg_bytes = crate::bounce_plan::encode_vorbis_ogg(&stereo, 44_100).unwrap();
        std::fs::write(lib.join("snare_room.ogg"), ogg_bytes).unwrap();

        let idx = MediaPoolIndex::scan_with_cache(&lib, &cache_dir, 100, None).unwrap();
        let entry = idx.entry("snare_room.ogg").expect("ogg should be indexed");
        assert_eq!(entry.codec, AudioCodec::Ogg);
        assert_eq!(entry.sample_rate, 44_100);
        assert_eq!(entry.channels, 2);
        assert_eq!(entry.bit_depth, None);
        assert!(
            (entry.duration_ms - 500.0).abs() < 40.0,
            "expected ~500 ms OGG duration, got {}",
            entry.duration_ms
        );
    }
}

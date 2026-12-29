//! Background NTFS-safe audio metadata indexing, canonical root containment, and persistent
//! cache for the Cubase-style Media/Pool browser.

pub use dawsu_audio::{AudioCodec, AudioFileMetadata};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

/// Ceiling on indexed audio files per media root, far above real sample libraries: it only stops a
/// wrong folder (a whole drive) from filling memory.
pub const MAX_MEDIA_POOL_FILES: usize = 100_000;
/// Ceiling on the folders an index lists, for the same reason. Folders with samples show in the
/// tree whether or not they are listed.
const MAX_LISTED_FOLDERS: usize = 20_000;
const CACHE_VERSION: u32 = 1;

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
    /// The instrument a dawsu! hitsound pack made this file from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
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
    folders: Vec<String>,
    truncated: bool,
}

#[derive(Default)]
struct PackFiles {
    dirs: Vec<(PathBuf, String)>,
    files: Vec<(PathBuf, String, String)>,
}

impl PackFiles {
    fn next(&mut self, folders: &mut Vec<String>) -> Option<(PathBuf, String, String)> {
        while self.files.is_empty() {
            let (dir, rel) = self.dirs.pop()?;
            self.read_dir(dir, rel, folders);
        }
        self.files.pop()
    }

    /// Queues what is in `dir` and adds its subfolders to `folders`.
    fn read_dir(&mut self, dir: PathBuf, rel_dir: String, folders: &mut Vec<String>) {
        let Ok(read_dir) = std::fs::read_dir(&dir) else {
            return;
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
            let rel = if rel_dir.is_empty() { name.clone() } else { format!("{rel_dir}/{name}") };
            if ft.is_dir() {
                subdirs.push((item.path(), rel));
            } else if ft.is_file() && AudioCodec::from_path(Path::new(&name)).is_some() {
                files.push((item.path(), rel, name));
            }
        }
        subdirs.sort_by(|a, b| b.1.cmp(&a.1));
        let room = MAX_LISTED_FOLDERS.saturating_sub(folders.len());
        folders.extend(subdirs.iter().rev().take(room).map(|(_, rel)| rel.clone()));
        self.dirs.extend(subdirs);
        files.sort_by(|a, b| b.1.cmp(&a.1));

        self.files = files;
    }
}

impl MediaPoolIndex {
    pub fn from_entries(root: PathBuf, mut entries: Vec<MediaSampleEntry>) -> Self {
        entries.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
        let mut by_path = HashMap::with_capacity(entries.len());
        for (idx, item) in entries.iter().enumerate() {
            by_path.insert(item.rel_path.clone(), idx);
        }
        Self { root, entries, by_path, folders: Vec::new(), truncated: false }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Whether the scan stopped at its file cap with more audio left in the folder.
    pub fn truncated(&self) -> bool {
        self.truncated
    }

    pub fn entries(&self) -> &[MediaSampleEntry] {
        &self.entries
    }

    /// The folders under the root that the scan came across (`Drums/Kicks`), empty ones included,
    /// in order. Each scan reads them from the disk again; the cache file does not hold them.
    pub fn folders(&self) -> &[String] {
        &self.folders
    }

    pub fn entry(&self, rel_path: &str) -> Option<&MediaSampleEntry> {
        self.by_path.get(rel_path).and_then(|&idx| self.entries.get(idx))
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
    pub fn scan_with_cache(root: &Path, cache_dir: &Path, max_files: usize, progress: Option<&AtomicUsize>) -> Result<Self, String> {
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
        let mut folders = Vec::new();
        let mut truncated = false;
        // Round-robin across top-level packs, including loose files in the root.
        let mut loose = PackFiles::default();
        loose.read_dir(root.to_path_buf(), String::new(), &mut folders);
        let mut packs = std::collections::VecDeque::new();
        while let Some(dir) = loose.dirs.pop() {
            packs.push_back(PackFiles { dirs: vec![dir], files: Vec::new() });
        }
        packs.push_back(loose);
        while let Some(mut pack) = packs.pop_front() {
            let Some((path, rel_path, file_name)) = pack.next(&mut folders) else { continue };
            if next_entries.len() >= max_files {
                truncated = true;
                break;
            }
            packs.push_back(pack);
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
                let title = (audio.codec == AudioCodec::Wav).then(|| dawsu_audio::read_wav_title(&path)).flatten();
                next_entries.push(MediaSampleEntry {
                    title,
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

        let mut index = Self::from_entries(root.to_path_buf(), next_entries);
        folders.sort_unstable();
        index.folders = folders;
        index.truncated = truncated;
        Ok(index)
    }

    fn save_to_cache(&self, cache_dir: &Path) -> Result<(), String> {
        let cache_file = Self::cache_file_path(&self.root, cache_dir);
        if let Some(parent) = cache_file.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("Creating media pool cache dir: {e}"))?;
        }
        let persisted = PersistedPoolCache { version: CACHE_VERSION, entries: self.entries.clone() };
        let json = serde_json::to_vec(&persisted).map_err(|e| e.to_string())?;
        dawsu_foundation::safe_write::write_new(&cache_file, &json).map_err(|e| format!("Saving media pool cache: {e}"))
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
    /// The folder changed while its scan ran: one more scan follows.
    again: bool,
    progress: Arc<AtomicUsize>,
}

/// Thread-safe, single-flight, generation-guarded background scanner cache for Media Pool folders.
#[derive(Clone)]
pub struct MediaPoolCache {
    cache_dir: PathBuf,
    inner: Arc<Mutex<HashMap<String, RootScanState>>>,
    root_keys: Arc<Mutex<HashMap<PathBuf, String>>>,
    write_lock: Arc<Mutex<()>>,
}

struct PoolScanGuard {
    cache: MediaPoolCache,
    root: PathBuf,
    key: String,
    my_gen: u64,
}

impl Drop for PoolScanGuard {
    fn drop(&mut self) {
        let again = {
            let mut map = self.cache.inner.lock().unwrap_or_else(|e| e.into_inner());
            match map.get_mut(&self.key) {
                Some(entry) if entry.in_flight_gen == Some(self.my_gen) => {
                    entry.in_flight_gen = None;
                    std::mem::take(&mut entry.again)
                }
                _ => false,
            }
        };
        if again {
            self.cache.refresh(self.root.clone());
        }
    }
}

impl MediaPoolCache {
    pub fn new(cache_dir: PathBuf) -> Self {
        Self { cache_dir, inner: Arc::new(Mutex::new(HashMap::new())), root_keys: Arc::new(Mutex::new(HashMap::new())), write_lock: Arc::new(Mutex::new(())) }
    }

    /// Resolves and caches the canonical lookup key for `root` so 60 Hz UI polling avoids
    /// calling `Path::canonicalize` on every frame.
    fn key_for(&self, root: &Path) -> String {
        {
            let keys = self.root_keys.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(cached) = keys.get(root) {
                return cached.clone();
            }
        }
        let key = normalize_root_key(root);
        let mut keys = self.root_keys.lock().unwrap_or_else(|e| e.into_inner());
        if keys.len() >= 64 {
            keys.clear();
        }
        keys.insert(root.to_path_buf(), key.clone());
        key
    }

    #[cfg(test)]
    fn cached_root_key_count(&self) -> usize {
        self.root_keys.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    pub fn invalidate(&self, root: &Path) {
        let prev_key = self.root_keys.lock().unwrap_or_else(|e| e.into_inner()).remove(root);
        let key = normalize_root_key(root);
        let stale_prev = prev_key.filter(|prev| prev != &key);
        let mut map = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        for target in stale_prev.into_iter().chain(std::iter::once(key)) {
            let entry = map.entry(target).or_default();
            entry.generation = entry.generation.wrapping_add(1);
            entry.index = None;
            entry.error = None;
            entry.in_flight_gen = None;
            entry.again = false;
            entry.progress.store(0, Ordering::Relaxed);
        }
    }

    pub fn snapshot(&self, root: &Path) -> MediaPoolSnapshot {
        let key = self.key_for(root);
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
        self.ensure_scan_with(root, false, |root, cache_dir, progress| MediaPoolIndex::scan_with_cache(root, cache_dir, MAX_MEDIA_POOL_FILES, Some(progress)))
    }

    /// Rescans `root` while keeping its current list on show until the new one is ready (the
    /// Media tab's folder watcher, P2-04 S6), unlike `invalidate`, which empties it first.
    /// While a scan runs, one more follows it.
    pub fn refresh(&self, root: PathBuf) -> bool {
        self.ensure_scan_with(root, true, |root, cache_dir, progress| MediaPoolIndex::scan_with_cache(root, cache_dir, MAX_MEDIA_POOL_FILES, Some(progress)))
    }

    fn ensure_scan_with(
        &self,
        root: PathBuf,
        keep_shown: bool,
        scan: impl FnOnce(&Path, &Path, &AtomicUsize) -> Result<MediaPoolIndex, String> + Send + 'static,
    ) -> bool {
        let key = self.key_for(&root);
        let (my_gen, progress) = {
            let mut map = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let entry = map.entry(key.clone()).or_default();
            if entry.in_flight_gen.is_some() {
                entry.again |= keep_shown;
                return true;
            }
            if !keep_shown && (entry.index.is_some() || entry.error.is_some()) {
                return false;
            }
            let next_gen = entry.generation.wrapping_add(1);
            entry.generation = next_gen;
            entry.in_flight_gen = Some(next_gen);
            entry.progress.store(0, Ordering::Relaxed);
            (next_gen, Arc::clone(&entry.progress))
        };

        let guard = PoolScanGuard { cache: self.clone(), root: root.clone(), key: key.clone(), my_gen };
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
                        // A refresh that fails keeps the list it had on show.
                        Err(_) if keep_shown && entry.index.is_some() => None,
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
            map.get(key).is_some_and(|entry| entry.generation == expected_gen)
        };
        if is_current {
            let _ = index.save_to_cache(&self.cache_dir);
        }
    }
}

/// Validates that `rel_path` stays strictly inside canonical `root` and names a supported audio
/// file (`.wav`, `.ogg`, `.mp3`, or `.flac`). Rejects `..`, absolute segments, and escaping symlinks.
pub fn resolve_media_path(root: &Path, rel_path: &str) -> Result<PathBuf, String> {
    if rel_path.trim().is_empty() {
        return Err("Choose a sample file first.".into());
    }
    let normalized = rel_path.replace('\\', "/");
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
    let canonical_root = root.canonicalize().map_err(|e| format!("Opening media folder: {e}"))?;
    let canonical_file = canonical_root.join(rel).canonicalize().map_err(|e| format!("Opening sample entry: {e}"))?;
    if !canonical_file.starts_with(&canonical_root) {
        return Err("The sample path leaves the selected media folder.".into());
    }
    if !canonical_file.is_file() || AudioCodec::from_path(&canonical_file).is_none() {
        return Err("Choose a WAV, OGG, MP3, or FLAC audio file.".into());
    }
    Ok(canonical_file)
}

/// Normalizes a root for lookup using the same policy as the metadata cache.
pub fn normalize_root_key(root: &Path) -> String {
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
        let silence = vec![0; frames * usize::from(channels)];
        std::fs::write(path, dawsu_test_support::wav16(rate, channels, &silence)).unwrap();
    }

    #[test]
    fn large_pack_cannot_hide_other_packs_at_the_limit() {
        let scratch = dawsu_test_support::Scratch::new("media-pack-share");
        let lib = scratch.path("library");
        for name in ["A/deep/a.wav", "A/deep/b.wav", "A/deep/c.wav", "B/b.wav", "C/kits/c.wav"] {
            std::fs::create_dir_all(lib.join(name).parent().unwrap()).unwrap();
            write_wav(&lib.join(name), 44_100, 1, 100);
        }
        let index = MediaPoolIndex::scan_with_cache(&lib, &scratch.path("cache"), 4, None).unwrap();
        assert_eq!(index.len(), 4);
        assert!(index.truncated());
        for path in ["A/deep/a.wav", "A/deep/b.wav", "B/b.wav", "C/kits/c.wav"] {
            assert!(index.entry(path).is_some(), "missing {path}");
        }
    }

    #[test]
    fn folders_without_samples_are_listed_and_need_no_cache_file() {
        let scratch = dawsu_test_support::Scratch::new("media-pool-folders");
        let (lib, cache) = (scratch.path("library"), scratch.path("cache"));
        std::fs::create_dir_all(&lib).unwrap();
        assert!(MediaPoolIndex::scan_with_cache(&lib, &cache, 100, None).unwrap().folders().is_empty());
        for dir in ["Empty/Deep", "Kicks", ".hidden"] {
            std::fs::create_dir_all(lib.join(dir)).unwrap();
        }
        write_wav(&lib.join("Kicks/a.wav"), 44_100, 1, 100);
        let index = MediaPoolIndex::scan_with_cache(&lib, &cache, 100, None).unwrap();
        assert_eq!(index.folders(), ["Empty", "Empty/Deep", "Kicks"]);
        assert_eq!(index.len(), 1, "a folder is no sample");
        // Written and read again, as after a restart.
        index.save_to_cache(&cache).unwrap();
        assert_eq!(MediaPoolIndex::scan_with_cache(&lib, &cache, 100, None).unwrap().folders(), index.folders());
    }

    #[test]
    fn truncated_says_when_the_cap_left_audio_out() {
        let scratch = dawsu_test_support::Scratch::new("media-pool-cap");
        let lib = scratch.path("library");
        std::fs::create_dir_all(lib.join("sub")).unwrap();
        for name in ["a.wav", "b.wav", "sub/c.wav"] {
            write_wav(&lib.join(name), 44_100, 1, 100);
        }
        let cache = scratch.path("cache");
        assert!(!MediaPoolIndex::scan_with_cache(&lib, &cache, 3, None).unwrap().truncated(), "exactly the cap: nothing left out");
        let cut = MediaPoolIndex::scan_with_cache(&lib, &cache, 2, None).unwrap();
        assert_eq!(cut.len(), 2);
        assert!(cut.truncated());
        assert!(!MediaPoolIndex::from_entries(lib, Vec::new()).truncated());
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
        assert!(cache.ensure_scan_with(lib.clone(), false, |_, _, _| panic!("boom")));
        let deadline = std::time::Instant::now() + Duration::from_secs(60);
        while cache.snapshot(&lib).scanning {
            assert!(std::time::Instant::now() < deadline, "wedged after panic");
            std::thread::sleep(Duration::from_millis(5));
        }

        // Mid-scan invalidate discards stale RAM and disk commit.
        let entered = Arc::new(Barrier::new(2));
        let release = Arc::new(Barrier::new(2));
        let e1 = Arc::clone(&entered);
        let r1 = Arc::clone(&release);
        assert!(cache.ensure_scan_with(lib.clone(), false, move |root, cdir, p| {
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
        assert!(!MediaPoolIndex::cache_file_path(&lib, &cache_dir).exists(), "stale scan must not write cache JSON after invalidation");
    }

    #[test]
    fn refresh_keeps_the_list_on_show_and_picks_up_a_new_subfolder_file() {
        let scratch = dawsu_test_support::Scratch::new("media-pool-refresh");
        let lib = scratch.path("library");
        std::fs::create_dir_all(lib.join("kicks/deep")).unwrap();
        write_wav(&lib.join("a.wav"), 48_000, 1, 4_800);
        let cache = MediaPoolCache::new(scratch.path("cache"));
        let wait = |cache: &MediaPoolCache| {
            let deadline = std::time::Instant::now() + Duration::from_secs(60);
            while cache.snapshot(&lib).scanning {
                assert!(std::time::Instant::now() < deadline, "scan wedged");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        cache.ensure_scan(lib.clone());
        wait(&cache);
        assert_eq!(cache.snapshot(&lib).index.unwrap().len(), 1);

        std::thread::sleep(Duration::from_millis(45));
        write_wav(&lib.join("kicks/deep/b.wav"), 48_000, 1, 4_800);
        // Hold the refresh mid-scan: the old list must still be on show.
        let (entered, release) = (Arc::new(Barrier::new(2)), Arc::new(Barrier::new(2)));
        let (e1, r1) = (Arc::clone(&entered), Arc::clone(&release));
        assert!(cache.ensure_scan_with(lib.clone(), true, move |root, cdir, p| {
            e1.wait();
            r1.wait();
            MediaPoolIndex::scan_with_cache(root, cdir, 100, Some(p))
        }));
        entered.wait();
        assert_eq!(cache.snapshot(&lib).index.map(|i| i.len()), Some(1), "the list never blanks during a refresh");
        release.wait();
        wait(&cache);
        let index = cache.snapshot(&lib).index.unwrap();
        assert!(index.entry("kicks/deep/b.wav").is_some(), "the new subfolder file appears");
    }

    #[test]
    fn root_key_cache_reuses_normalized_key_until_invalidated() {
        let scratch = dawsu_test_support::Scratch::new("media-pool-root-key-cache");
        let lib = scratch.path("library");
        std::fs::create_dir_all(&lib).unwrap();
        write_wav(&lib.join("a.wav"), 48_000, 1, 4_800);

        let cache = MediaPoolCache::new(scratch.path("cache"));
        cache.ensure_scan(lib.clone());
        let deadline = std::time::Instant::now() + Duration::from_secs(60);
        while cache.snapshot(&lib).scanning {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(cache.snapshot(&lib).index.unwrap().len(), 1);
        assert_eq!(cache.cached_root_key_count(), 1);

        cache.invalidate(&lib);
        assert_eq!(cache.cached_root_key_count(), 0);
    }

    #[test]
    fn resolve_media_path_preserves_leading_spaces_in_folder_names() {
        let scratch = dawsu_test_support::Scratch::new("media-pool-leading-space");
        let root = scratch.path("library");
        let spaced = root.join(" Leading Pack");
        std::fs::create_dir_all(&spaced).unwrap();
        let wav = spaced.join("kick.wav");
        std::fs::write(&wav, b"RIFF0000WAVEfmt ").unwrap();

        let resolved = resolve_media_path(&root, " Leading Pack/kick.wav").expect("leading-space folder must resolve");
        assert_eq!(resolved, wav.canonicalize().unwrap());
        assert!(resolve_media_path(&root, "   ").is_err(), "whitespace-only path must still be rejected");
    }

    #[test]
    fn a_sample_copied_in_during_a_scan_is_in_the_list_in_the_end() {
        let scratch = dawsu_test_support::Scratch::new("media-pool-refresh-during-scan");
        let lib = scratch.path("library");
        std::fs::create_dir_all(&lib).unwrap();
        write_wav(&lib.join("old.wav"), 48_000, 1, 480);
        let cache = MediaPoolCache::new(scratch.path("cache"));
        let (listed, wait_listed) = std::sync::mpsc::channel();
        let (let_go, held) = std::sync::mpsc::channel::<()>();
        assert!(cache.ensure_scan_with(lib.clone(), false, move |root, cdir, p| {
            let found = MediaPoolIndex::scan_with_cache(root, cdir, 100, Some(p));
            listed.send(()).unwrap();
            held.recv().unwrap();
            found
        }));
        wait_listed.recv().unwrap();
        write_wav(&lib.join("new.wav"), 48_000, 1, 480);
        cache.refresh(lib.clone());
        let_go.send(()).unwrap();

        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while cache.snapshot(&lib).index.is_none_or(|index| index.entry("new.wav").is_none()) {
            assert!(std::time::Instant::now() < deadline, "the new sample never appears in the list");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

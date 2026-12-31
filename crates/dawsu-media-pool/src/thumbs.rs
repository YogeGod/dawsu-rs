//! Row waveform thumbnails for the sample browser: decoded on one background worker for the rows
//! on screen only, kept in memory, and saved per place in a small binary cache file beside the
//! index cache. `get` never blocks the UI thread.

use crate::index::{MediaSampleEntry, normalize_root_key, resolve_media_path};
use crate::wave::{AttackTimes, THUMB_COLUMNS, WaveColumns, attack_times};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// At most this many requests wait; older ones are dropped (the rows scrolled away).
pub const MAX_THUMB_QUEUE: usize = 256;
/// A thumbnail decodes at most the first 4 seconds of a file.
pub const THUMB_MAX_SECONDS: usize = 4;
const SAVE_EVERY: usize = 32;
const FORMAT: &[u8; 8] = b"DSTHUMB1";

/// A row thumbnail: the waveform and where its attack is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SampleThumb {
    pub wave: WaveColumns,
    pub attack: AttackTimes,
}

struct Thumb {
    size: u64,
    mtime: i128,
    wave: Arc<SampleThumb>,
}

#[derive(Default)]
struct RootThumbs {
    loaded: bool,
    generation: u64,
    thumbs: HashMap<String, Thumb>,
    /// Files that would not decode, with their stamp, so they are not retried every frame.
    failed: HashMap<String, (u64, i128)>,
    unsaved: usize,
}

struct Job {
    root: PathBuf,
    key: String,
    generation: u64,
    rel_path: String,
    size: u64,
    mtime: i128,
}

#[derive(Default)]
struct State {
    roots: HashMap<String, RootThumbs>,
    queue: VecDeque<Job>,
    queued: HashSet<(String, String)>,
    worker: bool,
    keys: HashMap<PathBuf, String>,
}

/// Thread-safe thumbnail cache; clones share one worker and one memory cache.
#[derive(Clone)]
pub struct ThumbCache {
    cache_dir: PathBuf,
    state: Arc<Mutex<State>>,
}

struct WorkerGuard(Arc<Mutex<State>>);

impl Drop for WorkerGuard {
    /// A worker that panics frees the slot, so the next request starts a new one. A worker that
    /// ends normally frees it itself, under the lock that saw the queue empty.
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.0.lock().unwrap_or_else(|e| e.into_inner()).worker = false;
        }
    }
}

impl ThumbCache {
    pub fn new(cache_dir: PathBuf) -> Self {
        Self { cache_dir, state: Arc::new(Mutex::new(State::default())) }
    }

    fn key(state: &mut State, root: &Path) -> String {
        if let Some(key) = state.keys.get(root) {
            return key.clone();
        }
        let key = normalize_root_key(root);
        if state.keys.len() >= 64 {
            state.keys.clear();
        }
        state.keys.insert(root.to_path_buf(), key.clone());
        key
    }

    /// The thumbnail of `entry` when it is ready and still matches the file's size and time.
    pub fn get(&self, root: &Path, entry: &MediaSampleEntry) -> Option<Arc<SampleThumb>> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let key = Self::key(&mut state, root);
        let thumb = state.roots.get(&key)?.thumbs.get(&entry.rel_path)?;
        (thumb.size == entry.size_bytes && thumb.mtime == entry.mtime_ms).then(|| Arc::clone(&thumb.wave))
    }

    /// Asks for `entry`'s thumbnail. Cheap and idempotent: call it for each row on screen.
    pub fn request(&self, root: &Path, entry: &MediaSampleEntry) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let key = Self::key(&mut state, root);
        let slot = state.roots.entry(key.clone()).or_default();
        let stamp = (entry.size_bytes, entry.mtime_ms);
        if slot.thumbs.get(&entry.rel_path).is_some_and(|t| (t.size, t.mtime) == stamp) || slot.failed.get(&entry.rel_path) == Some(&stamp) {
            return;
        }
        let generation = slot.generation;
        if !state.queued.insert((key.clone(), entry.rel_path.clone())) {
            return;
        }
        state.queue.push_front(Job {
            root: root.to_path_buf(),
            key,
            generation,
            rel_path: entry.rel_path.clone(),
            size: entry.size_bytes,
            mtime: entry.mtime_ms,
        });
        while state.queue.len() > MAX_THUMB_QUEUE {
            if let Some(old) = state.queue.pop_back() {
                state.queued.remove(&(old.key, old.rel_path));
            }
        }
        if !state.worker {
            state.worker = true;
            let cache = self.clone();
            let spawned = std::thread::Builder::new().name("dawsu-thumbs".into()).spawn(move || cache.work());
            if spawned.is_err() {
                state.worker = false;
            }
        }
    }

    /// Whether thumbnails are still being made (the UI repaints a little later while true).
    pub fn busy(&self) -> bool {
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.worker || !state.queue.is_empty()
    }

    /// Forgets the place's thumbnails in memory and drops its waiting requests (Refresh). The file
    /// on disk is reread; entries whose size or time changed are made again.
    pub fn invalidate(&self, root: &Path) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let key = normalize_root_key(root);
        state.keys.remove(root);
        let slot = state.roots.entry(key.clone()).or_default();
        let generation = slot.generation.wrapping_add(1);
        *slot = RootThumbs { generation, ..RootThumbs::default() };
        state.queue.retain(|j| j.key != key);
        state.queued.retain(|(k, _)| k != &key);
    }

    /// Drops thumbnails of files the place's index no longer has (deleted or renamed files), so
    /// the cache file does not grow forever. Call it when a new index arrives.
    pub fn retain_only(&self, root: &Path, entries: &[MediaSampleEntry]) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let key = Self::key(&mut state, root);
        let Some(slot) = state.roots.get_mut(&key).filter(|r| r.loaded) else { return };
        let live: HashSet<&str> = entries.iter().map(|e| e.rel_path.as_str()).collect();
        let before = slot.thumbs.len();
        slot.thumbs.retain(|rel, _| live.contains(rel.as_str()));
        slot.failed.retain(|rel, _| live.contains(rel.as_str()));
        if slot.thumbs.len() != before {
            slot.unsaved += 1;
        }
    }

    fn cache_file(&self, key: &str) -> PathBuf {
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        for byte in key.as_bytes() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        self.cache_dir.join(format!("thumbs-{hash:016x}.bin"))
    }

    fn work(&self) {
        let _guard = WorkerGuard(Arc::clone(&self.state));
        loop {
            let (job, load) = {
                let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
                let Some(job) = state.queue.pop_front() else {
                    let keys: Vec<String> = state.roots.iter().filter(|(_, r)| r.unsaved > 0).map(|(k, _)| k.clone()).collect();
                    if keys.is_empty() {
                        // Free the slot under the lock that saw the queue empty: a request after
                        // this starts a new worker instead of waiting on this one.
                        state.worker = false;
                        return;
                    }
                    drop(state);
                    keys.iter().for_each(|k| self.save(k));
                    continue;
                };
                state.queued.remove(&(job.key.clone(), job.rel_path.clone()));
                let load = state.roots.get(&job.key).is_none_or(|r| !r.loaded);
                (job, load)
            };
            if load {
                let read = read_cache(&self.cache_file(&job.key));
                let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
                let slot = state.roots.entry(job.key.clone()).or_default();
                if slot.generation == job.generation && !slot.loaded {
                    slot.loaded = true;
                    for (rel, thumb) in read {
                        slot.thumbs.entry(rel).or_insert(thumb);
                    }
                }
            }
            let done = {
                let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
                state.roots.get(&job.key).and_then(|r| r.thumbs.get(&job.rel_path)).is_some_and(|t| t.size == job.size && t.mtime == job.mtime)
            };
            if done {
                continue;
            }
            let wave = make_thumb(&job.root, &job.rel_path);
            let save = {
                let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
                let Some(slot) = state.roots.get_mut(&job.key).filter(|r| r.generation == job.generation) else {
                    continue;
                };
                match wave {
                    Some(wave) => {
                        slot.thumbs.insert(job.rel_path, Thumb { size: job.size, mtime: job.mtime, wave: Arc::new(wave) });
                        slot.unsaved += 1;
                    }
                    None => {
                        slot.failed.insert(job.rel_path, (job.size, job.mtime));
                    }
                }
                slot.unsaved >= SAVE_EVERY
            };
            if save {
                self.save(&job.key);
            }
        }
    }

    fn save(&self, key: &str) {
        let bytes = {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            let Some(slot) = state.roots.get_mut(key) else { return };
            slot.unsaved = 0;
            encode(&slot.thumbs)
        };
        let path = self.cache_file(key);
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = dawsu_foundation::safe_write::write_new(&path, &bytes);
    }

    #[cfg(test)]
    fn wait_idle(&self) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while self.busy() {
            assert!(std::time::Instant::now() < deadline, "thumbnail worker did not finish");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
}

fn make_thumb(root: &Path, rel_path: &str) -> Option<SampleThumb> {
    let path = resolve_media_path(root, rel_path).ok()?;
    let meta = dawsu_audio::probe_metadata(&path).ok();
    // osu!'s 44-byte silent WAV has no frames: a flat thumbnail, not a failure.
    if meta.is_some_and(|m| m.duration_ms == 0.0) {
        return Some(SampleThumb { wave: WaveColumns::from_samples(&[], 1, THUMB_COLUMNS), attack: AttackTimes::default() });
    }
    let max_frames = meta.map_or(48_000, |m| m.sample_rate.max(1) as usize) * THUMB_MAX_SECONDS;
    let clip = dawsu_audio::decode_prefix_with_cancel(&path, max_frames, &|| false).ok()?;
    Some(SampleThumb {
        wave: WaveColumns::from_samples(&clip.samples, clip.channels, THUMB_COLUMNS),
        attack: attack_times(&clip.samples, clip.channels, clip.sample_rate),
    })
}

fn encode(thumbs: &HashMap<String, Thumb>) -> Vec<u8> {
    let mut out = Vec::with_capacity(16 + thumbs.len() * (THUMB_COLUMNS * 3 + 64));
    out.extend_from_slice(FORMAT);
    out.extend_from_slice(&(thumbs.len() as u32).to_le_bytes());
    for (rel, t) in thumbs {
        let name = rel.as_bytes();
        let Ok(name_len) = u16::try_from(name.len()) else { continue };
        let Ok(n) = u16::try_from(t.wave.wave.len()) else { continue };
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(name);
        out.extend_from_slice(&t.size.to_le_bytes());
        out.extend_from_slice(&t.mtime.to_le_bytes());
        out.extend_from_slice(&t.wave.attack.lead_ms.to_le_bytes());
        out.extend_from_slice(&t.wave.attack.impact_ms.to_le_bytes());
        out.extend_from_slice(&n.to_le_bytes());
        out.extend(t.wave.wave.min.iter().map(|v| *v as u8));
        out.extend(t.wave.wave.max.iter().map(|v| *v as u8));
        out.extend_from_slice(&t.wave.wave.rms);
    }
    out
}

/// Reads a cache file; a missing, foreign or cut file gives what it holds up to the damage.
fn read_cache(path: &Path) -> Vec<(String, Thumb)> {
    let Ok(bytes) = std::fs::read(path) else { return Vec::new() };
    decode(&bytes)
}

fn decode(bytes: &[u8]) -> Vec<(String, Thumb)> {
    let mut out = Vec::new();
    if bytes.get(..8) != Some(FORMAT.as_slice()) {
        return out;
    }
    let mut at = 12;
    let take = |at: &mut usize, n: usize| -> Option<&[u8]> {
        let s = bytes.get(*at..*at + n)?;
        *at += n;
        Some(s)
    };
    while at < bytes.len() {
        let Some(name_len) = take(&mut at, 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize) else { break };
        let Some(name) = take(&mut at, name_len).and_then(|b| String::from_utf8(b.to_vec()).ok()) else { break };
        let Some(size) = take(&mut at, 8).map(|b| u64::from_le_bytes(b.try_into().unwrap_or_default())) else { break };
        let Some(mtime) = take(&mut at, 16).map(|b| i128::from_le_bytes(b.try_into().unwrap_or_default())) else { break };
        let f32_at = |b: &[u8]| f32::from_le_bytes(b.try_into().unwrap_or_default());
        let Some(lead_ms) = take(&mut at, 4).map(f32_at) else { break };
        let Some(impact_ms) = take(&mut at, 4).map(f32_at) else { break };
        let Some(n) = take(&mut at, 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize) else { break };
        let (Some(min), Some(max), Some(rms)) = (take(&mut at, n), take(&mut at, n), take(&mut at, n)) else { break };
        let wave = WaveColumns { min: min.iter().map(|v| *v as i8).collect(), max: max.iter().map(|v| *v as i8).collect(), rms: rms.to_vec() };
        out.push((name, Thumb { size, mtime, wave: Arc::new(SampleThumb { wave, attack: AttackTimes { lead_ms, impact_ms } }) }));
    }
    out
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-media-pool/unit/thumbs/tests.rs"]
mod tests;

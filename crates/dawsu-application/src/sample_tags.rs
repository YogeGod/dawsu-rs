//! Favorites and user tags for samples, saved in `sample-tags.json` in dawsu!'s data folder (never
//! beside pack or map files). Loaded and saved on background threads. Edits wait until the file is
//! read, and a file this build cannot read is never overwritten.

use crate::browser_query::FileTags;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub const SAMPLE_TAGS_FILE: &str = "sample-tags.json";
const FORMAT: u32 = 1;

/// Where the store is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TagsState {
    NotLoaded,
    Loading,
    Ready,
    /// The file is there but this build cannot read it; it is kept as it is and nothing is saved.
    Refused(String),
}

#[derive(Default, Serialize, Deserialize)]
struct StoredFile {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    favorite: bool,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    tags: BTreeSet<String>,
}

#[derive(Serialize, Deserialize)]
struct TagsFile {
    format: u32,
    /// Key: the place's root key (`normalize_root_key`), `|`, the file's `rel_path`.
    #[serde(default)]
    files: BTreeMap<String, StoredFile>,
}

#[derive(Default)]
struct Inner {
    state: Option<TagsState>,
    files: BTreeMap<String, StoredFile>,
    revision: u64,
    pending: Option<Vec<u8>>,
    writing: bool,
    /// Why the last write failed; `None` after one that worked.
    save_problem: Option<String>,
}

/// The store. Clones share it.
#[derive(Clone)]
pub struct SampleTagStore {
    path: PathBuf,
    inner: Arc<Mutex<Inner>>,
}

/// Only for a writer that panics. One that ends normally clears `writing` itself, and a new one may run by now.
struct WriterGuard(Arc<Mutex<Inner>>);
impl Drop for WriterGuard {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.0.lock().unwrap_or_else(|e| e.into_inner()).writing = false;
        }
    }
}

fn save_problem(error: impl std::fmt::Display) -> String {
    format!("Stars and tags could not be saved: {error}. Your next star or tag tries again.")
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(save_problem)?;
    }
    dawsu_foundation::safe_write::write_new(path, bytes).map_err(save_problem)
}

fn key(root_key: &str, rel_path: &str) -> String {
    format!("{root_key}|{rel_path}")
}

fn read(path: &Path) -> Result<BTreeMap<String, StoredFile>, String> {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(e) => return Err(format!("Could not read {}: {e}", path.display())),
    };
    let file: TagsFile = serde_json::from_slice(&bytes).map_err(|_| format!("{} is damaged; tags are read-only until it is fixed.", path.display()))?;
    if file.format != FORMAT {
        return Err(format!("{} is from a newer dawsu!; tags are read-only.", path.display()));
    }
    Ok(file.files)
}

impl SampleTagStore {
    /// A store for `data_root/sample-tags.json`. Nothing is read until [`Self::ensure_loaded`].
    pub fn new(data_root: &Path) -> Self {
        Self { path: data_root.join(SAMPLE_TAGS_FILE), inner: Arc::new(Mutex::new(Inner::default())) }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Starts reading the file on a background thread, once.
    pub fn ensure_loaded(&self) {
        let mut inner = self.lock();
        if inner.state.is_some() {
            return;
        }
        inner.state = Some(TagsState::Loading);
        let (path, shared) = (self.path.clone(), Arc::clone(&self.inner));
        let spawned = std::thread::Builder::new().name("dawsu-tags-load".into()).spawn(move || {
            let result = read(&path);
            let mut inner = shared.lock().unwrap_or_else(|e| e.into_inner());
            match result {
                Ok(files) => {
                    inner.files = files;
                    inner.state = Some(TagsState::Ready);
                }
                Err(reason) => inner.state = Some(TagsState::Refused(reason)),
            }
            inner.revision += 1;
        });
        if spawned.is_err() {
            inner.state = Some(TagsState::Refused("Could not start reading the tags file.".into()));
        }
    }

    pub fn state(&self) -> TagsState {
        self.lock().state.clone().unwrap_or(TagsState::NotLoaded)
    }

    /// Why the last star or tag is not in the file yet.
    pub fn save_problem(&self) -> Option<String> {
        self.lock().save_problem.clone()
    }

    /// Changes whenever the tags change (load included): part of the browser's cache key.
    pub fn revision(&self) -> u64 {
        self.lock().revision
    }

    /// This place's favorites and tags by `rel_path`.
    pub fn files_for_root(&self, root_key: &str) -> HashMap<String, FileTags> {
        let prefix = format!("{root_key}|");
        self.lock()
            .files
            .range(prefix.clone()..)
            .take_while(|(k, _)| k.starts_with(&prefix))
            .map(|(k, f)| (k[prefix.len()..].to_string(), FileTags { favorite: f.favorite, tags: f.tags.clone() }))
            .collect()
    }

    /// Every user tag name in use, in name order.
    pub fn tag_names(&self) -> BTreeSet<String> {
        self.lock().files.values().flat_map(|f| f.tags.iter().cloned()).collect()
    }

    /// Favorites all of `rel_paths`, or un-favorites them when all already are. `false` while the
    /// store is not ready (nothing changes).
    pub fn toggle_favorite(&self, root_key: &str, rel_paths: &[String]) -> bool {
        self.edit(|files| {
            let all = rel_paths.iter().all(|r| files.get(&key(root_key, r)).is_some_and(|f| f.favorite));
            for r in rel_paths {
                files.entry(key(root_key, r)).or_default().favorite = !all;
            }
        })
    }

    /// Adds `tag` to all of `rel_paths` (`on`), or removes it from all of them. The name is trimmed;
    /// an empty name changes nothing.
    pub fn set_tag(&self, root_key: &str, rel_paths: &[String], tag: &str, on: bool) -> bool {
        let tag = tag.trim();
        if tag.is_empty() || rel_paths.is_empty() {
            return false;
        }
        self.edit(|files| {
            for r in rel_paths {
                if on {
                    files.entry(key(root_key, r)).or_default().tags.insert(tag.to_string());
                } else if let Some(f) = files.get_mut(&key(root_key, r)) {
                    f.tags.remove(tag);
                }
            }
        })
    }

    fn edit(&self, change: impl FnOnce(&mut BTreeMap<String, StoredFile>)) -> bool {
        let mut inner = self.lock();
        if inner.state != Some(TagsState::Ready) {
            return false;
        }
        change(&mut inner.files);
        inner.files.retain(|_, f| f.favorite || !f.tags.is_empty());
        inner.revision += 1;
        let file = TagsFile { format: FORMAT, files: std::mem::take(&mut inner.files) };
        let bytes = serde_json::to_vec_pretty(&file).unwrap_or_default();
        inner.files = file.files;
        inner.pending = Some(bytes);
        if !inner.writing {
            inner.writing = true;
            let (path, shared) = (self.path.clone(), Arc::clone(&self.inner));
            let spawned = std::thread::Builder::new().name("dawsu-tags-save".into()).spawn(move || {
                let _guard = WriterGuard(Arc::clone(&shared));
                let mut inner = shared.lock().unwrap_or_else(|e| e.into_inner());
                // The newest snapshot wins; older ones waiting are dropped.
                while let Some(bytes) = inner.pending.take() {
                    drop(inner);
                    let problem = write(&path, &bytes).err();
                    inner = shared.lock().unwrap_or_else(|e| e.into_inner());
                    inner.save_problem = problem;
                }
                // Under the lock that saw nothing waiting: the next edit starts a new writer.
                inner.writing = false;
            });
            if let Err(error) = spawned {
                inner.writing = false;
                inner.save_problem = Some(save_problem(error));
            }
        }
        true
    }

    /// Waits for the reader and the writer (tests).
    #[cfg(test)]
    pub(crate) fn wait_idle(&self) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        loop {
            {
                let inner = self.lock();
                if inner.state != Some(TagsState::Loading) && !inner.writing && inner.pending.is_none() {
                    return;
                }
            }
            assert!(std::time::Instant::now() < deadline, "tags store did not settle");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_test_support::Scratch;

    fn rels(names: &[&str]) -> Vec<String> {
        names.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn favorites_and_tags_round_trip_through_the_file() {
        let scratch = Scratch::new("tags-roundtrip");
        let store = SampleTagStore::new(&scratch.path("data"));
        assert_eq!(store.state(), TagsState::NotLoaded);
        assert!(!store.toggle_favorite("e:/lib", &rels(&["a.wav"])), "no edit before the file is read");
        store.ensure_loaded();
        store.wait_idle();
        assert_eq!(store.state(), TagsState::Ready, "a missing file is an empty store");
        assert!(store.toggle_favorite("e:/lib", &rels(&["a.wav", "Kit/b.wav"])));
        assert!(store.set_tag("e:/lib", &rels(&["a.wav"]), " Punchy ", true));
        assert!(!store.set_tag("e:/lib", &rels(&["a.wav"]), "  ", true), "an empty name is no tag");
        assert!(store.toggle_favorite("e:/other", &rels(&["a.wav"])));
        store.wait_idle();

        let again = SampleTagStore::new(&scratch.path("data"));
        again.ensure_loaded();
        again.wait_idle();
        let lib = again.files_for_root("e:/lib");
        assert_eq!(lib.len(), 2, "only this place's files: {lib:?}");
        assert!(lib["a.wav"].favorite && lib["a.wav"].tags.contains("Punchy"));
        assert!(lib["Kit/b.wav"].favorite);
        assert_eq!(again.tag_names(), BTreeSet::from(["Punchy".to_string()]));

        // Un-favorite both: b has nothing left and is dropped from the file.
        let before = again.revision();
        assert!(again.toggle_favorite("e:/lib", &rels(&["a.wav", "Kit/b.wav"])));
        assert!(again.revision() > before);
        assert!(!again.files_for_root("e:/lib").contains_key("Kit/b.wav"));

        // Removing a tag from a mixed selection removes it; it never adds it to the others.
        assert!(again.set_tag("e:/lib", &rels(&["a.wav", "Kit/c.wav"]), "Punchy", false));
        let lib = again.files_for_root("e:/lib");
        assert!(!lib.contains_key("a.wav"), "a file with no tag and no star leaves the file: {lib:?}");
        assert!(!lib.contains_key("Kit/c.wav"), "{lib:?}");
        assert!(again.tag_names().is_empty());
        again.wait_idle();
    }

    #[test]
    fn a_file_this_build_cannot_read_is_never_overwritten() {
        let scratch = Scratch::new("tags-refused");
        let data = scratch.path("data");
        std::fs::create_dir_all(&data).unwrap();
        for bytes in [br#"{"format": 2, "files": {}, "colors": {}}"#.as_slice(), b"{ not json".as_slice()] {
            std::fs::write(data.join(SAMPLE_TAGS_FILE), bytes).unwrap();
            let store = SampleTagStore::new(&data);
            store.ensure_loaded();
            store.wait_idle();
            assert!(matches!(store.state(), TagsState::Refused(_)), "{:?}", store.state());
            for _ in 0..3 {
                assert!(!store.toggle_favorite("e:/lib", &rels(&["a.wav"])));
            }
            store.wait_idle();
            assert_eq!(std::fs::read(data.join(SAMPLE_TAGS_FILE)).unwrap(), bytes, "the file stays byte for byte");
        }
    }

    #[test]
    fn stars_that_cannot_be_saved_say_so_until_a_save_works() {
        let scratch = Scratch::new("tags-save-fails");
        let data = scratch.path("data");
        let store = SampleTagStore::new(&data);
        store.ensure_loaded();
        store.wait_idle();
        // A file sits where the data folder should be.
        std::fs::write(&data, b"in the way").unwrap();
        assert!(store.toggle_favorite("e:/lib", &rels(&["a.wav"])));
        store.wait_idle();
        let problem = store.save_problem().expect("the mapper is told");
        assert!(problem.starts_with("Stars and tags could not be saved: "), "{problem}");
        assert!(problem.ends_with(" Your next star or tag tries again."), "{problem}");

        std::fs::remove_file(&data).unwrap();
        assert!(store.toggle_favorite("e:/lib", &rels(&["b.wav"])));
        store.wait_idle();
        assert_eq!(store.save_problem(), None);
        let again = SampleTagStore::new(&data);
        again.ensure_loaded();
        again.wait_idle();
        let lib = again.files_for_root("e:/lib");
        assert!(lib.len() == 2 && lib["a.wav"].favorite && lib["b.wav"].favorite, "both stars are in the file: {lib:?}");
    }

    #[test]
    fn a_star_set_while_the_writer_ends_is_written_too() {
        use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
        use std::time::{Duration, Instant};
        let scratch = Scratch::new("tags-writer-ends");
        let store = SampleTagStore::new(&scratch.path("data"));
        store.ensure_loaded();
        store.wait_idle();
        let stop = AtomicBool::new(false);
        let mut forgotten = false;
        std::thread::scope(|scope| {
            // Readers fight for the lock, so the writer takes longer to end.
            for _ in 0..3 {
                scope.spawn(|| {
                    while !stop.load(Relaxed) {
                        std::hint::black_box(store.files_for_root("e:/lib"));
                    }
                });
            }
            let started = Instant::now();
            for round in 0u64.. {
                if forgotten || started.elapsed() > Duration::from_secs(1) {
                    break;
                }
                store.toggle_favorite("e:/lib", &rels(&["a.wav"]));
                // Until the writer has taken the edit. An edit that waits while nobody writes stays forgotten.
                let taken = loop {
                    let inner = store.lock();
                    forgotten = inner.pending.is_some() && !inner.writing;
                    if forgotten || inner.pending.is_none() {
                        break inner;
                    }
                    drop(inner);
                    std::thread::yield_now();
                };
                // The file is written meanwhile, and the writer waits for the lock to look for more edits.
                std::thread::sleep(Duration::from_millis(3));
                drop(taken);
                // The next edit comes 0 to 0.1 ms later, so some meet the writer as it ends.
                let next = Instant::now() + Duration::from_micros(round % 100);
                while Instant::now() < next {
                    std::hint::spin_loop();
                }
            }
            stop.store(true, Relaxed);
        });
        assert!(!forgotten, "a star waits to be saved and nobody writes it");
        store.wait_idle();
    }
}

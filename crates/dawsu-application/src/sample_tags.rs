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

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    dawsu_foundation::safe_write::write_new(path, bytes).map_err(|e| e.to_string())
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

    /// Why the last star or tag is not in the file yet. The next one tries again.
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
                inner.save_problem = Some(error.to_string());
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
#[path = "../../../tests/crates/dawsu-application/unit/sample_tags.rs"]
mod tests;

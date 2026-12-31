//! Live folder watching for the Media tab (P2-04 S6): a cheap fingerprint of a library's folders
//! (directory paths and their live modified times, never file contents), taken on a worker
//! thread at most once a second while the tab is shown. A new folder state counts only once two
//! readings in a row agree, so a long copy does not restart the rescan again and again.

use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Folders looked at per fingerprint; in a bigger library the folders past this are not watched.
pub const MAX_WATCHED_FOLDERS: usize = 4_000;
const CHECK_EVERY: Duration = Duration::from_secs(1);

/// The folders under `root` (it included) with their live modified times, hashed. A file added
/// to or removed from any watched folder changes its folder's modified time on NTFS and ext4.
pub fn folder_fingerprint(root: &Path, max_folders: usize) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    let mut stack = vec![root.to_path_buf()];
    let mut seen = 0;
    while let Some(dir) = stack.pop() {
        if seen >= max_folders {
            break;
        }
        seen += 1;
        dir.hash(&mut hasher);
        // NTFS caches DirEntry metadata; read the live modified time from the path itself.
        std::fs::metadata(&dir).and_then(|m| m.modified()).ok().hash(&mut hasher);
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        let mut subdirs: Vec<PathBuf> = entries.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()).collect();
        subdirs.sort();
        stack.extend(subdirs.into_iter().rev());
    }
    hasher.finish()
}

struct InFlight(Arc<std::sync::atomic::AtomicBool>);

impl Drop for InFlight {
    fn drop(&mut self) {
        self.0.store(false, std::sync::atomic::Ordering::Release);
    }
}

/// Watches one folder at a time for the Media tab.
#[derive(Default)]
pub struct FolderWatch {
    root: Option<PathBuf>,
    last_check: Option<Instant>,
    settled: Option<u64>,
    candidate: Option<u64>,
    reading: Arc<Mutex<Option<u64>>>,
    in_flight: Arc<std::sync::atomic::AtomicBool>,
}

impl FolderWatch {
    /// Call each frame while the Media tab shows `root`. Returns true when the folder settled on
    /// a new state since the last time: refresh the list then (`MediaPoolCache::refresh`).
    pub fn poll(&mut self, root: &Path, now: Instant) -> bool {
        use std::sync::atomic::Ordering;
        if self.root.as_deref() != Some(root) {
            *self = Self { root: Some(root.to_path_buf()), ..Self::default() };
        }
        let reading = self.reading.lock().unwrap_or_else(|e| e.into_inner()).take();
        let mut changed = false;
        if let Some(reading) = reading {
            match self.settled {
                None => self.settled = Some(reading),
                Some(settled) if settled == reading => self.candidate = None,
                Some(_) if self.candidate == Some(reading) => {
                    self.settled = Some(reading);
                    self.candidate = None;
                    changed = true;
                }
                Some(_) => self.candidate = Some(reading),
            }
        }
        let due = self.last_check.is_none_or(|t| now.duration_since(t) >= CHECK_EVERY);
        if due && !self.in_flight.swap(true, Ordering::AcqRel) {
            self.last_check = Some(now);
            let (root, slot) = (root.to_path_buf(), Arc::clone(&self.reading));
            // Clears `in_flight` on every exit (done, panic, or a thread that never spawned), so
            // the watch cannot wedge (AGENTS.md: drop guards on in-flight flags).
            let done = InFlight(Arc::clone(&self.in_flight));
            let _ = std::thread::Builder::new().name("dawsu-media-watch".into()).spawn(move || {
                let _done = done;
                let fingerprint = folder_fingerprint(&root, MAX_WATCHED_FOLDERS);
                *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(fingerprint);
            });
        }
        changed
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-media-pool/unit/watch.rs"]
mod tests;

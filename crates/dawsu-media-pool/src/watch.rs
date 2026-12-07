//! Live folder watching for the Media tab (P2-04 S6): a cheap fingerprint of a library's folders
//! (directory paths and their live modified times, never file contents), taken on a worker
//! thread at most once a second while the tab is shown. A new folder state counts only once two
//! readings in a row agree, so a long copy does not restart the rescan again and again.

use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Folders looked at per fingerprint; a bigger library still works, its deepest folders are
/// simply not watched. shortcut: no notify crate (owner decision); upgrade to OS events if asked.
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
mod tests {
    use super::{FolderWatch, folder_fingerprint};
    use dawsu_test_support::Scratch;
    use std::time::{Duration, Instant};

    fn settle_ms() {
        // NTFS keeps directory modified times at coarse steps; leave room between changes.
        std::thread::sleep(Duration::from_millis(40));
    }

    #[test]
    fn a_new_file_in_a_subfolder_changes_the_fingerprint() {
        let scratch = Scratch::new("media-watch-fp");
        let root = scratch.path("lib");
        std::fs::create_dir_all(root.join("kicks/deep")).unwrap();
        let before = folder_fingerprint(&root, 100);
        settle_ms();
        std::fs::write(root.join("kicks/deep/new.wav"), b"x").unwrap();
        assert_ne!(folder_fingerprint(&root, 100), before);
        assert_eq!(folder_fingerprint(&root, 100), folder_fingerprint(&root, 100), "stable while nothing changes");
    }

    /// Takes exactly one reading: one due poll starts the worker, then polls at the same instant
    /// (not due again) until its result is consumed. Returns what the consuming poll reported.
    fn poll_until_read(watch: &mut FolderWatch, root: &std::path::Path, now: &mut Instant) -> bool {
        *now += Duration::from_millis(1_100);
        let mut changed = watch.poll(root, *now);
        for _ in 0..400 {
            std::thread::sleep(Duration::from_millis(5));
            if !watch.in_flight.load(std::sync::atomic::Ordering::Acquire) {
                break;
            }
        }
        changed |= watch.poll(root, *now);
        changed
    }

    #[test]
    fn a_panicking_reading_never_wedges_the_watch() {
        use std::sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        };
        let flag = Arc::new(AtomicBool::new(true));
        let guard = super::InFlight(Arc::clone(&flag));
        let _ = std::panic::catch_unwind(move || {
            let _guard = guard;
            panic!("reading failed");
        });
        assert!(!flag.load(Ordering::Acquire), "in_flight must clear so the next poll reads again");
    }

    #[test]
    fn a_change_counts_once_two_readings_agree() {
        let scratch = Scratch::new("media-watch-poll");
        let root = scratch.path("lib");
        std::fs::create_dir_all(root.join("snares")).unwrap();
        let mut watch = FolderWatch::default();
        let mut now = Instant::now();
        assert!(!poll_until_read(&mut watch, &root, &mut now), "the first reading is the baseline");
        assert!(!poll_until_read(&mut watch, &root, &mut now), "nothing changed");
        settle_ms();
        std::fs::write(root.join("snares/new.wav"), b"x").unwrap();
        assert!(!poll_until_read(&mut watch, &root, &mut now), "one reading of a new state is not enough");
        assert!(poll_until_read(&mut watch, &root, &mut now), "the second agreeing reading reports it");
        assert!(!poll_until_read(&mut watch, &root, &mut now), "and only once");
    }
}

use crate::sample_watch::file_stamp;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

const DEFAULT_CHECK_INTERVAL: Duration = Duration::from_millis(250);
const DEFAULT_DEBOUNCE: Duration = Duration::from_millis(300);

/// Lightweight, cross-platform debounced watcher for the currently open `.osu` file and its
/// sibling `.osu` difficulties inside the same mapset folder.
///
/// Uses metadata `(size, mtime)` polling on `Application::poll()` so it adds zero OS
/// handle overhead or extra crates, waits for the file stamp to stay stable across the
/// debounce window (so osu!'s write/rename finishes cleanly), and compares bytes against
/// the last bytes `dawsu!` loaded or saved so our own saves never false-trigger.
pub(crate) struct OsuWatch {
    check_interval: Duration,
    debounce: Duration,
    next_check: Instant,
    last_stamp: Option<(u64, SystemTime)>,
    pending_since: Option<(Instant, (u64, SystemTime))>,
    dismissed_bytes: Option<Vec<u8>>,
    sibling_stamps: BTreeMap<PathBuf, (u64, SystemTime)>,
    /// `sibling_stamps` holds a real snapshot (it may be empty for a one-difficulty set).
    siblings_initialised: bool,
    siblings_dirty: bool,
}

impl Default for OsuWatch {
    fn default() -> Self {
        Self {
            check_interval: DEFAULT_CHECK_INTERVAL,
            debounce: DEFAULT_DEBOUNCE,
            next_check: Instant::now() + DEFAULT_CHECK_INTERVAL,
            last_stamp: None,
            pending_since: None,
            dismissed_bytes: None,
            sibling_stamps: BTreeMap::new(),
            siblings_initialised: false,
            siblings_dirty: false,
        }
    }
}

impl OsuWatch {
    #[cfg(test)]
    pub(crate) fn set_timings(&mut self, check_interval: Duration, debounce: Duration) {
        self.check_interval = check_interval;
        self.debounce = debounce;
        self.next_check = Instant::now();
    }

    pub(crate) fn clear(&mut self) {
        self.last_stamp = None;
        self.pending_since = None;
        self.dismissed_bytes = None;
        self.sibling_stamps.clear();
        self.siblings_initialised = false;
        self.siblings_dirty = false;
        self.next_check = Instant::now() + self.check_interval;
    }

    pub(crate) fn reset_for(&mut self, path: &Path) {
        self.last_stamp = file_stamp(path);
        self.pending_since = None;
        self.dismissed_bytes = None;
        self.sibling_stamps = snapshot_sibling_stamps(path);
        self.siblings_initialised = true;
        self.siblings_dirty = false;
        self.next_check = Instant::now() + self.check_interval;
    }

    /// Returns `true` once if any sibling `.osu` file in the mapset folder changed since the
    /// last reset or check, clearing the flag so live difficulty tabs can re-project cleanly.
    pub(crate) fn take_siblings_changed(&mut self) -> bool {
        std::mem::take(&mut self.siblings_dirty)
    }

    /// Remember the on-disk bytes the mapper chose to ignore ("Keep my edits") so we don't
    /// keep alerting for the same write, while still alerting if osu! writes a newer change.
    pub(crate) fn dismiss(&mut self, path: &Path) {
        self.last_stamp = file_stamp(path);
        self.pending_since = None;
        self.dismissed_bytes = std::fs::read(path).ok();
        self.next_check = Instant::now() + self.check_interval;
    }

    /// Returns `true` once a settled external change is detected whose bytes differ from
    /// `expected_bytes` (the bytes `dawsu!` last loaded or saved) and from any dismissed write.
    pub(crate) fn poll(&mut self, path: &Path, expected_bytes: &[u8]) -> bool {
        let now = Instant::now();
        if now < self.next_check {
            return false;
        }
        self.next_check = now + self.check_interval;

        // Also watch sibling `.osu` difficulties in the same mapset folder so live difficulty tabs
        // re-project automatically when the mapper edits another difficulty in osu!.
        let current_siblings = snapshot_sibling_stamps(path);
        if !self.siblings_initialised {
            self.sibling_stamps = current_siblings;
            self.siblings_initialised = true;
        } else if current_siblings != self.sibling_stamps {
            self.sibling_stamps = current_siblings;
            self.siblings_dirty = true;
        }

        let Some(current_stamp) = file_stamp(path) else {
            // File may be mid-rename (e.g. osu! temp-file swap); wait for next tick.
            return false;
        };

        if let Some((since, pending_stamp)) = self.pending_since {
            if current_stamp != pending_stamp {
                // Still changing on disk — restart the debounce timer.
                self.pending_since = Some((now, current_stamp));
                return false;
            }
            if now.duration_since(since) < self.debounce {
                return false;
            }
            self.pending_since = None;
            self.last_stamp = Some(current_stamp);
            return self.bytes_changed(path, expected_bytes);
        }

        if self.last_stamp.is_none() {
            self.last_stamp = Some(current_stamp);
            return false;
        }

        if Some(current_stamp) != self.last_stamp {
            if self.debounce.is_zero() {
                self.last_stamp = Some(current_stamp);
                return self.bytes_changed(path, expected_bytes);
            }
            self.pending_since = Some((now, current_stamp));
        }
        false
    }

    fn bytes_changed(&self, path: &Path, expected_bytes: &[u8]) -> bool {
        let Ok(disk_bytes) = std::fs::read(path) else {
            return false;
        };
        if disk_bytes == expected_bytes {
            return false;
        }
        if self.dismissed_bytes.as_deref() == Some(disk_bytes.as_slice()) {
            return false;
        }
        true
    }
}

fn snapshot_sibling_stamps(active_path: &Path) -> BTreeMap<PathBuf, (u64, SystemTime)> {
    let mut out = BTreeMap::new();
    let Some(dir) = active_path.parent() else {
        return out;
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p == active_path {
            continue;
        }
        if p.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("osu"))
            && let Some(stamp) = file_stamp(&p)
        {
            out.insert(p, stamp);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_test_support::Scratch;

    #[test]
    fn osu_watch_flags_first_sibling_added_to_single_diff_set() {
        let scratch = Scratch::new("osu-watch-first-sibling");
        let open = scratch.path("Open.osu");
        std::fs::write(&open, b"osu file format v14\n").unwrap();
        let mut watch = OsuWatch::default();
        watch.reset_for(&open);
        watch.set_timings(Duration::ZERO, Duration::ZERO);
        assert!(!watch.poll(&open, b"osu file format v14\n"));
        assert!(!watch.take_siblings_changed());

        std::fs::write(scratch.path("Hitsounds.osu"), b"osu file format v14\n").unwrap();
        watch.set_timings(Duration::ZERO, Duration::ZERO);
        assert!(!watch.poll(&open, b"osu file format v14\n"));
        assert!(watch.take_siblings_changed(), "the first sibling of a one-difficulty set is a change");
    }
}

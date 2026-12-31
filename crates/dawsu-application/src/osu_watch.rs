use crate::sample_watch::file_stamp;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

const DEFAULT_CHECK_INTERVAL: Duration = Duration::from_millis(250);
const DEFAULT_DEBOUNCE: Duration = Duration::from_millis(300);
/// The open file counts as gone after this long.
const MISSING: Duration = Duration::from_secs(2);
const LIVE_SYNC_CHECK_INTERVAL: Duration = Duration::from_millis(100);
const LIVE_SYNC_DEBOUNCE: Duration = Duration::from_millis(100);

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
    retry_at: Option<Instant>,
    retry_delay: Duration,
    sibling_stamps: BTreeMap<PathBuf, (u64, SystemTime)>,
    /// `sibling_stamps` holds a real snapshot (it may be empty for a one-difficulty set).
    siblings_initialised: bool,
    siblings_revision: u64,
    app_consumed_siblings_rev: u64,
    /// Since when the open file is gone.
    missing_since: Option<Instant>,
    /// That it is gone was told.
    told_missing: bool,
}

impl Default for OsuWatch {
    fn default() -> Self {
        Self {
            check_interval: DEFAULT_CHECK_INTERVAL,
            debounce: DEFAULT_DEBOUNCE,
            next_check: Instant::now() + DEFAULT_CHECK_INTERVAL,
            last_stamp: None,
            pending_since: None,
            retry_at: None,
            retry_delay: Duration::ZERO,
            sibling_stamps: BTreeMap::new(),
            siblings_initialised: false,
            siblings_revision: 0,
            app_consumed_siblings_rev: 0,
            missing_since: None,
            told_missing: false,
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

    /// Tightens disk polling & debounce while Live Sync is enabled (`100 ms / 100 ms`) so
    /// `Ctrl+S` in `osu!stable` merges quickly, reverting to `250 ms / 300 ms` when off.
    pub(crate) fn set_live_sync_fast(&mut self, fast: bool) {
        let (check, debounce) = if fast { (LIVE_SYNC_CHECK_INTERVAL, LIVE_SYNC_DEBOUNCE) } else { (DEFAULT_CHECK_INTERVAL, DEFAULT_DEBOUNCE) };
        if self.check_interval != check || self.debounce != debounce {
            self.check_interval = check;
            self.debounce = debounce;
            let cap = Instant::now() + check;
            if self.next_check > cap {
                self.next_check = cap;
            }
        }
    }

    pub(crate) fn clear(&mut self) {
        self.is_there();
        self.last_stamp = None;
        self.pending_since = None;
        self.clear_retry();
        self.sibling_stamps.clear();
        self.siblings_initialised = false;
        self.siblings_revision = self.siblings_revision.wrapping_add(1);
        self.app_consumed_siblings_rev = self.siblings_revision;
        self.next_check = Instant::now() + self.check_interval;
    }

    pub(crate) fn reset_for(&mut self, path: &Path) {
        self.is_there();
        self.last_stamp = file_stamp(path);
        self.pending_since = None;
        self.clear_retry();
        self.sibling_stamps = snapshot_sibling_stamps(path);
        self.siblings_initialised = true;
        self.siblings_revision = self.siblings_revision.wrapping_add(1);
        self.app_consumed_siblings_rev = self.siblings_revision;
        self.next_check = Instant::now() + self.check_interval;
    }

    /// As if the open file, which the last poll found gone, had been gone for five seconds.
    #[cfg(test)]
    pub(crate) fn was_gone_for_long(&mut self) {
        let since = self.missing_since.as_mut().expect("the open file is there");
        *since = Instant::now().checked_sub(Duration::from_secs(5)).unwrap();
    }

    fn is_there(&mut self) {
        self.missing_since = None;
        self.told_missing = false;
    }

    /// Returns `true` once when the open file has been gone for longer than any program takes to
    /// replace it.
    pub(crate) fn take_missing(&mut self) -> bool {
        let gone = !self.told_missing && self.missing_since.is_some_and(|since| since.elapsed() >= MISSING);
        self.told_missing |= gone;
        gone
    }

    pub(crate) fn siblings_revision(&self) -> u64 {
        self.siblings_revision
    }

    /// Returns `true` once if any sibling `.osu` file in the mapset folder changed since the
    /// last reset or check, updating the app-level cursor without starving other observers.
    pub(crate) fn take_siblings_changed(&mut self) -> bool {
        let changed = self.app_consumed_siblings_rev != self.siblings_revision;
        self.app_consumed_siblings_rev = self.siblings_revision;
        changed
    }

    /// Retry a lock or partial save once at normal speed. If the same file stays broken,
    /// space out parser jobs while continuing to notice fresh writes and sibling changes.
    pub(crate) fn invalidate_stamp(&mut self) {
        self.pending_since = None;
        self.retry_at = Some(Instant::now() + self.retry_delay);
        self.retry_delay = (self.retry_delay * 2).clamp(Duration::from_millis(500), Duration::from_secs(2));
    }

    fn clear_retry(&mut self) {
        self.retry_at = None;
        self.retry_delay = Duration::ZERO;
    }

    /// Returns `true` once a settled external change is detected whose bytes differ from
    /// `expected_bytes` (the bytes `dawsu!` last loaded or saved).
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
            self.siblings_revision = self.siblings_revision.wrapping_add(1);
        }

        let Some(current_stamp) = file_stamp(path) else {
            // File may be mid-rename (e.g. osu! temp-file swap); wait for next tick.
            self.missing_since.get_or_insert(now);
            return false;
        };
        self.is_there();

        if self.last_stamp != Some(current_stamp) {
            self.clear_retry();
        } else if let Some(due) = self.retry_at {
            if now < due {
                return false;
            }
            self.retry_at = None;
            return self.bytes_changed(path, expected_bytes);
        }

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

    fn bytes_changed(&mut self, path: &Path, expected_bytes: &[u8]) -> bool {
        let Ok(disk_bytes) = std::fs::read(path) else {
            self.invalidate_stamp();
            return false;
        };
        disk_bytes != expected_bytes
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
        if !entry.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        let p = entry.path();
        if p == active_path {
            continue;
        }
        if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("osu"))
            && let Some(stamp) = file_stamp(&p)
        {
            out.insert(p, stamp);
        }
    }
    out
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/osu_watch.rs"]
mod tests;

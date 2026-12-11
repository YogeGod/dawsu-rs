//! The listener heartbeat: shows the app whether a Claude Code session reads its messages.
//!
//! While `dawsu-helper wait` runs it writes `listener.json` (`{v, pid, last_seen_ms}`) at start
//! and every [`BEAT_EVERY`]; `read`, `reply`, `highlight`, `mockup-ready` and `queued` write it
//! too. `checklist build` does not: the test build script runs it with no Claude session. The app
//! reads the file on its worker thread and calls the session connected while [`connected`] holds.

use dawsu_foundation::safe_write;
use serde::{Deserialize, Serialize};
use std::io::ErrorKind;
use std::path::Path;
use std::time::Duration;

/// The `v` of `listener.json`.
pub const LISTENER_VERSION: u32 = 1;
/// A listener seen at most this long ago counts as connected.
pub const CONNECTED_WITHIN_MS: u64 = 15_000;
/// How often a running `wait` writes `listener.json`.
pub const BEAT_EVERY: Duration = Duration::from_secs(2);

/// The contents of `listener.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listener {
    pub v: u32,
    pub pid: u32,
    pub last_seen_ms: u64,
}

/// Writes `listener.json` at `path` with `last_seen_ms = now_ms` (temporary file, then rename).
pub fn beat(path: &Path, now_ms: u64) -> Result<(), dawsu_foundation::Error> {
    let json = format!(r#"{{"v":{LISTENER_VERSION},"pid":{},"last_seen_ms":{now_ms}}}"#, std::process::id());
    safe_write::write_new(path, json.as_bytes())
}

/// Reads `listener.json`. `Ok(None)`: no file (no session was ever seen). `Err`: the file could
/// not be read or parsed now (a write may be in progress); keep the last good value.
pub fn read(path: &Path) -> std::io::Result<Option<Listener>> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    serde_json::from_slice(&bytes).map(Some).map_err(std::io::Error::other)
}

/// True when a listener seen at `last_seen_ms` counts as connected at `now_ms`: at most
/// [`CONNECTED_WITHIN_MS`] ago (a time that far in the future is a broken file, not a session).
pub fn connected(last_seen_ms: u64, now_ms: u64) -> bool {
    last_seen_ms <= now_ms.saturating_add(CONNECTED_WITHIN_MS) && now_ms.saturating_sub(last_seen_ms) <= CONNECTED_WITHIN_MS
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_test_support::Scratch;

    #[test]
    fn connected_holds_up_to_15_seconds_after_the_last_beat() {
        let now = 1_765_400_000_000;
        assert!(connected(now, now));
        assert!(connected(now - CONNECTED_WITHIN_MS, now), "15 000 ms ago is still connected");
        assert!(!connected(now - CONNECTED_WITHIN_MS - 1, now), "15 001 ms ago is not");
        assert!(connected(now + 1_000, now), "a clock a second ahead is still connected");
        assert!(!connected(now + CONNECTED_WITHIN_MS + 1, now), "far in the future is a broken file");
        assert!(!connected(0, now));
    }

    #[test]
    fn beat_writes_a_readable_file_and_a_later_beat_replaces_it() {
        let scratch = Scratch::new("helper-listener-beat");
        let path = scratch.path("listener.json");
        assert_eq!(read(&path).unwrap(), None, "no file: never seen");
        beat(&path, 1_000).unwrap();
        assert_eq!(read(&path).unwrap(), Some(Listener { v: LISTENER_VERSION, pid: std::process::id(), last_seen_ms: 1_000 }));
        beat(&path, 2_500).unwrap();
        assert_eq!(read(&path).unwrap().map(|l| l.last_seen_ms), Some(2_500));
        std::fs::write(&path, b"{\"v\":1,").unwrap();
        assert!(read(&path).is_err(), "a half-written file is an error, not 'never seen'");
    }
}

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

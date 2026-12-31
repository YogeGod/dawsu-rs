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

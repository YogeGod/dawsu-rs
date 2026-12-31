use super::*;
use std::time::Duration;

#[test]
fn fingerprint_scan_guard_clears_in_flight_flag_after_panic_and_allows_retry() {
    let scratch = dawsu_test_support::Scratch::new("fp-panic-recover");
    let root = scratch.dir();
    let cache = SampleFingerprintCache::new(root.join("cache"));
    let lib = root.join("lib");
    std::fs::create_dir_all(&lib).unwrap();

    assert!(cache.ensure_scan_with(lib.clone(), |_, _| panic!("simulated fp scan panic")));
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    while cache.snapshot(&lib).1 {
        assert!(std::time::Instant::now() < deadline, "scanning flag stayed wedged after panic");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(cache.snapshot(&lib).0.is_none());

    assert!(cache.ensure_scan_with(lib.clone(), |_, _| SampleFingerprintIndex::default()));
    while cache.snapshot(&lib).1 || cache.snapshot(&lib).0.is_none() {
        assert!(std::time::Instant::now() < deadline, "retry scan did not complete");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_sample_added_to_an_analysed_folder_gets_analysed_too() {
    let scratch = dawsu_test_support::Scratch::new("fp-refresh");
    let lib = scratch.path("library");
    std::fs::create_dir_all(&lib).unwrap();
    let add = |name: &str| std::fs::write(lib.join(name), dawsu_test_support::wav16(48_000, 1, &[0x4000; 480])).unwrap();
    let cache = SampleFingerprintCache::new(scratch.path("cache"));
    let analysed = |name: &str| {
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while cache.snapshot(&lib).0.is_none_or(|index| index.entry(name).is_none()) {
            if std::time::Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        true
    };
    add("old.wav");
    let (read, wait_read) = std::sync::mpsc::channel();
    let (let_go, held) = std::sync::mpsc::channel::<()>();
    assert!(cache.ensure_scan_with(lib.clone(), move |root, cache_dir| {
        let index = update_analysis(root, cache_dir);
        read.send(()).unwrap();
        held.recv().unwrap();
        index
    }));
    wait_read.recv().unwrap();
    add("during.wav");
    cache.refresh(&lib);
    let_go.send(()).unwrap();
    assert!(analysed("during.wav"), "a change during an analysis leads to one more");

    add("new.wav");
    cache.refresh(&lib);
    assert!(cache.snapshot(&lib).0.is_some(), "the analysis stays until the new one is ready");
    assert!(analysed("new.wav"), "Similar must find the new sample");
}

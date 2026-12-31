use super::*;
use std::sync::Barrier;
use std::time::Duration;

fn write_wav(path: &Path, rate: u32, channels: u16, frames: usize) {
    let silence = vec![0; frames * usize::from(channels)];
    std::fs::write(path, dawsu_test_support::wav16(rate, channels, &silence)).unwrap();
}

#[test]
fn large_pack_cannot_hide_other_packs_at_the_limit() {
    let scratch = dawsu_test_support::Scratch::new("media-pack-share");
    let lib = scratch.path("library");
    for name in ["A/deep/a.wav", "A/deep/b.wav", "A/deep/c.wav", "B/b.wav", "C/kits/c.wav"] {
        std::fs::create_dir_all(lib.join(name).parent().unwrap()).unwrap();
        write_wav(&lib.join(name), 44_100, 1, 100);
    }
    let index = MediaPoolIndex::scan_with_cache(&lib, &scratch.path("cache"), 4, None).unwrap();
    assert_eq!(index.len(), 4);
    assert!(index.truncated());
    for path in ["A/deep/a.wav", "A/deep/b.wav", "B/b.wav", "C/kits/c.wav"] {
        assert!(index.entry(path).is_some(), "missing {path}");
    }
}

#[test]
fn folders_without_samples_are_listed_and_need_no_cache_file() {
    let scratch = dawsu_test_support::Scratch::new("media-pool-folders");
    let (lib, cache) = (scratch.path("library"), scratch.path("cache"));
    std::fs::create_dir_all(&lib).unwrap();
    assert!(MediaPoolIndex::scan_with_cache(&lib, &cache, 100, None).unwrap().folders().is_empty());
    for dir in ["Empty/Deep", "Kicks", ".hidden"] {
        std::fs::create_dir_all(lib.join(dir)).unwrap();
    }
    write_wav(&lib.join("Kicks/a.wav"), 44_100, 1, 100);
    let index = MediaPoolIndex::scan_with_cache(&lib, &cache, 100, None).unwrap();
    assert_eq!(index.folders(), ["Empty", "Empty/Deep", "Kicks"]);
    assert_eq!(index.len(), 1, "a folder is no sample");
    // Written and read again, as after a restart.
    index.save_to_cache(&cache).unwrap();
    assert_eq!(MediaPoolIndex::scan_with_cache(&lib, &cache, 100, None).unwrap().folders(), index.folders());
}

#[test]
fn truncated_says_when_the_cap_left_audio_out() {
    let scratch = dawsu_test_support::Scratch::new("media-pool-cap");
    let lib = scratch.path("library");
    std::fs::create_dir_all(lib.join("sub")).unwrap();
    for name in ["a.wav", "b.wav", "sub/c.wav"] {
        write_wav(&lib.join(name), 44_100, 1, 100);
    }
    let cache = scratch.path("cache");
    assert!(!MediaPoolIndex::scan_with_cache(&lib, &cache, 3, None).unwrap().truncated(), "exactly the cap: nothing left out");
    let cut = MediaPoolIndex::scan_with_cache(&lib, &cache, 2, None).unwrap();
    assert_eq!(cut.len(), 2);
    assert!(cut.truncated());
    assert!(!MediaPoolIndex::from_entries(lib, Vec::new()).truncated());
}

#[test]
fn ntfs_mtime_invalidation_reprobes_modified_sample_and_reuses_unchanged() {
    let scratch = dawsu_test_support::Scratch::new("media-pool-mtime");
    let lib = scratch.path("library");
    let cache_dir = scratch.path("cache");
    std::fs::create_dir_all(lib.join("drums")).unwrap();
    let snare = lib.join("drums/snare.wav");
    write_wav(&snare, 44_100, 1, 4_410);

    let idx1 = MediaPoolIndex::scan_with_cache(&lib, &cache_dir, 100, None).unwrap();
    idx1.save_to_cache(&cache_dir).unwrap();
    let e1 = idx1.entry("drums/snare.wav").unwrap().clone();
    assert_eq!(e1.sample_rate, 44_100);
    assert_eq!(e1.channels, 1);
    assert_eq!(e1.bit_depth, Some(16));
    assert!((e1.duration_ms - 100.0).abs() < 1.0);

    // Warm scan reuses identical entry.
    let idx2 = MediaPoolIndex::scan_with_cache(&lib, &cache_dir, 100, None).unwrap();
    assert_eq!(idx2.entry("drums/snare.wav").unwrap(), &e1);

    // Sleep >= 40 ms for Windows NTFS timestamp granularity before rewriting with 48 kHz stereo.
    std::thread::sleep(Duration::from_millis(45));
    write_wav(&snare, 48_000, 2, 12_000);
    let idx3 = MediaPoolIndex::scan_with_cache(&lib, &cache_dir, 100, None).unwrap();
    let e3 = idx3.entry("drums/snare.wav").unwrap();
    assert_ne!(e3.mtime_ms, e1.mtime_ms);
    assert_eq!(e3.sample_rate, 48_000);
    assert_eq!(e3.channels, 2);
    assert!((e3.duration_ms - 250.0).abs() < 1.0);
}

#[test]
fn scan_guard_recovers_after_panic_and_mid_scan_invalidate_discards_stale_commit() {
    let scratch = dawsu_test_support::Scratch::new("media-pool-concurrency");
    let lib = scratch.path("library");
    let cache_dir = scratch.path("cache");
    std::fs::create_dir_all(&lib).unwrap();
    write_wav(&lib.join("a.wav"), 48_000, 1, 4_800);

    let cache = MediaPoolCache::new(cache_dir.clone());
    assert!(cache.ensure_scan_with(lib.clone(), false, |_, _, _| panic!("boom")));
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    while cache.snapshot(&lib).scanning {
        assert!(std::time::Instant::now() < deadline, "wedged after panic");
        std::thread::sleep(Duration::from_millis(5));
    }

    // Mid-scan invalidate discards stale RAM and disk commit.
    let entered = Arc::new(Barrier::new(2));
    let release = Arc::new(Barrier::new(2));
    let e1 = Arc::clone(&entered);
    let r1 = Arc::clone(&release);
    assert!(cache.ensure_scan_with(lib.clone(), false, move |root, cdir, p| {
        let res = MediaPoolIndex::scan_with_cache(root, cdir, 100, Some(p));
        e1.wait();
        r1.wait();
        res
    }));
    entered.wait();
    cache.invalidate(&lib);
    release.wait();
    std::thread::sleep(Duration::from_millis(40));
    assert!(cache.snapshot(&lib).index.is_none());
    assert!(!MediaPoolIndex::cache_file_path(&lib, &cache_dir).exists(), "stale scan must not write cache JSON after invalidation");
}

#[test]
fn refresh_keeps_the_list_on_show_and_picks_up_a_new_subfolder_file() {
    let scratch = dawsu_test_support::Scratch::new("media-pool-refresh");
    let lib = scratch.path("library");
    std::fs::create_dir_all(lib.join("kicks/deep")).unwrap();
    write_wav(&lib.join("a.wav"), 48_000, 1, 4_800);
    let cache = MediaPoolCache::new(scratch.path("cache"));
    let wait = |cache: &MediaPoolCache| {
        let deadline = std::time::Instant::now() + Duration::from_secs(60);
        while cache.snapshot(&lib).scanning {
            assert!(std::time::Instant::now() < deadline, "scan wedged");
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    cache.ensure_scan(lib.clone());
    wait(&cache);
    assert_eq!(cache.snapshot(&lib).index.unwrap().len(), 1);

    std::thread::sleep(Duration::from_millis(45));
    write_wav(&lib.join("kicks/deep/b.wav"), 48_000, 1, 4_800);
    // Hold the refresh mid-scan: the old list must still be on show.
    let (entered, release) = (Arc::new(Barrier::new(2)), Arc::new(Barrier::new(2)));
    let (e1, r1) = (Arc::clone(&entered), Arc::clone(&release));
    assert!(cache.ensure_scan_with(lib.clone(), true, move |root, cdir, p| {
        e1.wait();
        r1.wait();
        MediaPoolIndex::scan_with_cache(root, cdir, 100, Some(p))
    }));
    entered.wait();
    assert_eq!(cache.snapshot(&lib).index.map(|i| i.len()), Some(1), "the list never blanks during a refresh");
    release.wait();
    wait(&cache);
    let index = cache.snapshot(&lib).index.unwrap();
    assert!(index.entry("kicks/deep/b.wav").is_some(), "the new subfolder file appears");
}

#[test]
fn root_key_cache_reuses_normalized_key_until_invalidated() {
    let scratch = dawsu_test_support::Scratch::new("media-pool-root-key-cache");
    let lib = scratch.path("library");
    std::fs::create_dir_all(&lib).unwrap();
    write_wav(&lib.join("a.wav"), 48_000, 1, 4_800);

    let cache = MediaPoolCache::new(scratch.path("cache"));
    cache.ensure_scan(lib.clone());
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    while cache.snapshot(&lib).scanning {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(cache.snapshot(&lib).index.unwrap().len(), 1);
    assert_eq!(cache.cached_root_key_count(), 1);

    cache.invalidate(&lib);
    assert_eq!(cache.cached_root_key_count(), 0);
}

#[test]
fn resolve_media_path_preserves_leading_spaces_in_folder_names() {
    let scratch = dawsu_test_support::Scratch::new("media-pool-leading-space");
    let root = scratch.path("library");
    let spaced = root.join(" Leading Pack");
    std::fs::create_dir_all(&spaced).unwrap();
    let wav = spaced.join("kick.wav");
    std::fs::write(&wav, b"RIFF0000WAVEfmt ").unwrap();

    let resolved = resolve_media_path(&root, " Leading Pack/kick.wav").expect("leading-space folder must resolve");
    assert_eq!(resolved, wav.canonicalize().unwrap());
    assert!(resolve_media_path(&root, "   ").is_err(), "whitespace-only path must still be rejected");
}

#[test]
fn a_sample_copied_in_during_a_scan_is_in_the_list_in_the_end() {
    let scratch = dawsu_test_support::Scratch::new("media-pool-refresh-during-scan");
    let lib = scratch.path("library");
    std::fs::create_dir_all(&lib).unwrap();
    write_wav(&lib.join("old.wav"), 48_000, 1, 480);
    let cache = MediaPoolCache::new(scratch.path("cache"));
    let (listed, wait_listed) = std::sync::mpsc::channel();
    let (let_go, held) = std::sync::mpsc::channel::<()>();
    assert!(cache.ensure_scan_with(lib.clone(), false, move |root, cdir, p| {
        let found = MediaPoolIndex::scan_with_cache(root, cdir, 100, Some(p));
        listed.send(()).unwrap();
        held.recv().unwrap();
        found
    }));
    wait_listed.recv().unwrap();
    write_wav(&lib.join("new.wav"), 48_000, 1, 480);
    cache.refresh(lib.clone());
    let_go.send(()).unwrap();

    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    while cache.snapshot(&lib).index.is_none_or(|index| index.entry("new.wav").is_none()) {
        assert!(std::time::Instant::now() < deadline, "the new sample never appears in the list");
        std::thread::sleep(Duration::from_millis(5));
    }
}

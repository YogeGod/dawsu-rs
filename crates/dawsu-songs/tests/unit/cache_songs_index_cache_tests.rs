use super::*;
use dawsu_test_support::Scratch;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Barrier, mpsc};
use std::time::Duration;

/// Finding 1: the "needs osu!.db" flag reaches the search result the Songs card reads.
#[test]
fn a_stars_filter_on_a_folder_scan_index_reports_needs_osu_db_in_the_search_result() {
    let scratch = Scratch::new("songs-cache-needs-osu-db");
    let songs = scratch.path("Songs");
    let map_dir = songs.join("1 Artist - Title");
    std::fs::create_dir_all(&map_dir).unwrap();
    std::fs::write(map_dir.join("Map.osu"), "[Metadata]\nArtist:Artist\nTitle:Title\nVersion:Hard\n").unwrap();
    let cache = SongsIndexCache::new(scratch.path("data"));
    let result = cache.list(&songs, "stars>5", false, &SongsFilterOptions::default());
    let plain = cache.list(&songs, "title", false, &SongsFilterOptions::default());
    assert!(result.is_empty() && result.needs_osu_db, "no osu!.db: stars are 0");
    assert!(!plain.needs_osu_db && plain.len() == 1);
}

#[test]
fn single_flight_coalesces_concurrent_cold_searches_to_one_build() {
    let scratch = Scratch::new("songs-cache-single-flight");
    let songs = scratch.path("Songs");
    let map_dir = songs.join("1 Artist - Title");
    std::fs::create_dir_all(&map_dir).unwrap();
    std::fs::write(map_dir.join("Map.osu"), "[Metadata]\nArtist:Artist\nTitle:Title\nVersion:Hard\n").unwrap();

    let cache = SongsIndexCache::new(scratch.path("data"));
    let builds = Arc::new(AtomicUsize::new(0));
    let entered = Arc::new(Barrier::new(2));
    let release = Arc::new(Barrier::new(2));

    let c1 = cache.clone();
    let s1 = songs.clone();
    let b1 = Arc::clone(&builds);
    let entered1 = Arc::clone(&entered);
    let release1 = Arc::clone(&release);
    let t1 = std::thread::spawn(move || {
        c1.get_or_build_with(&s1, false, |dir, data, force| {
            b1.fetch_add(1, Ordering::SeqCst);
            entered1.wait();
            release1.wait();
            build_songs_index_from_cache(dir, data, force)
        })
    });

    entered.wait();
    let c2 = cache.clone();
    let s2 = songs.clone();
    let b2 = Arc::clone(&builds);
    let t2 = std::thread::spawn(move || {
        c2.get_or_build_with(&s2, false, |dir, data, force| {
            b2.fetch_add(1, Ordering::SeqCst);
            build_songs_index_from_cache(dir, data, force)
        })
    });

    std::thread::sleep(Duration::from_millis(30));
    release.wait();

    let r1 = t1.join().unwrap();
    let r2 = t2.join().unwrap();
    assert_eq!(builds.load(Ordering::SeqCst), 1);
    assert_eq!(r1.mapsets.len(), 1);
    assert_eq!(r2.mapsets.len(), 1);
}

#[test]
fn panic_during_build_releases_waiters_and_allows_recovery() {
    let scratch = Scratch::new("songs-cache-panic-recover");
    let songs = scratch.path("Songs");
    let map_dir = songs.join("1 Artist - Title");
    std::fs::create_dir_all(&map_dir).unwrap();
    std::fs::write(map_dir.join("Map.osu"), "[Metadata]\nArtist:Artist\nTitle:Title\nVersion:Hard\n").unwrap();

    let cache = SongsIndexCache::new(scratch.path("data"));
    let entered = Arc::new(Barrier::new(2));
    let release_panic = Arc::new(Barrier::new(2));

    let c1 = cache.clone();
    let s1 = songs.clone();
    let e1 = Arc::clone(&entered);
    let r1 = Arc::clone(&release_panic);
    let t1 = std::thread::spawn(move || {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            c1.get_or_build_with(&s1, false, |_dir, _data, _force| -> (SongsIndex, bool) {
                e1.wait();
                r1.wait();
                panic!("simulated scan panic");
            })
        }));
    });

    entered.wait();
    let (done_tx, done_rx) = mpsc::channel();
    let c2 = cache.clone();
    let s2 = songs.clone();
    let t2 = std::thread::spawn(move || {
        let res = c2.list(&s2, "", false, &SongsFilterOptions::default());
        let _ = done_tx.send(res);
    });

    std::thread::sleep(Duration::from_millis(30));
    release_panic.wait();

    let recovered = done_rx.recv_timeout(Duration::from_secs(3)).expect("waiter must not deadlock after builder panic");
    assert_eq!(recovered.index().mapsets.len(), 1);
    t1.join().unwrap();
    t2.join().unwrap();
}

#[test]
fn invalidate_mid_build_discards_stale_ram_and_disk_commit() {
    let scratch = Scratch::new("songs-cache-invalidate-mid");
    let songs_a = scratch.path("SongsA");
    let songs_b = scratch.path("SongsB");
    let data = scratch.path("data");
    std::fs::create_dir_all(songs_a.join("1 A - Song")).unwrap();
    std::fs::write(songs_a.join("1 A - Song/a.osu"), "[Metadata]\nArtist:OldA\nTitle:SongA\nVersion:Normal\n").unwrap();
    std::fs::create_dir_all(songs_b.join("2 B - Song")).unwrap();
    std::fs::write(songs_b.join("2 B - Song/b.osu"), "[Metadata]\nArtist:NewB\nTitle:SongB\nVersion:Hard\n").unwrap();

    let cache = SongsIndexCache::new(data.clone());
    let entered = Arc::new(Barrier::new(2));
    let release = Arc::new(Barrier::new(2));

    let c1 = cache.clone();
    let sa = songs_a.clone();
    let e1 = Arc::clone(&entered);
    let r1 = Arc::clone(&release);
    let t1 = std::thread::spawn(move || {
        c1.get_or_build_with(&sa, false, |dir, d, force| {
            e1.wait();
            r1.wait();
            build_songs_index_from_cache(dir, d, force)
        })
    });

    entered.wait();
    cache.invalidate();
    release.wait();
    let _ = t1.join().unwrap();

    {
        let guard = cache.inner.0.lock().unwrap();
        assert!(guard.ready.is_none());
    }
    let entries_in_cache_dir = std::fs::read_dir(data.join("songs-index")).map(|rd| rd.count()).unwrap_or(0);
    assert_eq!(entries_in_cache_dir, 0);

    let b_res = cache.list(&songs_b, "", false, &SongsFilterOptions::default());
    assert_eq!(b_res.index().mapsets.len(), 1);
    assert_eq!(b_res.row(0).unwrap().entry().artist, "NewB");
}

#[test]
fn a_new_mapset_folder_is_found_without_refresh() {
    let scratch = Scratch::new("songs-cache-reload");
    let songs = scratch.path("Songs");
    let map_dir = songs.join("10 Artist - Track");
    std::fs::create_dir_all(&map_dir).unwrap();
    std::fs::write(map_dir.join("Track [Hard].osu"), "[Metadata]\nArtist:Artist\nTitle:Track\nVersion:Hard\n").unwrap();

    let cache = SongsIndexCache::new(scratch.path("data"));
    let initial = cache.list(&songs, "", false, &SongsFilterOptions::default());
    assert_eq!(initial.index().total_diffs, 1);

    std::thread::sleep(Duration::from_millis(30));
    let added = songs.join("20 Another - Song");
    std::fs::create_dir_all(&added).unwrap();
    std::fs::write(added.join("Another.osu"), "[Metadata]\nArtist:Another\nTitle:Song\nVersion:Normal\n").unwrap();
    let reloaded = cache.list(&songs, "", false, &SongsFilterOptions::default());
    assert_eq!(reloaded.index().mapsets.len(), 2);
}

#[test]
fn a_new_difficulty_is_found_after_expire() {
    let scratch = Scratch::new("songs-cache-expire");
    let songs = scratch.path("Songs");
    let map_dir = songs.join("10 Artist - Track");
    std::fs::create_dir_all(&map_dir).unwrap();
    std::fs::write(map_dir.join("Track [Hard].osu"), "[Metadata]\nArtist:Artist\nTitle:Track\nVersion:Hard\n").unwrap();
    let cache = SongsIndexCache::new(scratch.path("data"));
    assert_eq!(cache.list(&songs, "", false, &SongsFilterOptions::default()).index().total_diffs, 1);

    std::thread::sleep(Duration::from_millis(30));
    std::fs::write(map_dir.join("Track [Hitsounds].osu"), "[Metadata]\nArtist:Artist\nTitle:Track\nVersion:Hitsounds\n").unwrap();
    cache.expire();
    assert_eq!(cache.list(&songs, "", false, &SongsFilterOptions::default()).index().total_diffs, 2);
}

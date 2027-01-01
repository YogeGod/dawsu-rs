use super::*;
use std::collections::HashSet;
use std::time::Instant;

#[test]
fn fast_5000_mapset_in_memory_db_parse_sidx_and_search_under_one_second() {
    const MAPSETS: usize = 5_000;
    const DIFFS_PER_SET: usize = 5;

    let mut db = Vec::with_capacity(4 * 1024 * 1024);
    db_header(&mut db, 20250107, MAPSETS as i32, (MAPSETS * DIFFS_PER_SET) as i32, "BenchUser");

    let songs_dir = PathBuf::from("BenchSongs");
    let mut folders = HashMap::with_capacity(MAPSETS);
    for m in 0..MAPSETS {
        let folder = format!("{m} Artist{m} - SongTitle{m}");
        let artist = format!("Artist{m}");
        let title = format!("SongTitle{m}");
        let creator = format!("Mapper{}", m % 200);
        for d in 0..DIFFS_PER_SET {
            let diff = ["Easy", "Normal", "Hard", "Insane", "Expert"][d];
            let file = format!("Artist{m} - SongTitle{m} [{diff}].osu");
            push_synth(
                &mut db,
                20250107,
                &artist,
                "",
                &title,
                "",
                &creator,
                diff,
                &file,
                m as i32 + 1,
                0,
                "electronic rhythm benchmark",
                &folder,
                true,
                0,
                &Synth::default(),
            );
        }
        folders.insert(folder.to_lowercase(), SubfolderInfo { path: songs_dir.join(&folder), name: folder, mtime: (1_700_000_000, m as u32) });
    }

    let fp = SongsFingerprint { songs_dir: songs_dir.clone(), songs_dir_mtime: (1_700_000_000, 0), osu_db: None };
    let start_parse = Instant::now();
    let (player, records) = parse_osu_db_records(&db, &folders).unwrap();
    let idx = finalize_songs_index(&songs_dir, "osu!.db", SOURCE_OSU_DB, fp, None, records.into_values().collect(), player);
    let parse_ms = start_parse.elapsed();
    assert_eq!(idx.mapsets.len(), MAPSETS);

    let encoded = encode_cache_bytes(&idx);
    let start_decode = Instant::now();
    let decoded = decode_cache_bytes(&encoded, &songs_dir).unwrap();
    let decode_ms = start_decode.elapsed();
    assert_eq!(decoded.records.len(), MAPSETS);

    let start_search = Instant::now();
    let found = search(&idx, "Artist4321 Expert", false);
    let search_ms = start_search.elapsed();
    assert_eq!(found.len(), 1);

    assert!(parse_ms < Duration::from_millis(1_000), "5k parse took {parse_ms:?}");
    assert!(decode_ms < Duration::from_millis(500), "5k sidx decode took {decode_ms:?}");
    assert!(search_ms < Duration::from_millis(50), "5k search took {search_ms:?}");
}

#[test]
#[ignore]
fn songs_index_bench_5000() {
    const MAPSETS: usize = 5_000;
    const DIFFS_PER_SET: usize = 5;

    let scratch = Scratch::new("songs-bench-5000");
    let songs_dir = scratch.path("Songs");
    let cache_root = scratch.path("Cache");
    fs::create_dir_all(&songs_dir).unwrap();

    let mut db = Vec::with_capacity(4 * 1024 * 1024);
    db_header(&mut db, 20250107, MAPSETS as i32, (MAPSETS * DIFFS_PER_SET) as i32, "BenchUser");

    for m in 0..MAPSETS {
        let folder = format!("{m} Artist{m} - SongTitle{m}");
        fs::create_dir_all(songs_dir.join(&folder)).unwrap();
        for d in 0..DIFFS_PER_SET {
            let diff = ["Easy", "Normal", "Hard", "Insane", "Expert"][d];
            let file = format!("Artist{m} - SongTitle{m} [{diff}].osu");
            push_synth(
                &mut db,
                20250107,
                &format!("Artist{m}"),
                "",
                &format!("SongTitle{m}"),
                "",
                "Mapper",
                diff,
                &file,
                m as i32 + 1,
                0,
                "bench",
                &folder,
                true,
                0,
                &Synth::default(),
            );
        }
    }
    fs::write(scratch.path("osu!.db"), &db).unwrap();

    let t_cold_db = Instant::now();
    let cold_db = load_or_build_songs_index(&songs_dir, &cache_root, false);
    let cold_db_elapsed = t_cold_db.elapsed();
    assert_eq!(cold_db.source, "osu!.db");
    assert_eq!(cold_db.mapsets.len(), MAPSETS);

    // Warm load with `osu!.db` removed -> tests 5,000-folder `.sidx` + mtime reconciliation.
    fs::remove_file(scratch.path("osu!.db")).unwrap();
    let t_warm_cache = Instant::now();
    let warm_cache = load_or_build_songs_index(&songs_dir, &cache_root, false);
    let warm_cache_elapsed = t_warm_cache.elapsed();
    assert_eq!(warm_cache.source, "cache");
    assert_eq!(warm_cache.mapsets.len(), MAPSETS);

    println!("songs_index_bench_5000: cold_osu_db={cold_db_elapsed:?}, warm_sidx_no_db={warm_cache_elapsed:?}");
    assert!(cold_db_elapsed < Duration::from_millis(1_000), "cold osu!.db took {cold_db_elapsed:?}");
    assert!(warm_cache_elapsed < Duration::from_millis(1_000), "warm .sidx without osu!.db took {warm_cache_elapsed:?}");
}

#[test]
fn multi_word_search_matches_artist_title_mapper_diff_tags_and_set_id() {
    let rec = |set_id: i32, artist: &str, title: &str, creator: &str, tags: &str, diff: &str| FolderRecord {
        folder: format!("{set_id} {artist} - {title}"),
        set_id,
        artist: artist.into(),
        title: title.into(),
        creator: creator.into(),
        tags: tags.into(),
        diffs: vec![CachedDiff { version: diff.into(), filename: format!("{diff}.osu"), ..CachedDiff::default() }],
        ..FolderRecord::default()
    };
    let idx = finalize_songs_index(
        Path::new("Songs"),
        "osu!.db",
        SOURCE_OSU_DB,
        SongsFingerprint { songs_dir: PathBuf::from("Songs"), songs_dir_mtime: (0, 0), osu_db: None },
        None,
        vec![
            rec(123456, "Camellia", "Ghost", "Monstrata", "edm bass tech", "Expert"),
            rec(42000, "xi", "Freedom Dive", "Nakagawa-Kanon", "bms stream classic", "Four Dimensions"),
        ],
        String::new(),
    );

    assert_eq!(search(&idx, "", false).len(), 2);
    assert_eq!(search(&idx, "camellia expert", false).len(), 1);
    assert_eq!(search(&idx, "monstrata tech", false).len(), 1);
    assert_eq!(search(&idx, "xi kanon bms", false).len(), 1);
    assert_eq!(search(&idx, "camellia freedom", false).len(), 0);
    // A set ID still finds its set: osu! folder names start with it. A lone number also
    // matches the set ID exactly (lazer); with other words it is plain text.
    assert_eq!(search(&idx, "42000 dimensions", false).len(), 1);
    assert_eq!(search(&idx, "123456", false).len(), 1);
    assert_eq!(search(&idx, "2345", false).len(), 1, "partial ID matches through the folder name");
}

fn unix_ms_to_ticks(ms: i64) -> i64 {
    ms * 10_000 + DOTNET_UNIX_EPOCH_TICKS
}

fn rich_synth() -> Synth {
    Synth {
        stars: [5.29, 0.0, 0.0, 3.1],
        diff_values: [9.3, 4.0, 6.0, 8.5],
        total_ms: 180_000,
        // 0..60 s at 120 BPM, 60..180 s at 160 BPM.
        red_lines: vec![(500.0, 1_000.0), (375.0, 60_000.0)],
        md5: "0123456789abcdef0123456789abcdef".into(),
        beatmap_id: 77,
        grades: [4, 9, 9, 9],
        source: "Touhou".into(),
        last_played_ticks: Some(unix_ms_to_ticks(1_735_689_600_000)),
        last_modified_ticks: unix_ms_to_ticks(1_700_000_000_000),
    }
}

fn records_from(db: &[u8], folders: &[&str]) -> (String, HashMap<String, FolderRecord>) {
    let subfolders =
        folders.iter().map(|f| (f.to_lowercase(), SubfolderInfo { path: PathBuf::from("Songs").join(f), name: f.to_string(), mtime: (1, 0) })).collect();
    parse_osu_db_records(db, &subfolders).unwrap()
}

#[test]
fn osu_db_per_difficulty_stats_parse_for_f64_f32_and_byte_versions() {
    for (version, f32_stars) in [(20211103, false), (20250107, true), (20140608, false)] {
        let mut db = Vec::new();
        db_header(&mut db, version, 1, 1, "Yoge God");
        push_synth(&mut db, version, "A", "", "T", "", "M", "Hard", "Hard.osu", 9, 0, "", "9 A - T", f32_stars, 7, &rich_synth());
        let (player, recs) = records_from(&db, &["9 A - T"]);
        assert_eq!(player, "Yoge God");
        let rec = &recs["9 a - t"];
        assert_eq!(rec.source, "Touhou");
        let st = &rec.diffs[0].stats;
        assert_eq!(st.status, 4, "osu!stable 7 is lazer Loved");
        assert_eq!(st.md5, "0123456789abcdef0123456789abcdef");
        assert_eq!(st.beatmap_id, 77);
        assert_eq!(st.length_ms, 180_000.0);
        assert_eq!(st.bpm, 160.0);
        assert_eq!(st.grades, [4, 9, 9, 9]);
        assert_eq!(st.last_played_ms, Some(1_735_689_600_000));
        assert_eq!(st.added_ms, 1_700_000_000_000);
        if version < 20140609 {
            // Byte AR/CS/HP/OD and no star dictionaries before 2014-06-09.
            assert_eq!([st.ar, st.cs, st.hp, st.od], [9.0, 4.0, 6.0, 8.0]);
            assert_eq!(st.stars, [0.0; 4]);
        } else {
            assert_eq!([st.ar, st.cs, st.hp, st.od], [9.3, 4.0, 6.0, 8.5]);
            // The nomod entry, and an f32 5.29 reads back as 5.29, not 5.2899999.
            assert_eq!(st.stars, [5.29, 0.0, 0.0, 3.1], "version {version}");
        }
    }

    // The BPM that lasts longest counts, as in osu!lazer.
    // No red line: lazer's default beat length, 60 BPM.
    assert_eq!(most_common_bpm(&[], 0.0), 60.0);
    assert_eq!(most_common_bpm(&[(500.0, 300.0)], 90_000.0), 120.0);
    // The first line counts from 0, so 0..30 s at 120 BPM beats 30..50 s at 150 BPM.
    assert_eq!(most_common_bpm(&[(500.0, 10_000.0), (400.0, 30_000.0)], 50_000.0), 120.0);
    // A line after the last object adds nothing.
    assert_eq!(most_common_bpm(&[(500.0, 0.0), (250.0, 99_000.0)], 60_000.0), 120.0);
    // A tie keeps the first beat length.
    assert_eq!(most_common_bpm(&[(500.0, 0.0), (400.0, 10_000.0)], 20_000.0), 120.0);
}

#[test]
fn sidx_v3_round_trip_keeps_stats_on_the_right_diff_after_the_version_sort() {
    let stats = |stars: f64| DiffStats { stars: [stars, 0.0, 0.0, 0.0], md5: format!("{stars}"), ..DiffStats::default() };
    let rec = FolderRecord {
        folder: "1 A - T".into(),
        from_osu_db: true,
        ranked: true,
        set_id: 1,
        artist: "A".into(),
        title: "T".into(),
        artist_unicode: "えー".into(),
        title_unicode: "てぃー".into(),
        source: "S".into(),
        // Stored Zeta first; the index sorts Alpha first.
        diffs: vec![
            CachedDiff { version: "Zeta".into(), filename: "a.osu".into(), mode: 0, stats: stats(6.5) },
            CachedDiff { version: "Alpha".into(), filename: "b.osu".into(), mode: 3, stats: stats(2.0) },
        ],
        ..FolderRecord::default()
    };
    let fp = SongsFingerprint { songs_dir: PathBuf::from("Songs"), songs_dir_mtime: (0, 0), osu_db: None };
    let idx = finalize_songs_index(Path::new("Songs"), "osu!.db", SOURCE_OSU_DB, fp.clone(), None, vec![rec], "Yoge".into());
    assert_eq!(idx.mapsets[0].entry.diffs[0].version, "Alpha");
    assert_eq!(idx.mapsets[0].diff_stats[0].stars[0], 2.0);
    let decoded = decode_cache_bytes(&encode_cache_bytes(&idx), Path::new("Songs")).unwrap();
    assert_eq!(decoded.player_name, "Yoge");
    let again = finalize_songs_index(Path::new("Songs"), "cache", SOURCE_OSU_DB, fp, None, decoded.records, decoded.player_name);
    let m = &again.mapsets[0];
    assert_eq!((m.artist_unicode.as_str(), m.title_unicode.as_str(), m.source.as_str()), ("えー", "てぃー", "S"));
    let by_version: Vec<(&str, f64, &str)> = m.entry.diffs.iter().zip(&m.diff_stats).map(|(d, s)| (d.version.as_str(), s.stars[0], s.md5.as_str())).collect();
    assert_eq!(by_version, [("Alpha", 2.0, "2"), ("Zeta", 6.5, "6.5")]);
    assert_eq!(m.diff_stats, idx.mapsets[0].diff_stats);
}

#[test]
fn a_cached_local_diff_stays_and_fresh_osu_db_stats_win() {
    let scratch = Scratch::new("songs-index-local-diff");
    let songs_dir = scratch.path("Songs");
    let folder = "1 A - T";
    let dir = songs_dir.join(folder);
    fs::create_dir_all(&dir).unwrap();
    for v in ["Hard", "Hitsounds"] {
        fs::write(dir.join(format!("{v}.osu")), format!("[Metadata]\nArtist:A\nArtistUnicode:かめりあ\nTitle:T\nVersion:{v}\n")).unwrap();
    }
    // Without an osu!.db, the folder scan puts both diffs in the cache.
    let cache_root = scratch.path("data");
    assert_eq!(load_or_build_songs_index(&songs_dir, &cache_root, false).source, "folder-scan");
    // osu!.db is written after the [Hitsounds] diff but never scanned it.
    let write_db = |stars: f64| {
        let mut db = Vec::new();
        db_header(&mut db, 20250107, 1, 1, "Yoge");
        let synth = Synth { stars: [stars, 0.0, 0.0, 0.0], ..rich_synth() };
        push_synth(&mut db, 20250107, "A", "", "T", "", "M", "Hard", "Hard.osu", 1, 0, "", folder, true, 4, &synth);
        fs::write(scratch.path("osu!.db"), &db).unwrap();
    };
    std::thread::sleep(Duration::from_millis(30));
    write_db(5.5);

    let stars_of = |idx: &SongsIndex| -> Vec<(String, f64)> {
        let m = &idx.mapsets[0];
        m.entry.diffs.iter().zip(&m.diff_stats).map(|(d, s)| (d.version.clone(), s.stars[0])).collect()
    };
    let idx = load_or_build_songs_index(&songs_dir, &cache_root, false);
    assert_eq!(idx.source, "osu!.db");
    assert_eq!(stars_of(&idx), [("Hard".to_string(), 5.5), ("Hitsounds".to_string(), 0.0)]);
    assert!(idx.mapsets[0].entry.ranked);
    // The cached record keeps the Unicode artist, which this osu!.db does not have.
    assert_eq!(search(&idx, "かめりあ", false).len(), 1);

    // osu!stable rewrites osu!.db with a new rating: the fresh stats win, the local diff stays.
    std::thread::sleep(Duration::from_millis(30));
    write_db(6.25);
    let idx = load_or_build_songs_index(&songs_dir, &cache_root, false);
    assert_eq!(stars_of(&idx), [("Hard".to_string(), 6.25), ("Hitsounds".to_string(), 0.0)]);

    // A rescan after another local diff keeps the stats osu!.db gave.
    std::thread::sleep(Duration::from_millis(30));
    fs::write(dir.join("Extra.osu"), "[Metadata]\nVersion:Extra\n").unwrap();
    let warm = load_or_build_songs_index(&songs_dir, &cache_root, false);
    assert!(stars_of(&warm).iter().any(|(version, _)| version == "Extra"), "the folder was scanned again");
    assert!(stars_of(&warm).contains(&("Hard".to_string(), 6.25)), "{:?}", stars_of(&warm));
    assert_eq!(warm.mapsets[0].diff_stats.iter().find(|s| s.stars[0] == 6.25).unwrap().last_played_ms, Some(1_735_689_600_000));
}

/// Read-only check against a real osu!stable install. Never writes the file.
/// Run: `DAWSU_OSU_DB="F:/osu!/osu!.db" cargo test -p dawsu-songs real_osu_db -- --ignored --nocapture`
#[test]
#[ignore]
fn real_osu_db_stats_look_sane() {
    let path = PathBuf::from(std::env::var_os("DAWSU_OSU_DB").expect("set DAWSU_OSU_DB"));
    let bytes = fs::read(&path).unwrap();
    let songs = path.with_file_name("Songs");
    let t = Instant::now();
    let (player, recs) = parse_osu_db_records(&bytes, &list_subfolders(&songs)).unwrap();
    println!("parse {:?}, player {player:?}, {} sets", t.elapsed(), recs.len());
    let diffs: Vec<&CachedDiff> = recs.values().flat_map(|r| r.diffs.iter()).collect();
    let own = |d: &CachedDiff| d.stats.stars[usize::from(d.mode.min(3))];
    let rated = diffs.iter().filter(|d| own(d) > 0.0).count();
    let mut odd: Vec<f64> = diffs.iter().map(|d| own(d)).filter(|s| !(0.0..20.0).contains(s)).collect();
    odd.sort_by(f64::total_cmp);
    println!("stars outside 0..20: {} e.g. {:?}", odd.len(), &odd[odd.len().saturating_sub(5)..]);
    let played = diffs.iter().filter(|d| d.stats.last_played_ms.is_some()).count();
    println!("{} diffs, {rated} rated in own mode, {played} played", diffs.len());
    for (label, ok) in [
        // Aspire/joke maps really do rate 40-300 stars, so only check the value is sane.
        ("stars finite, >= 0", diffs.iter().all(|d| own(d).is_finite() && own(d) >= 0.0)),
        ("AR 0..11", diffs.iter().all(|d| (0.0..=11.0).contains(&d.stats.ar))),
        ("bpm 0..2000 for most", diffs.iter().filter(|d| d.stats.bpm > 0.0 && d.stats.bpm < 2000.0).count() * 100 > diffs.len() * 95),
        (
            "length >= 0 and most under 10 min",
            diffs.iter().all(|d| d.stats.length_ms >= 0.0) && diffs.iter().filter(|d| d.stats.length_ms < 600_000.0).count() * 100 > diffs.len() * 90,
        ),
        ("md5 is 32 hex or empty", diffs.iter().all(|d| matches!(d.stats.md5.len(), 0 | 32))),
    ] {
        println!("{label}: {ok}");
        assert!(ok, "{label}");
    }
    let longest = diffs.iter().map(|d| d.stats.length_ms).fold(0.0, f64::max);
    println!("longest {:.0} min", longest / 60_000.0);
    println!("no md5: {}", diffs.iter().filter(|d| d.stats.md5.is_empty()).count());
    let years = |ms: i64| 1970 + ms / (365 * 24 * 3_600_000);
    let added: Vec<i64> = diffs.iter().map(|d| d.stats.added_ms).filter(|&m| m > 0).collect();
    println!("added years {}..{}", years(*added.iter().min().unwrap()), years(*added.iter().max().unwrap()));
    let fp = SongsFingerprint { songs_dir: songs.clone(), songs_dir_mtime: (0, 0), osu_db: None };
    let idx = finalize_songs_index(&songs, "osu!.db", SOURCE_OSU_DB, fp, None, recs.values().cloned().collect(), player.clone());
    use crate::songs_filter::{GroupMode, SongsFilterOptions, SortMode};
    for (q, sort, group) in [
        ("", SortMode::Artist, GroupMode::None),
        ("a", SortMode::Title, GroupMode::None),
        ("stars>4 bpm>150", SortMode::Bpm, GroupMode::Artist),
        ("", SortMode::Difficulty, GroupMode::Difficulty),
        ("\"the\" length<3:00", SortMode::LastPlayed, GroupMode::RankedStatus),
    ] {
        let opts = SongsFilterOptions { sort, group, ..SongsFilterOptions::default() };
        let t = Instant::now();
        let out = idx.select(q, &opts, &[], crate::songs_filter::now_ms());
        println!("filter {q:?} {sort:?}/{group:?}: {} cards, {} groups, {:?}", out.cards.len(), out.groups.len(), t.elapsed());
    }
    if let Ok(bytes) = fs::read(path.with_file_name("collection.db")) {
        let cols = parse_collection_db(&bytes).unwrap();
        let md5s: HashSet<&str> = diffs.iter().map(|d| d.stats.md5.as_str()).collect();
        let listed: usize = cols.iter().map(|c| c.md5s.len()).sum();
        let found: usize = cols.iter().map(|c| c.md5s.iter().filter(|m| md5s.contains(m.as_str())).count()).sum();
        println!("{} collections, {found} of {listed} entries found in osu!.db", cols.len());
    }
}

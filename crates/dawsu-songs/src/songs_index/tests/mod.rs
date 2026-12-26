mod stats_and_large_indexes;

use super::binary::{decode_cache_bytes, parse_osu_db_records, write_cache_string};
use super::*;
use dawsu_test_support::Scratch;
use std::time::{Duration, UNIX_EPOCH};

/// Builds the index and keeps its cache under `cache_root`, as the Songs list does.
fn load_or_build_songs_index(songs_dir: &Path, cache_root: &Path, force_refresh: bool) -> SongsIndex {
    let (index, needs_save) = build_songs_index_from_cache(songs_dir, cache_root, force_refresh);
    if needs_save {
        index.save_to_cache(cache_root).unwrap();
    }
    index
}

fn write_osu_string(out: &mut Vec<u8>, s: &str) {
    if s.is_empty() {
        out.push(0x00);
        return;
    }
    out.push(0x0b);
    let mut len = s.len();
    loop {
        let mut byte = (len & 0x7f) as u8;
        len >>= 7;
        if len != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if len == 0 {
            break;
        }
    }
    out.extend_from_slice(s.as_bytes());
}

/// osu!.db fields the older tests leave at their defaults.
#[derive(Clone)]
struct Synth {
    stars: [f64; 4],
    diff_values: [f32; 4],
    total_ms: i32,
    red_lines: Vec<(f64, f64)>,
    md5: String,
    beatmap_id: i32,
    grades: [u8; 4],
    source: String,
    last_played_ticks: Option<i64>,
    last_modified_ticks: i64,
}

impl Default for Synth {
    fn default() -> Self {
        Self {
            stars: [5.25, 0.0, 0.0, 0.0],
            diff_values: [0.0; 4],
            total_ms: 0,
            red_lines: Vec::new(),
            md5: "deadbeef".into(),
            beatmap_id: 100,
            grades: [9; 4],
            source: "source".into(),
            last_played_ticks: None,
            last_modified_ticks: 0,
        }
    }
}

fn db_header(out: &mut Vec<u8>, version: i32, folders: i32, beatmaps: i32, player: &str) {
    out.extend_from_slice(&version.to_le_bytes());
    out.extend_from_slice(&folders.to_le_bytes());
    out.push(1); // account_unlocked
    out.extend_from_slice(&0i64.to_le_bytes()); // unlock_date
    write_osu_string(out, player);
    out.extend_from_slice(&beatmaps.to_le_bytes());
}

#[allow(clippy::too_many_arguments)]
fn push_synth(
    out: &mut Vec<u8>,
    version: i32,
    artist: &str,
    artist_unicode: &str,
    title: &str,
    title_unicode: &str,
    creator: &str,
    diff: &str,
    osu_file: &str,
    set_id: i32,
    mode: u8,
    tags: &str,
    folder: &str,
    use_f32_stars: bool,
    ranked_status: u8,
    x: &Synth,
) {
    if version < 20191106 {
        out.extend_from_slice(&0i32.to_le_bytes());
    }
    write_osu_string(out, artist);
    write_osu_string(out, artist_unicode);
    write_osu_string(out, title);
    write_osu_string(out, title_unicode);
    write_osu_string(out, creator);
    write_osu_string(out, diff);
    write_osu_string(out, "audio.mp3");
    write_osu_string(out, &x.md5);
    write_osu_string(out, osu_file);
    out.push(ranked_status);
    out.extend_from_slice(&[0u8; 6]); // circle/slider/spinner counts
    out.extend_from_slice(&x.last_modified_ticks.to_le_bytes());
    if version < 20140609 {
        for v in x.diff_values {
            out.push(v as u8);
        }
    } else {
        for v in x.diff_values {
            out.extend_from_slice(&v.to_le_bytes());
        }
    }
    out.extend_from_slice(&1.4f64.to_le_bytes()); // slider velocity
    if version >= 20140609 {
        for stars in x.stars {
            if stars == 0.0 {
                out.extend_from_slice(&0i32.to_le_bytes());
                continue;
            }
            // A DT entry first, so the reader must pick the nomod one.
            out.extend_from_slice(&2i32.to_le_bytes());
            for (mods, value) in [(64i32, stars * 1.4), (0i32, stars)] {
                out.push(0x08);
                out.extend_from_slice(&mods.to_le_bytes());
                if use_f32_stars {
                    out.push(0x0c);
                    out.extend_from_slice(&(value as f32).to_le_bytes());
                } else {
                    out.push(0x0d);
                    out.extend_from_slice(&value.to_le_bytes());
                }
            }
        }
    }
    out.extend_from_slice(&0i32.to_le_bytes()); // drain
    out.extend_from_slice(&x.total_ms.to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes()); // preview
    out.extend_from_slice(&((x.red_lines.len() + 1) as i32).to_le_bytes());
    for (len, time) in &x.red_lines {
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&time.to_le_bytes());
        out.push(1);
    }
    out.extend_from_slice(&[0u8; 17]); // a zeroed point, which the reader skips
    out.extend_from_slice(&x.beatmap_id.to_le_bytes());
    out.extend_from_slice(&set_id.to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes()); // thread_id
    out.extend_from_slice(&x.grades);
    out.extend_from_slice(&[0u8; 6]); // local_offset + stack_leniency
    out.push(mode);
    write_osu_string(out, &x.source);
    write_osu_string(out, tags);
    out.extend_from_slice(&0i16.to_le_bytes());
    write_osu_string(out, "");
    out.push(u8::from(x.last_played_ticks.is_none())); // unplayed
    out.extend_from_slice(&x.last_played_ticks.unwrap_or(0).to_le_bytes());
    out.push(0); // is_osz2
    write_osu_string(out, folder);
    out.extend_from_slice(&[0u8; 13]);
    if version < 20140609 {
        out.extend_from_slice(&0i16.to_le_bytes());
    }
    out.extend_from_slice(&[0u8; 5]);
}

fn build_synthetic_db(version: i32, use_f32_stars: bool) -> Vec<u8> {
    let mut out = Vec::new();
    db_header(&mut out, version, 2, 5, "Yoge");
    let ghost = "123456 Camellia - Ghost";
    let expert = "Camellia - Ghost (Monstrata) [Expert].osu";
    let hard = "Camellia - Ghost (Monstrata) [Hard].osu";
    for (artist, artist_u, title, title_u, creator, diff, file, set_id, mode, tags, folder) in [
        ("Camellia", "かめりあ", "Ghost", "ゴースト", "Monstrata", "Expert", expert, 123456, 0, "edm bass tech", ghost),
        // Duplicate filename in same folder should be deduped.
        ("Camellia", "かめりあ", "Ghost", "ゴースト", "Monstrata", "Expert", expert, 123456, 0, "edm bass tech", ghost),
        ("Camellia", "かめりあ", "Ghost", "ゴースト", "Monstrata", "Hard", hard, 123456, 0, "edm bass tech", ghost),
        // Path traversal filename must be rejected cleanly.
        ("Camellia", "", "Ghost", "", "Monstrata", "Evil", "../evil.osu", 123456, 0, "", ghost),
        // Entry whose folder does not exist on disk should be skipped cleanly.
        ("Missing", "", "Deleted Map", "", "Nobody", "Normal", "missing.osu", 999999, 1, "gone", "999999 Missing - Deleted Map"),
    ] {
        let x = Synth::default();
        push_synth(&mut out, version, artist, artist_u, title, title_u, creator, diff, file, set_id, mode, tags, folder, use_f32_stars, 0, &x);
    }
    out
}

/// The folders a search finds, in list order.
fn search<'a>(idx: &'a SongsIndex, query: &str, online_only: bool) -> Vec<&'a str> {
    let opts = crate::songs_filter::SongsFilterOptions { online_only, ..Default::default() };
    idx.select(query, &opts, &[], 0).cards.iter().map(|card| idx.mapsets[card.set].entry.folder.as_str()).collect()
}

/// The index of osu!.db's bytes alone, for the folders in `songs_dir`.
fn index_of_db(db: &[u8], songs_dir: &Path) -> SongsIndex {
    let (player, records) = parse_osu_db_records(db, &list_subfolders(songs_dir)).expect("parse synthetic osu!.db");
    let fp = SongsFingerprint { songs_dir: songs_dir.to_path_buf(), songs_dir_mtime: (0, 0), osu_db: None };
    finalize_songs_index(songs_dir, "osu!.db", SOURCE_OSU_DB, fp, None, records.into_values().collect(), player)
}

#[test]
fn parses_synthetic_osu_db_v2021_and_v2025_dedups_and_rejects_traversal() {
    let scratch = Scratch::new("songs-index-db");
    let songs_dir = scratch.path("Songs");
    let existing = songs_dir.join("123456 Camellia - Ghost");
    fs::create_dir_all(&existing).unwrap();

    for (version, f32_stars) in [(20211103, false), (20250107, true)] {
        let db_bytes = build_synthetic_db(version, f32_stars);
        let parsed = index_of_db(&db_bytes, &songs_dir);
        assert_eq!(parsed.mapsets.len(), 1);
        let set = &parsed.mapsets[0].entry;
        assert_eq!(set.set_id, 123456);
        assert_eq!(set.artist, "Camellia");
        assert_eq!(set.title, "Ghost");
        assert_eq!(set.creator, "Monstrata");
        assert_eq!(set.tags, "edm bass tech");
        assert_eq!(set.diffs.len(), 2);
        assert_eq!(set.diffs[0].version, "Expert");
        assert_eq!(set.diffs[1].version, "Hard");
        assert!(set.diffs[0].path.ends_with("Camellia - Ghost (Monstrata) [Expert].osu"));
    }
}

#[test]
fn discovers_osu_db_via_parent_and_beatmap_directory_cfg_and_ignores_unrelated() {
    let scratch = Scratch::new("songs-index-discover");
    let external_songs = scratch.path("DriveD/MySongs");
    fs::create_dir_all(&external_songs).unwrap();

    // Unrelated osu! install pointing elsewhere must be ignored.
    let other_root = scratch.path("OtherOsu");
    let other_songs = scratch.path("OtherOsu/Songs");
    fs::create_dir_all(&other_root).unwrap();
    fs::create_dir_all(&other_songs).unwrap();
    fs::write(other_root.join("osu!.db"), b"other").unwrap();
    fs::write(other_root.join("osu!.User.cfg"), "BeatmapDirectory = Songs\r\n").unwrap();

    // Matching osu! install pointing to external_songs via quoted BeatmapDirectory with BOM.
    let real_root = scratch.path("AppDataOsu");
    fs::create_dir_all(&real_root).unwrap();
    let real_db = real_root.join("osu!.db");
    fs::write(&real_db, b"real").unwrap();
    fs::write(real_root.join("osu!.Yoge.cfg"), format!("\u{feff}BeatmapDirectory = \"{}/\"\r\n", external_songs.display())).unwrap();

    let found = discover_osu_db_with_candidates(&external_songs, &[other_root, real_root.clone()]);
    assert_eq!(found.as_deref(), Some(real_db.as_path()));

    // Empty BeatmapDirectory must not falsely match.
    let empty_cfg_root = scratch.path("EmptyCfgOsu");
    fs::create_dir_all(&empty_cfg_root).unwrap();
    fs::write(empty_cfg_root.join("osu!.db"), b"empty").unwrap();
    fs::write(empty_cfg_root.join("osu!.cfg"), "BeatmapDirectory =\n").unwrap();
    assert_eq!(discover_osu_db_with_candidates(&external_songs, &[empty_cfg_root]), None);

    // Parent directory check takes precedence.
    let parent_db = scratch.path("DriveD/osu!.db");
    fs::write(&parent_db, b"parent").unwrap();
    assert_eq!(discover_osu_db_with_candidates(&external_songs, &[real_root]), Some(parent_db));
}

#[cfg(windows)]
#[test]
fn songs_on_the_root_of_a_drive_keep_its_backslash() {
    let scratch = Scratch::new("songs-index-drive-root");
    for (written, folder) in [("E:\\", "E:\\"), ("E:\\Songs\\", "E:\\Songs")] {
        fs::write(scratch.path("osu!.User.cfg"), format!("BeatmapDirectory = {written}\r\n")).unwrap();
        let found = beatmap_directories_in_osu_folder(&scratch.path(""));
        assert_eq!(found.iter().map(|dir| dir.to_str().unwrap()).collect::<Vec<_>>(), [folder]);
    }
}

#[test]
fn header_scanner_handles_section_order_and_non_utf8_legacy_bytes() {
    let scratch = Scratch::new("songs-index-headers");
    let songs_dir = scratch.path("Songs");
    let map_folder = songs_dir.join("42000 xi - Freedom Dive");
    fs::create_dir_all(&map_folder).unwrap();

    // [Difficulty] before [Metadata], [Metadata] before [General], and Shift-JIS/Latin-1 bytes.
    let mut osu_bytes = Vec::new();
    osu_bytes.extend_from_slice(b"osu file format v9\n// comment ");
    osu_bytes.extend_from_slice(&[0x82, 0xa0, 0xff, b'\n']);
    osu_bytes.extend_from_slice(b"[Difficulty]\nHPDrainRate:6\n[Metadata]\n");
    osu_bytes.extend_from_slice("Title:Freedom Dive\nTitleUnicode:フリーダムダイヴ\nArtist:xi\nArtistUnicode:悪\nCreator:Nakagawa-Kanon\nVersion:Four Dimensions\nTags:bms stream\nBeatmapSetID:42000\n".as_bytes());
    osu_bytes.extend_from_slice(b"[General]\nMode: 2\n[HitObjects]\nTitle:Wrong\n");
    fs::write(map_folder.join("xi - Freedom Dive [Four Dimensions].osu"), osu_bytes).unwrap();

    // A broken osu!.db next to Songs: the folders are scanned instead.
    fs::write(scratch.path("osu!.db"), b"not a valid osu db").unwrap();

    // This saves no `.sidx`, so each call scans every folder.
    let scan = || build_songs_index_from_cache(&songs_dir, &scratch.path("data"), false).0;
    let scanned = scan();
    assert_eq!(scanned.source, "folder-scan");
    assert_eq!(scanned.mapsets.len(), 1);
    let set = &scanned.mapsets[0].entry;
    assert_eq!(set.title, "Freedom Dive");
    assert_eq!(set.artist, "xi");
    assert_eq!(set.creator, "Nakagawa-Kanon");
    assert_eq!(set.set_id, 42000);
    assert_eq!(set.diffs.len(), 1);
    assert_eq!(set.diffs[0].mode, 2);

    // A second difficulty of the mapset has a mode of its own.
    fs::write(map_folder.join("Another.osu"), "[General]\nMode: 1\n[Metadata]\nTitle:Freedom Dive\nArtist:xi\nVersion:Another\nBeatmapSetID:42000\n").unwrap();
    let modes: Vec<_> = scan().mapsets[0].entry.diffs.iter().map(|d| (d.version.clone(), d.mode)).collect();
    assert_eq!(modes, [("Another".to_string(), 1), ("Four Dimensions".to_string(), 2)]);

    // Also test parallel path (> PARALLEL_THRESHOLD folders).
    for i in 0..20 {
        let dir = songs_dir.join(format!("10{i:02} Parallel - Map {i}"));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("p.osu"), format!("[General]\nMode: 0\n[Metadata]\nTitle:Map {i}\nArtist:Parallel\nVersion:Normal\nBeatmapSetID:{i}\n")).unwrap();
    }
    assert_eq!(scan().mapsets.len(), 21);
}

#[test]
fn sidx_cache_persists_nested_tracks_empty_folders_recovers_corrupt_and_supports_cjk() {
    let scratch = Scratch::new("songs-index-sidx");
    let songs_dir = scratch.path("Songs");
    let map_dir = songs_dir.join("123456 Camellia - Ghost");
    let empty_dir = songs_dir.join("Failed");
    fs::create_dir_all(&map_dir).unwrap();
    fs::create_dir_all(&empty_dir).unwrap();
    fs::write(
        map_dir.join("Camellia - Ghost [Expert].osu"),
        "[General]\nMode:0\n[Metadata]\nArtist:Camellia\nArtistUnicode:かめりあ\nTitle:Ghost\nTitleUnicode:ゴースト\nCreator:Monstrata\nVersion:Expert\nBeatmapSetID:123456\n",
    )
    .unwrap();

    let nested_cache = scratch.path("nested/app/data");

    // 1. Cold scan creates nested cache_root and persists both mapset and 0-diff `Failed/`.
    let first = load_or_build_songs_index(&songs_dir, &nested_cache, false);
    assert_eq!(first.source, "folder-scan");
    assert_eq!(first.mapsets.len(), 1);
    assert!(first.empty_folders.contains_key("failed"));
    assert!(cache_file_path(&nested_cache, &songs_dir).is_file());
    // A Unicode CJK query matches.
    assert_eq!(search(&first, "かめりあ ゴースト", false).len(), 1);

    // 2. Warm load uses `.sidx`, detects added & deleted folders without re-reading unchanged ones.
    let added = songs_dir.join("777 New - Song");
    fs::create_dir_all(&added).unwrap();
    fs::write(added.join("New - Song [Hard].osu"), "[Metadata]\nArtist:New\nTitle:Song\nVersion:Hard\n").unwrap();
    let warm = load_or_build_songs_index(&songs_dir, &nested_cache, false);
    assert_eq!(warm.source, "cache");
    assert_eq!(warm.mapsets.len(), 2);

    // Removing all `.osu` files inside `777 New - Song` moves it out of `mapsets`.
    std::thread::sleep(Duration::from_millis(30));
    fs::remove_file(added.join("New - Song [Hard].osu")).unwrap();
    let after_del = load_or_build_songs_index(&songs_dir, &nested_cache, false);
    assert_eq!(after_del.source, "cache");
    assert_eq!(after_del.mapsets.len(), 1);

    // 3. Corrupt `.sidx` with absurd counts must not OOM and recovers cleanly.
    let cache_file = cache_file_path(&nested_cache, &songs_dir);
    let mut bad = Vec::new();
    bad.extend_from_slice(CACHE_MAGIC);
    bad.extend_from_slice(&CACHE_VERSION.to_le_bytes());
    write_cache_string(&mut bad, &clean_path_for_compare(&songs_dir));
    bad.push(SOURCE_FOLDER_SCAN);
    bad.push(0); // no db
    bad.extend_from_slice(&0i64.to_le_bytes());
    bad.extend_from_slice(&0u32.to_le_bytes());
    bad.extend_from_slice(&u32::MAX.to_le_bytes()); // huge entry count
    fs::write(&cache_file, bad).unwrap();

    let recovered = load_or_build_songs_index(&songs_dir, &nested_cache, false);
    assert_eq!(recovered.source, "folder-scan");
    assert_eq!(recovered.mapsets.len(), 1);
}

#[test]
fn corrupt_osu_db_rescues_from_sidx_without_repeat_fail_and_refresh_escapes() {
    let scratch = Scratch::new("songs-index-rescue");
    let songs_dir = scratch.path("Songs");
    let map_dir = songs_dir.join("123456 Camellia - Ghost");
    fs::create_dir_all(&map_dir).unwrap();
    fs::write(map_dir.join("Camellia - Ghost [Expert].osu"), "[Metadata]\nArtist:Camellia\nTitle:Ghost\nVersion:Expert\n").unwrap();

    let cache_root = scratch.path("data");
    // Seed valid `.sidx` while DB is absent.
    let seeded = load_or_build_songs_index(&songs_dir, &cache_root, false);
    assert_eq!(seeded.source, "folder-scan");

    // Now add a corrupt `osu!.db` AND add a new `.osu` folder.
    fs::write(scratch.path("osu!.db"), b"corrupt binary payload").unwrap();
    let extra = songs_dir.join("999 Extra - Track");
    fs::create_dir_all(&extra).unwrap();
    fs::write(extra.join("Extra.osu"), "[Metadata]\nArtist:Extra\nTitle:Track\nVersion:Insane\n").unwrap();

    let rescued = load_or_build_songs_index(&songs_dir, &cache_root, false);
    assert_eq!(rescued.source, "cache");
    assert_eq!(rescued.mapsets.len(), 2);
    // C3: live observed fingerprint matches even though `osu!.db` is corrupt, so `is_fresh` is true!
    assert!(rescued.is_fresh());

    // `force_refresh = true` must NOT serve `CacheRescue`; it runs `FullScan` (`"folder-scan"`).
    let refreshed = load_or_build_songs_index(&songs_dir, &cache_root, true);
    assert_eq!(refreshed.source, "folder-scan");
    assert_eq!(refreshed.mapsets.len(), 2);
    assert!(refreshed.is_fresh());
}

#[test]
fn parse_db_preserves_locally_patched_hs_diff_after_osu_db_rewrite() {
    let scratch = Scratch::new("songs-index-m3-preserve");
    let songs_dir = scratch.path("Songs");
    let map_dir = songs_dir.join("123456 Camellia - Ghost");
    fs::create_dir_all(&map_dir).unwrap();
    fs::write(
        map_dir.join("Camellia - Ghost (Monstrata) [Expert].osu"),
        "[Metadata]\nArtist:Camellia\nTitle:Ghost\nCreator:Monstrata\nVersion:Expert\nBeatmapSetID:123456\n",
    )
    .unwrap();
    fs::write(
        map_dir.join("Camellia - Ghost (Monstrata) [Hard].osu"),
        "[Metadata]\nArtist:Camellia\nTitle:Ghost\nCreator:Monstrata\nVersion:Hard\nBeatmapSetID:123456\n",
    )
    .unwrap();
    fs::write(scratch.path("osu!.db"), build_synthetic_db(20250107, true)).unwrap();

    let cache_root = scratch.path("data");
    let idx = load_or_build_songs_index(&songs_dir, &cache_root, false);
    assert_eq!(idx.source, "osu!.db");
    assert_eq!(idx.mapsets[0].entry.diffs.len(), 2);

    // User creates a [Hitsounds] diff inside `dawsu!`; the next load puts it in `.sidx` (`from_osu_db = false`).
    std::thread::sleep(Duration::from_millis(30));
    fs::write(
        map_dir.join("Camellia - Ghost (Monstrata) [Hitsounds].osu"),
        "[Metadata]\nArtist:Camellia\nTitle:Ghost\nCreator:Monstrata\nVersion:Hitsounds\nBeatmapSetID:123456\n",
    )
    .unwrap();
    let idx = load_or_build_songs_index(&songs_dir, &cache_root, false);
    assert_eq!(idx.mapsets[0].entry.diffs.len(), 3);

    // Simulate osu!stable rewriting `osu!.db` slightly later (newer mtime) without scanning `[Hitsounds]`.
    std::thread::sleep(Duration::from_millis(25));
    let db2 = build_synthetic_db(20250107, true);
    fs::write(scratch.path("osu!.db"), &db2).unwrap();

    let reloaded = load_or_build_songs_index(&songs_dir, &cache_root, false);
    assert_eq!(reloaded.source, "osu!.db");
    assert_eq!(reloaded.mapsets[0].entry.diffs.len(), 3);
    assert!(reloaded.mapsets[0].entry.diffs.iter().any(|d| d.version == "Hitsounds"));
}

#[test]
fn online_only_hides_sets_without_an_online_id_through_sidx_and_rescans() {
    let scratch = Scratch::new("songs-index-online");
    let songs_dir = scratch.path("Songs");
    let osu = |version: &str| format!("[Metadata]\nArtist:A\nTitle:T\nVersion:{version}\n");
    // osu!stable ranked_status per diff: 0 unknown, 2 graveyard/pending, 4 ranked, 5 approved,
    // 7 loved. osu!stable drops a ranked set to 2 once its files change locally, so a set the
    // mapper is editing keeps only its online id. -1 is a set that was never submitted.
    // (folder, online set id, [(difficulty, ranked status)])
    type Set = (&'static str, i32, &'static [(&'static str, u8)]);
    let sets: [Set; 5] = [
        ("1 Ranked - Set", 1, &[("Easy", 2), ("Hard", 4)]),
        ("2 Approved - Set", 2, &[("Hard", 5)]),
        ("3 Loved - Set", 3, &[("Hard", 7)]),
        ("4 Edited - Ranked", 4, &[("Hard", 2)]),
        ("5 Offline - Set", -1, &[("Hard", 0)]),
    ];
    let mut db = Vec::new();
    db_header(&mut db, 20250107, 5, 6, "Yoge");
    for (folder, set_id, diffs) in sets {
        let dir = songs_dir.join(folder);
        fs::create_dir_all(&dir).unwrap();
        for (diff, status) in diffs {
            let file = format!("{diff}.osu");
            fs::write(dir.join(&file), osu(diff)).unwrap();
            push_synth(&mut db, 20250107, folder, "", "T", "", "M", diff, &file, set_id, 0, "", folder, true, *status, &Synth::default());
        }
    }
    // A folder osu! has no record of and whose .osu names no set id: offline, so it is hidden.
    let local = songs_dir.join("6 Local - Only");
    fs::create_dir_all(&local).unwrap();
    fs::write(local.join("Normal.osu"), osu("Normal")).unwrap();
    fs::write(scratch.path("osu!.db"), &db).unwrap();

    let ranked_sets = ["1 Ranked - Set", "2 Approved - Set"];
    let online_sets = ["1 Ranked - Set", "2 Approved - Set", "3 Loved - Set", "4 Edited - Ranked"];
    let parsed = index_of_db(&db, &songs_dir);
    let parsed_ranked: Vec<&str> = parsed.mapsets.iter().filter(|m| m.entry.ranked).map(|m| m.entry.folder.as_str()).collect();
    assert_eq!(parsed_ranked, ranked_sets);

    fn sorted(mut folders: Vec<&str>) -> Vec<&str> {
        folders.sort_unstable();
        folders
    }
    let cache_root = scratch.path("data");
    let idx = load_or_build_songs_index(&songs_dir, &cache_root, false);
    assert_eq!(idx.source, "osu!.db");
    assert_eq!(search(&idx, "", false).len(), 6);
    assert_eq!(sorted(search(&idx, "", true)), online_sets);
    assert_eq!(sorted(search(&idx, "set", true)), ["1 Ranked - Set", "2 Approved - Set", "3 Loved - Set"]);
    assert_eq!(search(&idx, "", true)[0], "1 Ranked - Set");

    // `.sidx` round-trip keeps the flag; a version 1 cache (no flag) is rejected and rebuilt.
    let bytes = encode_cache_bytes(&idx);
    let decoded = decode_cache_bytes(&bytes, &songs_dir).unwrap();
    let mut cached_ranked: Vec<&str> = decoded.records.iter().filter(|r| r.ranked).map(|r| r.folder.as_str()).collect();
    cached_ranked.sort_unstable();
    assert_eq!(cached_ranked, ranked_sets);
    let mut old = bytes.clone();
    old[8..12].copy_from_slice(&1u32.to_le_bytes());
    assert!(decode_cache_bytes(&old, &songs_dir).is_none());

    // Folder rescans keep the status: a warm `.sidx` load that rescans a changed folder...
    std::thread::sleep(Duration::from_millis(30));
    fs::write(songs_dir.join("2 Approved - Set").join("HS.osu"), osu("Hitsounds")).unwrap();
    let warm = load_or_build_songs_index(&songs_dir, &cache_root, false);
    assert_eq!(warm.source, "osu!.db");
    assert_eq!(sorted(search(&warm, "", true)), online_sets);

    // ...and osu!stable rewriting `osu!.db` afterwards.
    std::thread::sleep(Duration::from_millis(30));
    fs::write(scratch.path("osu!.db"), &db).unwrap();
    let reparsed = load_or_build_songs_index(&songs_dir, &cache_root, false);
    assert_eq!(reparsed.source, "osu!.db");
    assert_eq!(reparsed.mapsets.len(), 6);
    assert_eq!(sorted(search(&reparsed, "", true)), online_sets);

    // Refresh re-parses osu!.db and rescans the locally changed folder.
    let refreshed = load_or_build_songs_index(&songs_dir, &cache_root, true);
    assert_eq!(refreshed.source, "osu!.db");
    assert_eq!(sorted(search(&refreshed, "", true)), online_sets);
}

#[test]
fn pre_1970_timestamps_order_monotonically() {
    let t_earlier = UNIX_EPOCH - Duration::from_millis(1200);
    let t_later = UNIX_EPOCH - Duration::from_millis(200);
    let t_epoch = UNIX_EPOCH;
    let t_after = UNIX_EPOCH + Duration::from_millis(200);
    assert!(system_time_stamp(t_earlier) < system_time_stamp(t_later));
    assert!(system_time_stamp(t_later) < system_time_stamp(t_epoch));
    assert!(system_time_stamp(t_epoch) < system_time_stamp(t_after));
}

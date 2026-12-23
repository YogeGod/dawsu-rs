//! `.osz` import and export (osu format design doc Responsibilities 10 and 13, invariants 10, 13
//! and 14; the last-four-parts plan, part C). Old cases are from the old app's
//! `NewDiffAndOszTests.cs` at c81774e.

use dawsu_osu_format::{OszChanges, OszExport, OszImport, OszLimits, export_osz, export_osz_with, import_osz};
use dawsu_test_support::{Scratch, save_pack_dir};
use std::io::Write;
use std::path::{Path, PathBuf};

/// A zip of `(name, bytes)` entries; a name ending in `/` is a folder entry.
fn zip(path: &Path, entries: &[(&str, &[u8])]) {
    let mut w = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    for (name, bytes) in entries {
        if name.ends_with('/') {
            w.add_directory(*name, options).unwrap();
        } else {
            w.start_file(*name, options).unwrap();
            w.write_all(bytes).unwrap();
        }
    }
    w.finish().unwrap();
}

fn import(archive: &Path, songs: &Path) -> OszImport {
    import_osz(archive, songs, OszLimits::default(), &|| false, &mut |_, _| {}).unwrap()
}

fn imported(outcome: OszImport) -> PathBuf {
    match outcome {
        OszImport::Imported { folder } => folder,
        other => panic!("{other:?}"),
    }
}

/// Every file under `dir` as (relative path with `/`, bytes), sorted.
fn files(dir: &Path) -> Vec<(String, Vec<u8>)> {
    fn walk(dir: &Path, prefix: &str, out: &mut Vec<(String, Vec<u8>)>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let e = e.unwrap();
            let rel = format!("{prefix}{}", e.file_name().to_string_lossy());
            if e.file_type().unwrap().is_dir() {
                walk(&e.path(), &format!("{rel}/"), out);
            } else {
                out.push((rel, std::fs::read(e.path()).unwrap()));
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, "", &mut out);
    out.sort();
    out
}

fn songs_entries(songs: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(songs).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    v.sort();
    v
}

#[test]
fn a_folder_is_named_after_the_archive_and_a_clash_gives_2() {
    let s = Scratch::new("osz-name");
    let songs = s.path("Songs");
    std::fs::create_dir(&songs).unwrap();
    let archive = s.path("Map Set.osz");
    zip(&archive, &[("map.osu", b"osu file format v14\r\n"), ("sb/", b""), ("sb\\bg.png", b"png")]);
    let first = imported(import(&archive, &songs));
    assert_eq!(first, songs.join("Map Set"));
    assert_eq!(
        files(&first),
        [("map.osu".to_string(), b"osu file format v14\r\n".to_vec()), ("sb/bg.png".to_string(), b"png".to_vec())],
        "folder entries skipped, backslashes are folders"
    );
    assert_eq!(imported(import(&archive, &songs)), songs.join("Map Set (2)"), "never merged into an existing folder");
    assert_eq!(songs_entries(&songs), ["Map Set", "Map Set (2)"], "no staging folder left");
}

#[test]
fn the_archive_s_own_name_is_cleaned() {
    let s = Scratch::new("osz-archive-name");
    let songs = s.path("Songs");
    std::fs::create_dir(&songs).unwrap();
    for (archive, folder) in [("Hello..osz", "Hello"), ("CON.osz", "Imported beatmap"), ("a_b.osz", "a_b")] {
        let path = s.path(archive);
        zip(&path, &[("map.osu", b"x")]);
        assert_eq!(imported(import(&path, &songs)), songs.join(folder), "{archive}");
    }
}

#[test]
fn unsafe_entry_names_are_refused_and_nothing_is_written() {
    let s = Scratch::new("osz-unsafe");
    let songs = s.path("Songs");
    std::fs::create_dir(&songs).unwrap();
    for (i, bad) in [
        "../evil.txt",
        "sub/../../evil.txt",
        "/evil.txt",
        "C:/evil.txt",
        "map.osu:hidden",
        "sounds/NUL.wav",
        "COM1",
        "trail./x.wav",
        "space /x.wav",
        "a<b.wav",
        "sub//x.wav",
    ]
    .iter()
    .enumerate()
    {
        let path = s.path(&format!("bad{i}.osz"));
        zip(&path, &[("map.osu", b"x"), (bad, b"evil")]);
        assert!(matches!(import(&path, &songs), OszImport::UnsafeName(_)), "{bad}");
    }
    let path = s.path("case.osz");
    zip(&path, &[("Audio.mp3", b"a"), ("audio.mp3", b"b")]);
    assert!(matches!(import(&path, &songs), OszImport::UnsafeName(_)), "two names that differ only in case");
    let path = s.path("legacy-collision.osz");
    zip(&path, &[("a?b.wav", b"a"), ("a_b.wav", b"b")]);
    assert!(matches!(import(&path, &songs), OszImport::UnsafeName(_)), "two names that normalize to the same file");
    let path = s.path("link.osz");
    let mut w = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    w.add_symlink("link.wav", "../../outside.wav", zip::write::SimpleFileOptions::default()).unwrap();
    w.finish().unwrap();
    assert!(matches!(import(&path, &songs), OszImport::UnsafeName(_)), "a symlink entry");
    assert!(songs_entries(&songs).is_empty(), "the Songs folder is left empty");
}

#[test]
fn legacy_question_mark_and_unflagged_utf8_entry_names_import_cleanly() {
    let s = Scratch::new("osz-legacy-names");
    let songs = s.path("Songs");
    std::fs::create_dir(&songs).unwrap();

    // 1. Legacy Windows `.osz` with `?` from unmappable ANSI characters in a video filename.
    let q_archive = s.path("Sennzai.osz");
    zip(&q_archive, &[("map.osu", b"osu file format v14\r\n"), ("Sennzai - ?video?.mp4", b"mp4")]);
    let folder = imported(import(&q_archive, &songs));
    assert_eq!(files(&folder), [("Sennzai - _video_.mp4".to_string(), b"mp4".to_vec()), ("map.osu".to_string(), b"osu file format v14\r\n".to_vec())]);

    // 2. Legacy `.osz` with valid UTF-8 filename bytes but ZIP UTF-8 flag bit 11 (0x0800) cleared.
    let utf8_archive = s.path("Japanese.osz");
    let jp_name = "Sennzai - \u{8a18}\u{61b6}.mp4";
    zip(&utf8_archive, &[("map.osu", b"osu file format v14\r\n"), (jp_name, b"jp")]);
    let mut raw = std::fs::read(&utf8_archive).unwrap();
    // Clear bit 11 (0x0800) in local file header (PK\x03\x04 + 6) and central directory header (PK\x01\x02 + 8).
    for i in 0..raw.len().saturating_sub(10) {
        if &raw[i..i + 4] == b"PK\x03\x04" {
            raw[i + 7] &= !0x08;
        } else if &raw[i..i + 4] == b"PK\x01\x02" {
            raw[i + 9] &= !0x08;
        }
    }
    std::fs::write(&utf8_archive, raw).unwrap();
    let jp_folder = imported(import(&utf8_archive, &songs));
    assert_eq!(files(&jp_folder), [(jp_name.to_string(), b"jp".to_vec()), ("map.osu".to_string(), b"osu file format v14\r\n".to_vec())]);
}

#[test]
fn the_limits_and_a_stop_leave_nothing_behind() {
    let s = Scratch::new("osz-limits");
    let songs = s.path("Songs");
    std::fs::create_dir(&songs).unwrap();
    let path = s.path("big.osz");
    zip(&path, &[("a.wav", &[0u8; 600]), ("b.wav", &[1u8; 600])]);
    let small = OszLimits { max_bytes: 1000, max_entries: 20000 };
    assert!(matches!(import_osz(&path, &songs, small, &|| false, &mut |_, _| {}).unwrap(), OszImport::TooLarge));
    let few = OszLimits { max_bytes: 1 << 30, max_entries: 1 };
    assert!(matches!(import_osz(&path, &songs, few, &|| false, &mut |_, _| {}).unwrap(), OszImport::TooManyEntries));
    assert!(matches!(import_osz(&path, &songs, OszLimits::default(), &|| true, &mut |_, _| {}).unwrap(), OszImport::Cancelled));
    std::fs::write(s.path("not.osz"), b"not a zip").unwrap();
    assert!(matches!(import(&s.path("not.osz"), &songs), OszImport::NotAnArchive(_)));
    assert!(songs_entries(&songs).is_empty());
}

#[test]
fn invariant_13_export_then_import_gives_the_same_names_and_bytes() {
    let s = Scratch::new("osz-round-trip");
    let target = s.path("pack.osz");
    let mut steps = Vec::new();
    assert_eq!(export_osz(&save_pack_dir(), &target, &|| false, &mut |done, total| steps.push((done, total))).unwrap(), OszExport::Exported);
    assert_eq!(steps.last().map(|s| s.0 == s.1), Some(true), "progress reaches the total");
    let songs = s.path("Songs");
    std::fs::create_dir(&songs).unwrap();
    let folder = imported(import(&target, &songs));
    assert_eq!(files(&folder), files(&save_pack_dir()));

    let again = s.path("again.osz");
    export_osz(&save_pack_dir(), &again, &|| false, &mut |_, _| {}).unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), std::fs::read(&again).unwrap(), "two exports give the same bytes");
}

#[test]
fn invariant_14_a_failed_or_stopped_export_leaves_the_target_as_it_was() {
    let s = Scratch::new("osz-export-fail");
    let target = s.path("pack.osz");
    std::fs::write(&target, b"the old archive").unwrap();
    assert_eq!(export_osz(&save_pack_dir(), &target, &|| true, &mut |_, _| {}).unwrap(), OszExport::Cancelled);
    assert_eq!(std::fs::read(&target).unwrap(), b"the old archive");
    assert_eq!(songs_entries(s.dir()), ["pack.osz"], "no temporary file left");

    let folder = s.path("Set");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("map.osu"), b"x").unwrap();
    assert_eq!(export_osz(&folder, &folder.join("Set.osz"), &|| false, &mut |_, _| {}).unwrap(), OszExport::TargetInsideFolder);
    assert!(export_osz(&s.path("missing"), &s.path("m.osz"), &|| false, &mut |_, _| {}).is_err(), "a missing folder is an environment failure");
}

#[test]
fn export_osz_skips_internal_dawsu_temp_and_staging_files_but_keeps_real_assets() {
    let s = Scratch::new("osz-export-skip-temp");
    let folder = s.path("Set");
    std::fs::create_dir_all(folder.join("sb")).unwrap();
    std::fs::create_dir_all(folder.join(".importing-123")).unwrap();
    std::fs::create_dir_all(folder.join(".dawsu-staging")).unwrap();
    std::fs::create_dir_all(folder.join("dawsu-backup-old")).unwrap();

    // Legitimate beatmap assets (including dawsu-generated mix samples).
    let mix_name = "dawsu-mix-0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef-1.wav";
    std::fs::write(folder.join("map.osu"), b"osu file format v14\r\n").unwrap();
    std::fs::write(folder.join("audio.mp3"), b"mp3").unwrap();
    std::fs::write(folder.join(mix_name), b"wav").unwrap();
    std::fs::write(folder.join("sb/bg.png"), b"png").unwrap();

    // Internal dawsu temp/staging files & dirs that must never be packed into an .osz.
    std::fs::write(folder.join(".normal-hitnormal2.wav.dawsu-moving"), b"moving").unwrap();
    std::fs::write(folder.join("sb/.sub.wav.dawsu-moving"), b"moving-sub").unwrap();
    std::fs::write(folder.join(".Set.osz.partial-999-0"), b"partial").unwrap();
    std::fs::write(folder.join(".map.osu.42.0.tmp"), b"atomic-tmp").unwrap();
    std::fs::write(folder.join(".clip.f32.tmp"), b"vst-tmp").unwrap();
    std::fs::write(folder.join(".dawsu-lock"), b"lock").unwrap();
    std::fs::write(folder.join(".dawsu-staging/staged.wav"), b"staged").unwrap();
    std::fs::write(folder.join("dawsu-backup.zip"), b"bak").unwrap();
    std::fs::write(folder.join("dawsu-backup-old/map.osu"), b"old-bak").unwrap();
    std::fs::write(folder.join(".importing-123/import.osu"), b"importing").unwrap();

    let target = s.path("Set.osz");
    assert_eq!(export_osz(&folder, &target, &|| false, &mut |_, _| {}).unwrap(), OszExport::Exported);

    let songs = s.path("Songs");
    std::fs::create_dir(&songs).unwrap();
    let unpacked = imported(import(&target, &songs));
    let names: Vec<String> = files(&unpacked).into_iter().map(|(name, _)| name).collect();
    assert_eq!(names, vec!["audio.mp3".to_string(), mix_name.to_string(), "map.osu".to_string(), "sb/bg.png".to_string()]);
}

#[test]
fn export_osz_with_changes_packs_them_and_leaves_the_folder_alone() {
    let s = Scratch::new("osz-export-changes");
    let folder = s.path("Set");
    std::fs::create_dir_all(folder.join("sb")).unwrap();
    for (name, bytes) in [("Map.osu", "old"), ("old.wav", "stale"), ("song.mp3", "song"), ("sb/old.wav", "storyboard")] {
        std::fs::write(folder.join(name), bytes).unwrap();
    }
    let before = files(&folder);
    let mut changes = OszChanges::default();
    changes.written.insert("map.osu".into(), b"new".to_vec());
    changes.written.insert("added.wav".into(), b"added".to_vec());
    changes.left_out.insert("OLD.wav".into());
    let target = s.path("Set.osz");
    assert_eq!(export_osz_with(&folder, &changes, &target, &|| false, &mut |_, _| {}).unwrap(), OszExport::Exported);
    assert_eq!(files(&folder), before);

    let songs = s.path("Songs");
    std::fs::create_dir(&songs).unwrap();
    let packed = files(&imported(import(&target, &songs)));
    let expected = [("added.wav", "added"), ("map.osu", "new"), ("sb/old.wav", "storyboard"), ("song.mp3", "song")];
    assert_eq!(packed, expected.map(|(name, bytes)| (name.to_string(), bytes.as_bytes().to_vec())));

    changes.written.insert("../out.wav".into(), Vec::new());
    assert!(export_osz_with(&folder, &changes, &s.path("bad.osz"), &|| false, &mut |_, _| {}).is_err());
}

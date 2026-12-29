//! The `.dawsuhs` container: what it writes, what it refuses, and that a refused or stopped file
//! leaves nothing behind.

use dawsu_foundation::digest::sha256_hex;
use dawsu_osu_format::{ArchiveError, ArchiveRefusal, ArchiveWriter, OszLimits, ProjectArchive, mapset_files, mapset_tree};
use dawsu_test_support::Scratch;
use std::io::Write;
use std::path::Path;

const RUN: &dyn Fn() -> bool = &|| false;

/// A zip made by hand, as someone else's program would make it.
fn zip(path: &Path, entries: &[(&str, &[u8])]) {
    let mut w = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    for (name, bytes) in entries {
        w.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        w.write_all(bytes).unwrap();
    }
    w.finish().unwrap();
}

fn refusal<T>(result: Result<T, ArchiveError>) -> ArchiveRefusal {
    match result {
        Err(ArchiveError::Refused(refusal)) => refusal,
        Err(ArchiveError::Io(error)) => panic!("a file error, not a refusal: {error}"),
        Ok(_) => panic!("accepted"),
    }
}

fn write(path: &Path, entries: &[(&str, &[u8])]) -> Result<(), ArchiveError> {
    let mut w = ArchiveWriter::create(path, OszLimits::default())?;
    for (name, bytes) in entries {
        w.add_bytes(name, bytes)?;
    }
    w.finish()
}

#[test]
fn what_is_written_reads_back_the_same_and_twice_gives_the_same_file() {
    let s = Scratch::new("archive-round-trip");
    let wav = vec![7u8; 200_000];
    std::fs::write(s.path("clap.wav"), &wav).unwrap();
    for name in ["a.dawsuhs", "b.dawsuhs"] {
        let mut w = ArchiveWriter::create(&s.path(name), OszLimits::default()).unwrap();
        assert_eq!(w.add_file("map/sounds/clap.wav", &s.path("clap.wav"), RUN).unwrap(), sha256_hex(&wav), "the hash of what was packed");
        w.add_bytes("dawsuhs.json", b"{}").unwrap();
        w.finish().unwrap();
    }
    assert_eq!(std::fs::read(s.path("a.dawsuhs")).unwrap(), std::fs::read(s.path("b.dawsuhs")).unwrap());

    let mut archive = ProjectArchive::open(&s.path("a.dawsuhs"), OszLimits::default()).unwrap();
    assert_eq!(archive.names().collect::<Vec<_>>(), ["dawsuhs.json", "map/sounds/clap.wav"]);
    archive.verify(RUN, &mut |_, _| {}).unwrap();
    assert_eq!(archive.read("dawsuhs.json", 10).unwrap(), b"{}");
    assert_eq!(archive.sha256("map/sounds/clap.wav", RUN).unwrap(), sha256_hex(&wav));
    archive.unpack("map/sounds/clap.wav", &s.path("out/sounds/clap.wav"), RUN).unwrap();
    assert_eq!(std::fs::read(s.path("out/sounds/clap.wav")).unwrap(), wav);
}

#[test]
fn compressed_audio_and_pictures_are_stored_and_the_rest_is_compressed() {
    let s = Scratch::new("archive-compression");
    let zeros = vec![0u8; 100_000];
    let entries: Vec<(&str, &[u8])> = vec![("map/a.ogg", &zeros), ("map/b.MP3", &zeros), ("map/c.jpg", &zeros), ("map/d.png", &zeros), ("map/e.wav", &zeros)];
    write(&s.path("p.dawsuhs"), &entries).unwrap();
    let mut zip = zip::ZipArchive::new(std::fs::File::open(s.path("p.dawsuhs")).unwrap()).unwrap();
    for i in 0..zip.len() {
        let entry = zip.by_index(i).unwrap();
        let wav = entry.name_raw().ends_with(b".wav");
        assert_eq!(entry.compressed_size() < 1000, wav, "{}", String::from_utf8_lossy(entry.name_raw()));
    }
}

#[test]
fn packing_and_opening_refuse_the_same_unsafe_names() {
    let s = Scratch::new("archive-names");
    for (i, bad) in
        ["../evil.txt", "map/../../evil.txt", "/evil.txt", "C:/evil.txt", "map/a.osu:hidden", "map/NUL.wav", "map/a?b.wav", "map//x.wav", "map\\x.wav", ""]
            .iter()
            .enumerate()
    {
        let path = s.path(&format!("made{i}.dawsuhs"));
        assert!(matches!(refusal(write(&path, &[(bad, b"evil")])), ArchiveRefusal::UnsafeName(_)), "packing {bad:?}");
        assert!(!path.exists(), "a refused pack leaves no file: {bad:?}");
        let path = s.path(&format!("given{i}.dawsuhs"));
        zip(&path, &[("dawsuhs.json", b"{}"), (bad, b"evil")]);
        assert!(matches!(refusal(ProjectArchive::open(&path, OszLimits::default())), ArchiveRefusal::UnsafeName(_)), "opening {bad:?}");
    }
    let twice: &[(&str, &[u8])] = &[("map/Clap.wav", b"a"), ("map/clap.wav", b"b")];
    assert!(matches!(refusal(write(&s.path("case.dawsuhs"), twice)), ArchiveRefusal::UnsafeName(_)), "names that differ only in case");
    zip(&s.path("case-given.dawsuhs"), twice);
    assert!(matches!(refusal(ProjectArchive::open(&s.path("case-given.dawsuhs"), OszLimits::default())), ArchiveRefusal::UnsafeName(_)));

    let link = s.path("link.dawsuhs");
    let mut w = zip::ZipWriter::new(std::fs::File::create(&link).unwrap());
    w.add_symlink("map/link.wav", "../../outside.wav", zip::write::SimpleFileOptions::default()).unwrap();
    w.finish().unwrap();
    assert!(matches!(refusal(ProjectArchive::open(&link, OszLimits::default())), ArchiveRefusal::UnsafeName(_)), "a symlink entry");
}

#[test]
fn packing_and_opening_share_the_same_limits() {
    let s = Scratch::new("archive-limits");
    let entries: &[(&str, &[u8])] = &[("a", &[1; 60]), ("b", &[2; 60])];
    zip(&s.path("p.dawsuhs"), entries);
    let small = OszLimits { max_bytes: 100, max_entries: 10 };
    let few = OszLimits { max_bytes: 1000, max_entries: 1 };
    assert_eq!(refusal(ProjectArchive::open(&s.path("p.dawsuhs"), small)), ArchiveRefusal::TooLarge);
    assert_eq!(refusal(ProjectArchive::open(&s.path("p.dawsuhs"), few)), ArchiveRefusal::TooManyEntries);
    for (limits, expected) in [(small, ArchiveRefusal::TooLarge), (few, ArchiveRefusal::TooManyEntries)] {
        let path = s.path("made.dawsuhs");
        let mut w = ArchiveWriter::create(&path, limits).unwrap();
        w.add_bytes("a", &[1; 60]).unwrap();
        assert_eq!(refusal(w.add_bytes("b", &[2; 60])), expected);
        drop(w);
        assert!(!path.exists());
    }
    std::fs::write(s.path("big.wav"), [0; 200]).unwrap();
    let mut w = ArchiveWriter::create(&s.path("made.dawsuhs"), small).unwrap();
    assert_eq!(refusal(w.add_file("big.wav", &s.path("big.wav"), RUN)), ArchiveRefusal::TooLarge);
    drop(w);

    let mut archive = ProjectArchive::open(&s.path("p.dawsuhs"), OszLimits::default()).unwrap();
    assert_eq!(refusal(archive.read("a", 59)), ArchiveRefusal::TooLarge, "one entry's own limit");
}

#[test]
fn a_file_that_is_not_a_zip_or_is_damaged_is_refused() {
    let s = Scratch::new("archive-damaged");
    std::fs::write(s.path("text.dawsuhs"), b"hello").unwrap();
    assert!(matches!(refusal(ProjectArchive::open(&s.path("text.dawsuhs"), OszLimits::default())), ArchiveRefusal::NotAnArchive(_)));

    // One flipped byte in a stored entry: the names still read, the content check fails.
    let song: Vec<u8> = (0..5000u32).map(|i| (i % 256) as u8).collect();
    write(&s.path("p.dawsuhs"), &[("map/audio.mp3", &song), ("dawsuhs.json", b"{}")]).unwrap();
    let mut bytes = std::fs::read(s.path("p.dawsuhs")).unwrap();
    bytes[2000] ^= 0xff;
    std::fs::write(s.path("flipped.dawsuhs"), &bytes).unwrap();
    let mut archive = ProjectArchive::open(&s.path("flipped.dawsuhs"), OszLimits::default()).unwrap();
    assert_eq!(refusal(archive.verify(RUN, &mut |_, _| {})), ArchiveRefusal::Damaged("map/audio.mp3".into()));
    assert_eq!(refusal(archive.unpack("map/audio.mp3", &s.path("out/audio.mp3"), RUN)), ArchiveRefusal::Damaged("map/audio.mp3".into()));
    assert!(!s.path("out/audio.mp3").exists(), "no half file is left");

    std::fs::write(s.path("cut.dawsuhs"), &bytes[..bytes.len() / 2]).unwrap();
    assert!(matches!(refusal(ProjectArchive::open(&s.path("cut.dawsuhs"), OszLimits::default())), ArchiveRefusal::NotAnArchive(_)));
    let mut archive = ProjectArchive::open(&s.path("p.dawsuhs"), OszLimits::default()).unwrap();
    assert_eq!(refusal(archive.read("data/base.json", 10)), ArchiveRefusal::Damaged("data/base.json".into()), "an entry that is not there");
}

#[test]
fn stopping_leaves_no_file_and_an_existing_file_is_never_written_over() {
    let s = Scratch::new("archive-stop");
    std::fs::write(s.path("song.mp3"), vec![1; 300_000]).unwrap();
    let mut w = ArchiveWriter::create(&s.path("p.dawsuhs"), OszLimits::default()).unwrap();
    assert_eq!(refusal(w.add_file("map/song.mp3", &s.path("song.mp3"), &|| true)), ArchiveRefusal::Cancelled);
    drop(w);
    assert!(!s.path("p.dawsuhs").exists());

    std::fs::write(s.path("there.dawsuhs"), b"mine").unwrap();
    assert!(matches!(ArchiveWriter::create(&s.path("there.dawsuhs"), OszLimits::default()), Err(ArchiveError::Io(_))));
    assert_eq!(std::fs::read(s.path("there.dawsuhs")).unwrap(), b"mine");

    write(&s.path("ok.dawsuhs"), &[("map/a.osu", b"new")]).unwrap();
    std::fs::write(s.path("a.osu"), b"mine").unwrap();
    let mut archive = ProjectArchive::open(&s.path("ok.dawsuhs"), OszLimits::default()).unwrap();
    assert!(matches!(archive.unpack("map/a.osu", &s.path("a.osu"), RUN), Err(ArchiveError::Io(_))));
    assert_eq!(std::fs::read(s.path("a.osu")).unwrap(), b"mine");
}

#[test]
fn the_mapset_listing_leaves_out_dawsu_s_own_working_files() {
    let s = Scratch::new("archive-listing");
    std::fs::create_dir_all(s.path("map/sb")).unwrap();
    std::fs::create_dir_all(s.path("map/.dawsu-tmp")).unwrap();
    for name in ["b.osu", "a.osu", "sb/bg.png", ".dawsu-tmp/x", "clap.wav.dawsu-moving"] {
        std::fs::write(s.path("map").join(name), b"x").unwrap();
    }
    assert_eq!(mapset_files(&s.path("map")).unwrap(), ["a.osu", "b.osu", "sb/bg.png"]);
}

#[test]
fn the_mapset_tree_names_each_folder_without_files_once() {
    let s = Scratch::new("archive-empty-folders");
    for dir in ["Kicks/Deep", "Snares", "sb", ".dawsu-tmp/x", "Hats/.dawsu-tmp"] {
        std::fs::create_dir_all(s.path("map").join(dir)).unwrap();
    }
    for name in ["a.osu", "sb/bg.png"] {
        std::fs::write(s.path("map").join(name), b"x").unwrap();
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(s.path("map/Snares"), s.path("map/linked")).unwrap();
    let tree = mapset_tree(&s.path("map")).unwrap();
    assert_eq!(tree.files, ["a.osu", "sb/bg.png"]);
    assert_eq!(tree.empty_folders, ["Hats", "Kicks/Deep", "Snares"], "the parents come with the deepest one");
}

#[test]
fn empty_folder_names_are_portable_to_windows_before_unpacking() {
    let s = Scratch::new("archive-folder-windows-names");
    write(&s.path("p.dawsuhs"), &[("map/a.osu", b"x")]).unwrap();
    let archive = ProjectArchive::open(&s.path("p.dawsuhs"), Default::default()).unwrap();
    for bad in ["sub/CONIN$", "conout$.txt", "COM¹", "lpt².wav", "COM³", &"x".repeat(256)] {
        assert!(archive.check_empty_folders("map/", &[bad.to_string()]).is_err(), "{bad}");
    }
}

#[test]
fn a_list_of_empty_folders_is_checked_against_the_files() {
    let s = Scratch::new("archive-folder-list");
    write(&s.path("p.dawsuhs"), &[("map/a.osu", b"x"), ("map/Sounds/clap.wav", b"x"), ("data/base.json", b"x")]).unwrap();
    let limits = OszLimits { max_entries: 10, ..Default::default() };
    let archive = ProjectArchive::open(&s.path("p.dawsuhs"), limits).unwrap();
    let check = |folders: &[&str]| archive.check_empty_folders("map/", &folders.iter().map(|f| (*f).to_owned()).collect::<Vec<_>>());
    check(&[]).unwrap();
    check(&["Kicks/Deep", "Kicks/Low", "Sounds/New", "base.json", "\u{97f3}"]).unwrap();
    for bad in [
        "",
        "/",
        ".",
        "..",
        "../out",
        "Kicks/../../out",
        "/abs",
        "C:/abs",
        "C:",
        "\\\\server\\share",
        "a\\b",
        "a//b",
        "a/",
        "a.",
        "a ",
        "a\nb",
        "a?",
        "NUL",
        "x/com1.txt",
        // A file, something under a file, a folder that has files, and other capitals of what is there.
        "a.osu",
        "A.OSU/x",
        "Sounds",
        "sounds",
        "sounds/New",
        "SOUNDS/clap.wav",
    ] {
        assert!(matches!(refusal(check(&[bad])), ArchiveRefusal::UnsafeName(_)), "{bad:?}");
    }
    for (one, two) in [("Kicks", "Kicks"), ("Kicks", "kicks"), ("Kicks/A", "kicks/B"), ("Kicks", "Kicks/Deep"), ("Kicks/Deep", "Kicks")] {
        assert!(matches!(refusal(check(&[one, two])), ArchiveRefusal::UnsafeName(_)), "{one} and {two}");
    }
    // Three entries are there already, so seven folders fit: each one on the way counts.
    check(&["1/2/3/4/5/6/7"]).unwrap();
    assert_eq!(refusal(check(&["1/2/3/4/5/6/7/8"])), ArchiveRefusal::TooManyEntries);
    assert_eq!(refusal(check(&["1", "2", "3", "4", "5", "6", "7", "8"])), ArchiveRefusal::TooManyEntries);
    assert!(matches!(refusal(check(&["x/".repeat(5000).trim_end_matches('/')])), ArchiveRefusal::UnsafeName(_)), "longer than any system takes");
}

use super::{tests::Temp, *};
use crate::{Session, map_copy::save_as_osu_named};
use dawsu_osu_format::OsuFile;

const SONG: &[u8] = include_bytes!("../../../../tests/fixtures/audio-oracle/xing-tagged.mp3");

#[test]
fn difficulty_validation_preserves_unicode_and_rejects_injection() {
    for name in ["", " \t ", "  夜の曲  ", &"曲".repeat(96)] {
        Session::validate_difficulty(name).unwrap();
    }
    for name in [
        ".",
        "..",
        "a/b",
        "a\\b",
        "a//b",
        "a:b",
        "a<b",
        "a>b",
        "a|b",
        "a?b",
        "a*b",
        "a\"b",
        "Easy\nBeatmapID:1",
        "Easy\r",
        "\tEasy",
        "a\0b",
        "a\u{2028}b",
        "a\u{2029}b",
        "a\u{202e}b",
        "a\u{2066}b",
        "a\u{200f}b",
        "a\u{061c}b",
        &"曲".repeat(97),
    ] {
        assert!(Session::validate_difficulty(name).is_err(), "{name:?}");
    }
}

#[test]
fn named_local_copies_reread_and_protect_original_and_sibling_versions() {
    let dir = Temp::new();
    let song = dir.put("song.mp3", SONG);
    let bare = load(&song, &|| false).unwrap();
    let lines = [Line::new(0., 500., 4)];
    let original = song.with_extension("osu");
    save_as_osu_named(&bare, &lines, 0., "Artist", "Title", "  夜 É  ", &original).unwrap();
    let bytes = fs::read(&original).unwrap();
    let map = load(&original, &|| false).unwrap();
    assert_eq!(OsuFile::read(bytes.clone()).file.value("Metadata", "Version").as_deref(), Some("夜 É"));
    let target = song.with_file_name("copy.osu");
    let save = |name| save_as_osu_named(&map, &lines, 0., "", "", name, &target);
    assert!(save(" 夜 é ").unwrap_err().contains("already"));
    assert!(save("Bad//name").is_err());
    assert!(!target.exists());
    save("高難度").unwrap();
    let copy = OsuFile::read(fs::read(&target).unwrap()).file;
    assert_eq!(copy.value("Metadata", "Version").as_deref(), Some("高難度"));
    assert_eq!(copy.value("Metadata", "Artist").as_deref(), Some("Artist"));
    assert_eq!(fs::read(&original).unwrap(), bytes);
    let next = song.with_file_name("next.osu");
    assert!(save_as_osu_named(&map, &lines, 0., "", "", "高難度", &next).unwrap_err().contains("already"));
    assert!(!next.exists());
    save_as_osu_named(&map, &lines, 0., "", "", "  ", &next).unwrap();
    assert_eq!(OsuFile::read(fs::read(next).unwrap()).file.value("Metadata", "Version").as_deref(), Some("夜 É (Timing)"));
}

#[test]
fn blank_local_name_keeps_automatic_number_and_bytes() {
    let save = |name: Option<&str>| {
        let dir = Temp::new();
        let song = dir.put("song.mp3", SONG);
        let source = load(&song, &|| false).unwrap();
        let target = song.with_file_name("copy [Timing 3].osu");
        let lines = [Line::new(0., 500., 4)];
        match name {
            None => crate::map_copy::save_as_osu(&source, &lines, 0., "A", "B", &target),
            Some(name) => save_as_osu_named(&source, &lines, 0., "A", "B", name, &target),
        }
        .unwrap();
        fs::read(target).unwrap()
    };
    let expected = save(None);
    assert_eq!(OsuFile::read(expected.clone()).file.value("Metadata", "Version").as_deref(), Some("Timing 3"));
    assert_eq!(save(Some("")), expected);
    assert_eq!(save(Some("  ")), expected);
}

#[test]
fn archive_name_changes_only_version_bytes() {
    let dir = Temp::new();
    let out = Temp::new();
    let source = load(&dir.put("song.mp3", SONG), &|| false).unwrap();
    let lines = [Line::new(0., 500., 4)];
    let expected = String::from_utf8(new_map_bytes("audio.mp3", &lines, 0., "A", "B").unwrap()).unwrap();
    assert!(expected.contains("Version:Timing\r\n"));
    let anchor = out.put("anchor", []);
    let invalid = anchor.with_file_name("invalid.osz");
    assert!(export_new_named(&source, &lines, 0., "A", "B", "a/b", &invalid).is_err());
    assert!(!invalid.exists());
    for (name, version) in [("", "Timing"), ("   ", "Timing"), ("  難しい  ", "難しい")] {
        let path = anchor.with_file_name(format!("{}.osz", name.len()));
        export_new_named(&source, &lines, 0., "A", "B", name, &path).unwrap();
        let mut zip = zip::ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
        assert_eq!(zip.len(), 2);
        let mut bytes = Vec::new();
        zip.by_name("Timing.osu").unwrap().read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, expected.replace("Version:Timing", &format!("Version:{version}")).as_bytes());
        assert_eq!(OsuFile::read(bytes).file.value("Metadata", "Version").as_deref(), Some(version));
    }
}

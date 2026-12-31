use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn unique_temp_dir(label: &str) -> PathBuf {
    let id = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("dawsu-live-sync-proto-{label}-{}-{id}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn parses_tosu_v2_editor_object_state() {
    let payload = r#"{
            "client": "stable",
            "state": { "number": 1, "name": "edit" },
            "folders": { "songs": "C:\\osu!\\Songs" },
            "directPath": { "beatmapFile": "12345 Artist - Song\\Artist - Song (Mapper) [Insane].osu" },
            "beatmap": {
                "artist": "Camellia",
                "title": "Exit This Earth's Atomosphere",
                "version": "Insane",
                "time": { "live": 42150.5 }
            }
        }"#;
    let snap = parse_v2_json(payload).unwrap();
    assert_eq!(snap.client, TosuClientKind::Stable);
    assert!(snap.in_editor);
    assert_eq!(snap.state_number, Some(1));
    assert_eq!(snap.state_name.as_deref(), Some("edit"));
    assert_eq!(snap.songs_folder.as_deref(), Some(r"C:\osu!\Songs"));
    assert_eq!(snap.beatmap_file.as_deref(), Some(r"12345 Artist - Song\Artist - Song (Mapper) [Insane].osu"));
    assert_eq!(snap.live_time_ms, Some(42150.5));
    assert_eq!(snap.display_name(), "Camellia - Exit This Earth's Atomosphere [Insane]");
}

#[test]
fn parses_tosu_v2_integer_state_and_lazer_rejection() {
    let int_state = r#"{ "client": "stable", "state": 1, "beatmap": { "time": { "live": 1000 } } }"#;
    let snap = parse_v2_json(int_state).unwrap();
    assert_eq!(snap.client, TosuClientKind::Stable);
    assert!(snap.in_editor);
    assert_eq!(snap.state_number, Some(1));

    let menu_state = r#"{ "client": "stable", "state": { "number": 5, "name": "selectPlay" } }"#;
    let snap_menu = parse_v2_json(menu_state).unwrap();
    assert!(!snap_menu.in_editor);

    let lazer_state = r#"{ "client": "lazer", "state": { "number": 1, "name": "edit" } }"#;
    let snap_lazer = parse_v2_json(lazer_state).unwrap();
    assert_eq!(snap_lazer.client, TosuClientKind::Lazer);
    assert!(snap_lazer.in_editor);
}

#[test]
fn parses_precise_json_including_negative_lead_in() {
    assert_eq!(parse_precise_json(r#"{"currentTime": 12345.25}"#).unwrap(), 12345.25);
    assert_eq!(parse_precise_json(r#"{"currentTime": -1500}"#).unwrap(), -1500.0);
    assert!(matches!(parse_precise_json(r#"{"other": 1}"#), Err(ProtocolError::MissingField("currentTime"))));
}

#[test]
fn validates_songs_containment_and_rejects_traversal() {
    let root = unique_temp_dir("containment");
    let songs = root.join("Songs");
    let mapset = songs.join("100 Test Song");
    std::fs::create_dir_all(&mapset).unwrap();

    let inside_osu = mapset.join("diff.osu");
    let inside_txt = mapset.join("notes.txt");
    let outside_osu = root.join("escape.osu");
    std::fs::write(&inside_osu, b"osu file format v14\n").unwrap();
    std::fs::write(&inside_txt, b"hello\n").unwrap();
    std::fs::write(&outside_osu, b"osu file format v14\n").unwrap();

    // Valid relative and absolute paths inside Songs/ are accepted.
    let rel_ok = validate_songs_beatmap_path(&songs, r"100 Test Song\diff.osu");
    assert!(rel_ok.is_some());
    let abs_ok = validate_songs_beatmap_path(&songs, &inside_osu.to_string_lossy());
    assert_eq!(rel_ok, abs_ok);
    assert_eq!(validate_songs_beatmap_path(&songs, "100 Test Song/diff.osu"), abs_ok);

    // Traversal outside Songs/, absolute outside Songs/, and non-.osu files are rejected.
    assert!(validate_songs_beatmap_path(&songs, r"..\escape.osu").is_none());
    assert!(validate_songs_beatmap_path(&songs, "../escape.osu").is_none());
    assert!(validate_songs_beatmap_path(&songs, &outside_osu.to_string_lossy()).is_none());
    assert!(validate_songs_beatmap_path(&songs, r"100 Test Song\notes.txt").is_none());
    assert!(validate_songs_beatmap_path(&songs, "100 Test Song/diff.osu\0.wav").is_none());

    let _ = std::fs::remove_dir_all(&root);
}

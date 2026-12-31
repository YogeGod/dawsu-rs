use super::*;
use dawsu_test_support::Scratch;

#[test]
fn legacy_path_key_is_pinned_for_canonical_drive_unc_and_plain_paths() {
    // Session file names hash this key: it must never change for paths canonicalize gives.
    for (raw, expected) in [
        (r"\\?\E:\Maps\Song\Hard.osu", r"e:\maps\song\hard.osu"),
        (r"\\?\UNC\Server\Share\Song\Hard.osu", r"\\server\share\song\hard.osu"),
        (r"E:\Maps\Song\Hard.osu", r"e:\maps\song\hard.osu"),
        (r"\\Server\Share\Hard.osu", r"\\server\share\hard.osu"),
        ("/home/user/Songs/Hard.osu", "/home/user/songs/hard.osu"),
    ] {
        assert_eq!(legacy_path_key(Path::new(raw)), expected, "{raw}");
    }
}

#[test]
fn legacy_session_is_read_then_saved_separately() {
    let scratch = Scratch::new("legacy-project");
    let legacy_root = scratch.path("legacy");
    let project_root = scratch.path("current");
    let map = Path::new(r"\\?\E:\Maps\Song\Hard.osu");
    let expected_key = r"e:\maps\song\hard.osu";
    let hash = sha256_hex(expected_key.as_bytes());
    let legacy = legacy_root.join(format!("Hard-{}.json", hash[..12].to_uppercase()));
    fs::create_dir(&legacy_root).unwrap();
    let contents = br#"{"Version":3,"LocatorLeft":21,"LocatorRight":400,"SongOffset":-3.5,"Cycle":true,"Unanchored":[{"Lane":"Skin|soft-hitclap","Time":250}],"LaneOrder":["BeatmapFile|soft-hitclap2.wav","Skin|normal-hitnormal"],"CollapsedFamilies":["Soft:hitclap"],"HiddenLanes":["BeatmapFile|replacement.wav"],"LaneSlots":{"BeatmapFile|replacement.wav":"BeatmapFile|soft-hitclap2.wav"},"HsMode":{"Enabled":true},"TimeSignatures":[{"Bar":2,"Numerator":7,"Denominator":8}]}"#;
    fs::write(&legacy, contents).unwrap();
    let mut project = Project::load(&project_root, Some(&legacy_root), map).unwrap();
    assert_eq!(project.settings.song_offset, -3.5);
    assert_eq!(project.settings.hs_mode, Some(true));
    assert_eq!(project.settings.time_signatures.as_deref(), Some(&[super::super::EditorTimeSignature { bar: 2, numerator: 7, denominator: 8 }][..]));
    let layout = project.settings.lane_layout.as_ref().unwrap();
    assert_eq!(layout.folder_order, ["soft", "normal", "drum"]);
    assert!(layout.collapsed_families.contains("soft-hitclap"));
    assert_eq!(project.settings.hidden_lanes.as_ref().unwrap(), &BTreeSet::from(["BeatmapFile|replacement.wav".to_owned()]));
    assert_eq!(project.settings.lane_slots.as_ref().unwrap().get("BeatmapFile|replacement.wav").unwrap(), "BeatmapFile|soft-hitclap2.wav",);
    assert_eq!(project.settings.locator_left, 21.0);
    assert_eq!(project.settings.locator_right, Some(400.0));
    assert!(project.settings.cycle);
    let settings = SessionSettings { song_offset: 9.5, ..project.settings.clone() };
    project.save(settings.clone()).unwrap();
    assert_eq!(fs::read(legacy).unwrap(), contents);
    let expected = SessionSettings { song_offset_v2: Some(true), song_offset_v3: Some(true), ..settings };
    assert_eq!(Project::load(&project_root, Some(&legacy_root), map).unwrap().settings, expected);
}

#[test]
fn legacy_hs_ownership_requires_the_exact_digest_and_valid_circle_ordinals() {
    use dawsu_osu_format::OsuFile;
    let bytes = b"osu file format v14\n[HitObjects]\n256,192,1000,1,8,0:0:0:0:\n256,192,1000,1,0,0:0:0:67:voice.wav\n128,192,2000,1,0,0:0:0:0:\n";
    let file = OsuFile::read(bytes.to_vec()).file;
    let legacy: LegacyHsMode = serde_json::from_value(serde_json::json!({
        "Enabled": true, "FileHash": sha256_hex(bytes).to_uppercase(),
        "Moments": [
            {"ObjectIndex":0,"Node":0,"Owned":false},
            {"ObjectIndex":1,"Node":0,"Owned":true},
            {"ObjectIndex":2,"Node":1,"Owned":true},
            {"ObjectIndex":-1,"Node":0,"Owned":true}
        ]
    }))
    .unwrap();
    let ownership = legacy.ownership().unwrap();
    let objects = file.hit_objects();
    assert_eq!(ownership.verified_lines(&file), BTreeSet::from([objects[1].line()]));
    let mut mismatch = bytes.to_vec();
    mismatch.extend_from_slice(b"// same objects, different exact bytes\n");
    let changed = OsuFile::read(mismatch).file;
    assert!(ownership.verified_lines(&changed).is_empty());

    for ordinal in [2, 3] {
        let invalid = HsCircleOwnership { map_digest: sha256_hex(bytes), object_ordinals: vec![1, ordinal], times: None };
        assert!(invalid.verified_lines(&file).is_empty());
    }
}

#[test]
fn a_project_file_without_left_out_moments_loads_and_the_record_round_trips() {
    let scratch = Scratch::new("project-left-out");
    let map = scratch.path("map.osu");
    let path = scratch.dir().join(format!("{}.json", path_digest(&map)));
    // A project an older build wrote has no `unwritten` field.
    fs::write(&path, br#"{"version":1,"settings":{"song_offset":3.0,"unanchored":null}}"#).unwrap();
    let mut project = Project::load(scratch.dir(), None, &map).unwrap();
    assert_eq!(project.settings.song_offset, 3.0);
    assert!(project.settings.unwritten.is_none());
    project.save(SessionSettings { song_offset: 4.0, ..project.settings.clone() }).unwrap();
    assert!(!String::from_utf8_lossy(&fs::read(&path).unwrap()).contains("unwritten"), "no record, no field");
    let unwritten: super::super::unwritten::Unwritten = serde_json::from_value(serde_json::json!({
        "current": {"map_digest": "abc", "moments": [{"object": 1, "node": 1, "time_bits": 0, "default_volume": 80,
            "hits": [{"lane": "Skin|soft-hitclap", "volume": 80}, {"lane": "Skin|drum-hitclap", "volume": 80}]}]},
        "pending": null, "before": null,
    }))
    .unwrap();
    project.save(SessionSettings { unwritten: Some(unwritten.clone()), ..project.settings.clone() }).unwrap();
    let reloaded = Project::load(scratch.dir(), None, &map).unwrap();
    assert_eq!(reloaded.settings.unwritten, Some(unwritten));
    let file: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(file["version"], 1);
}

#[test]
fn a_saved_session_names_its_map_and_an_old_one_still_loads() {
    let scratch = Scratch::new("project-map");
    let map = scratch.path("mäp [Hard].osu");
    fs::write(&map, b"osu file format v14\n").unwrap();
    let map = map.canonicalize().unwrap();
    let path = scratch.dir().join(format!("{}.json", path_digest(&map)));
    fs::write(&path, br#"{"version":1,"settings":{"song_offset":3.0,"unanchored":null}}"#).unwrap();
    assert_eq!(Project::map_of(&path), None, "a session of an older dawsu!");
    let mut project = Project::load(scratch.dir(), None, &map).unwrap();
    assert_eq!(project.settings.song_offset, 3.0);
    project.save(SessionSettings { song_offset: 4.0, ..project.settings.clone() }).unwrap();
    let bytes = fs::read(&path).unwrap();
    let file: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(file["map"].as_str(), map.to_str(), "exactly as Document::path has it");
    assert_eq!(file["version"], 1);
    assert_eq!(Project::map_of(&path), Some(map.clone()));
    assert_eq!(Project::load(scratch.dir(), None, &map).unwrap().settings.song_offset, 4.0);
    assert!(!String::from_utf8(encode(&project.settings).unwrap()).unwrap().contains("\"map\""), "a project file gets no path");

    // The session of another map, copied to a new name, does not say whose it is.
    let other = scratch.dir().join(format!("{}.json", path_digest(&scratch.path("other.osu"))));
    fs::write(&other, &bytes).unwrap();
    assert_eq!(Project::map_of(&other), None);
    assert_eq!(Project::map_of(&scratch.path("none.json")), None);
}

#[test]
fn a_session_file_that_vanished_is_made_again_by_the_next_save() {
    let scratch = Scratch::new("project-vanished");
    let map = scratch.path("map.osu");
    let mut project = Project::load(scratch.dir(), None, &map).unwrap();
    project.save(SessionSettings { song_offset: 5.0, ..SessionSettings::default() }).unwrap();
    fs::remove_file(project.path()).unwrap();
    project.check_current().expect("Save hitsounds goes on, too");
    project.save(SessionSettings { song_offset: 6.0, ..project.settings.clone() }).unwrap();
    assert_eq!(Project::load(scratch.dir(), None, &map).unwrap().settings.song_offset, 6.0);
    project.save(SessionSettings { song_offset: 7.0, ..project.settings.clone() }).unwrap();
    assert_eq!(Project::load(scratch.dir(), None, &map).unwrap().settings.song_offset, 7.0);
}

#[test]
fn a_session_file_that_vanished_is_made_again_when_nothing_changed() {
    let scratch = Scratch::new("project-vanished-unchanged");
    let map = scratch.path("map.osu");
    let mut project = Project::load(scratch.dir(), None, &map).unwrap();
    project.save(SessionSettings { song_offset: 5.0, ..SessionSettings::default() }).unwrap();
    fs::remove_file(project.path()).unwrap();
    project.save(project.settings.clone()).unwrap();
    assert!(project.path().exists(), "the session file is back");
    assert_eq!(Project::load(scratch.dir(), None, &map).unwrap().settings.song_offset, 5.0);
}

#[test]
fn stale_sessions_cannot_overwrite_current_settings() {
    let scratch = Scratch::new("project-conflict");
    let map = scratch.path("map.osu");
    let mut first = Project::load(scratch.dir(), None, &map).unwrap();
    let mut stale_create = Project::load(scratch.dir(), None, &map).unwrap();
    first.save(SessionSettings { song_offset: 5.0, ..SessionSettings::default() }).unwrap();
    assert!(stale_create.save(SessionSettings { song_offset: 10.0, ..SessionSettings::default() }).is_err());
    let mut stale_update = Project::load(scratch.dir(), None, &map).unwrap();
    first.save(SessionSettings { song_offset: 15.0, ..SessionSettings::default() }).unwrap();
    assert!(stale_update.save(SessionSettings { song_offset: -5.0, ..SessionSettings::default() }).is_err());
    assert_eq!(Project::load(scratch.dir(), None, &map).unwrap().settings.song_offset, 15.0);
}

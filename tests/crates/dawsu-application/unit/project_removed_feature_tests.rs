use super::SessionSettings;

/// Projects saved before drum hit detection and the node graph were removed still load.
#[test]
fn an_old_session_loses_only_what_dawsu_no_longer_knows() {
    let settings: SessionSettings = serde_json::from_str(
        r#"{"song_offset":-3.5,"drum_lanes":{"kick":"Skin|normal-hitnormal","snare":"Skin|normal-hitclap"},"node_graph_bindings":{"out1":"Skin|normal-hitclap"},"drum_stem_path":"stems/drums.ogg","drum_vst":{"plugin_path":"C:/VST3/Kit.vst3","enabled":true},"drum_map_json":"{\"rows\":[]}"}"#,
    )
    .unwrap();
    assert_eq!(settings.song_offset, -3.5);
    assert_eq!(settings.drum_stem_path.as_deref(), Some("stems/drums.ogg"));
    let saved = serde_json::to_value(&settings).unwrap();
    assert!(saved.get("drum_lanes").is_none() && saved.get("node_graph_bindings").is_none());
    assert_eq!(saved["drum_vst"]["plugin_path"], "C:/VST3/Kit.vst3");
    assert_eq!(saved["drum_map_json"], r#"{"rows":[]}"#);
    assert_eq!(saved["drum_stem_path"], "stems/drums.ogg");

    let old: crate::project::SessionSettings = serde_json::from_str(r#"{"song_offset":0,"zoom":0.3}"#).unwrap();
    assert!(old.sound_sets.is_none());
    let json = serde_json::to_value(crate::project::SessionSettings::default()).unwrap();
    assert!(json.get("sound_sets").is_none(), "no field is written without links");

    // Lane names and the lane order survive, entries that name no lane do not.
    let mut layout: super::LaneLayout = serde_json::from_value(serde_json::json!({
        "lane_names": {"Skin|normal-hitclap": "  Snare  ", "not a lane": "Invalid"},
        "lane_order": ["Skin|normal-hitclap", "Skin|normal-hitnormal", "Skin|normal-hitclap", "bad"]
    }))
    .unwrap();
    layout.normalise();
    let result = serde_json::to_value(layout).unwrap();
    assert_eq!(result["lane_names"], serde_json::json!({"Skin|normal-hitclap": "Snare"}));
    assert_eq!(result["lane_order"], serde_json::json!(["Skin|normal-hitclap", "Skin|normal-hitnormal"]));
}

#[test]
fn the_old_22_ms_song_offset_moves_once_and_a_chosen_one_stays() {
    let scratch = dawsu_test_support::Scratch::new("offset-migration");
    let map_legacy = scratch.path("Legacy.osu");
    let path_legacy = scratch.path(&format!("{}.json", super::path_digest(&map_legacy)));
    std::fs::write(&path_legacy, br#"{"version":1,"settings":{"song_offset":-22.0,"unanchored":null}}"#).unwrap();
    let mut loaded = super::Project::load(scratch.dir(), None, &map_legacy).unwrap();
    assert_eq!(loaded.settings.song_offset, crate::DEFAULT_SONG_OFFSET_MS, "the old -22 ms default becomes the current one");
    assert_eq!(loaded.settings.song_offset_v2, Some(true));

    // Intentionally setting -22 ms afterwards persists across reloads.
    loaded.save(SessionSettings { song_offset: -22.0, ..loaded.settings.clone() }).unwrap();
    let reloaded = super::Project::load(scratch.dir(), None, &map_legacy).unwrap();
    assert_eq!(reloaded.settings.song_offset, -22.0, "intentional -22 ms after migration is preserved");

    // Old project with a custom non-default offset keeps its custom offset.
    let map_custom = scratch.path("Custom.osu");
    let path_custom = scratch.path(&format!("{}.json", super::path_digest(&map_custom)));
    std::fs::write(&path_custom, br#"{"version":1,"settings":{"song_offset":-3.5,"unanchored":null}}"#).unwrap();
    let custom = super::Project::load(scratch.dir(), None, &map_custom).unwrap();
    assert_eq!(custom.settings.song_offset, -3.5);

    let map = scratch.path("Hard.osu");
    let path = scratch.path(&format!("{}.json", super::path_digest(&map)));
    std::fs::write(&path, br#"{"version":1,"settings":{"song_offset":-3.5,"unanchored":null}}"#).unwrap();
    let mut project = super::Project::load(scratch.dir(), None, &map).unwrap();
    project.save(SessionSettings { song_offset: -22.0, ..project.settings.clone() }).unwrap();

    // An older build keeps the offset but drops the field it does not know.
    let mut json: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    json["settings"].as_object_mut().unwrap().remove("song_offset_v2");
    std::fs::write(&path, serde_json::to_vec_pretty(&json).unwrap()).unwrap();

    let reloaded = super::Project::load(scratch.dir(), None, &map).unwrap();
    assert_eq!(reloaded.settings.song_offset, -22.0, "a -22 ms chosen in this build is not migrated again");
}

#[test]
fn the_retired_0_ms_offset_moves_once_and_a_0_ms_chosen_later_stays() {
    let scratch = dawsu_test_support::Scratch::new("offset-migration-zero");
    let map = scratch.path("Hard.osu");
    let path = scratch.path(&format!("{}.json", super::path_digest(&map)));
    let load = || super::Project::load(scratch.dir(), None, &map).unwrap();
    // Saved by 2.4.0: the field and its marker are there.
    std::fs::write(path.with_extension("offset-v2"), b"").unwrap();
    for (saved, opened) in [("0.0", -25.0), ("-23.0", -23.0), ("-22.0", -22.0), ("-3.5", -3.5)] {
        std::fs::write(&path, format!(r#"{{"version":1,"settings":{{"song_offset":{saved},"song_offset_v2":true,"unanchored":null}}}}"#)).unwrap();
        assert_eq!(load().settings.song_offset, opened, "{saved}");
    }
    let mut project = load();
    project.save(SessionSettings { song_offset: 0.0, ..project.settings.clone() }).unwrap();
    assert_eq!(load().settings.song_offset, 0.0, "a later choice");

    let mut json: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    json["settings"].as_object_mut().unwrap().remove("song_offset_v3");
    std::fs::write(&path, serde_json::to_vec_pretty(&json).unwrap()).unwrap();
    assert_eq!(load().settings.song_offset, 0.0, "also after a save by an older build");
}

#[test]
fn the_old_22_ms_song_offset_of_a_csharp_session_moves_too() {
    let scratch = dawsu_test_support::Scratch::new("offset-migration-legacy");
    let legacy_root = scratch.path("legacy");
    let project_root = scratch.path("current");
    let map = std::path::Path::new(r"\\?\E:\Maps\Song\Hard.osu");
    let hash = super::sha256_hex(r"e:\maps\song\hard.osu".as_bytes());
    std::fs::create_dir(&legacy_root).unwrap();
    std::fs::write(legacy_root.join(format!("Hard-{}.json", hash[..12].to_uppercase())), br#"{"Version":3,"SongOffset":-22}"#).unwrap();
    let mut project = super::Project::load(&project_root, Some(&legacy_root), map).unwrap();
    assert_eq!(project.settings.song_offset, crate::DEFAULT_SONG_OFFSET_MS, "also in a legacy sidecar");

    // Its first save writes the migrated offset, so the next open does not read -22 as a choice.
    project.save(SessionSettings { cycle: true, ..project.settings.clone() }).unwrap();
    assert_eq!(super::Project::load(&project_root, Some(&legacy_root), map).unwrap().settings.song_offset, crate::DEFAULT_SONG_OFFSET_MS);

    // The marker vouches only for the project file beside it; with that file gone, the legacy
    // sidecar's -22 ms is still the retired default.
    let project_root = scratch.path("orphan-marker");
    std::fs::create_dir(&project_root).unwrap();
    std::fs::write(project_root.join(format!("{}.offset-v2", super::path_digest(map))), b"").unwrap();
    let project = super::Project::load(&project_root, Some(&legacy_root), map).unwrap();
    assert_eq!(project.settings.song_offset, crate::DEFAULT_SONG_OFFSET_MS);
}

//! Undo steps, messages and Revert that match what really happened.

use super::*;

#[test]
fn a_late_capture_in_keysounds_says_notes() {
    let scratch = Scratch::new("capture-says-notes");
    let (mut app, _) = open_text(&scratch, "a.osu", &sample_osu("Hard", &["256,192,1000,1,0,0:0:0:0:"]));
    app.keysounds_action(&serde_json::json!({ "kind": "add_track", "name": "Lead" })).unwrap();
    app.set_keysounds_playback(true);
    for pitch in 60..65 {
        let note = dawsu_audio_instruments::MidiInputEvent::NoteOn { channel: 0, pitch, velocity: 100 };
        app.keysound.midi_recorder.record_retrospective_event(500.0 + f64::from(pitch), note);
    }
    let captured = app.capture_retrospective(None, None).unwrap();
    assert_eq!((captured.committed_hits, captured.committed_keysounds), (0, 5));
    assert_eq!(app.status(), "Captured 5 notes. Press Ctrl+Z to undo.");
}

#[test]
fn an_import_of_21_maps_says_that_recent_keeps_20() {
    let scratch = Scratch::new("import-21-maps");
    let mut paths: Vec<_> = (0..21).map(|n| scratch.path(&format!("{n}.osu"))).collect();
    for path in &paths {
        std::fs::write(path, sample_osu("Hard", &["256,192,1000,1,0,0:0:0:0:"])).unwrap();
    }
    std::fs::create_dir(scratch.path("folder")).unwrap();
    paths.push(scratch.path("folder").join("..").join("0.osu")); // The first one again.
    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.request_open_many(paths);
    wait(&mut app);
    assert!(app.error().is_none(), "{:?}", app.error());
    assert_eq!(app.preferences().recent.len(), 20);
    assert_eq!(app.status(), "Imported 21 maps. Recent keeps 20 of them.");
}

#[test]
fn per_note_volumes_come_back_after_default_hitsounding_and_a_restart() {
    let scratch = Scratch::new("default-mode-restart");
    let mut app = Application::headless_persistent(scratch.path("data"));
    assert!(!app.preferences().volume_lane_line_mode);
    app.set_default_hitsound_mode(true);
    drop(app);

    let mut app = Application::headless_persistent(scratch.path("data"));
    assert!(app.default_hitsound_mode() && app.preferences().volume_lane_line_mode, "the mode shows Line");
    app.set_default_hitsound_mode(false);
    assert!(!app.preferences().volume_lane_line_mode, "the mapper's own choice is Per note");
}

#[cfg(windows)]
#[test]
fn a_drum_map_that_could_not_be_deleted_stays_in_the_list() {
    use std::os::windows::fs::OpenOptionsExt;
    let scratch = Scratch::new("drum-map-held");
    let mut library = crate::drum_library::DrumMapLibrary::default();
    let map = library.create_new(scratch.dir(), &Default::default()).unwrap();
    let file = scratch.path("drum-maps").join(format!("{}.dawsudrum", map.id));
    let _holder = std::fs::OpenOptions::new().read(true).share_mode(1).open(&file).unwrap();
    let error = library.remove(scratch.dir(), &map.id).unwrap_err();
    assert!(error.starts_with("Removing drum map: "), "{error}");
    assert!(file.exists() && library.contains_id(&map.id), "the file is still there, so the map is too");
}

#[test]
fn a_project_save_of_only_keysounds_says_saved_once() {
    let scratch = Scratch::new("project-keysounds-status");
    let folder = scratch.path("mapset");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("a.osu"), SLIDER_MAP).unwrap();
    let settle = |app: &mut Application| {
        poll_until(app, "the project", |app| !app.is_mapset_busy() && !app.is_song_loading());
        assert!(app.error().is_none(), "{:?}", app.error());
    };
    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.request_open(folder.join("a.osu"));
    settle(&mut app);
    app.save_project_as(scratch.path("Thrash.dawsuhs"));
    settle(&mut app);
    for name in ["Lead", "Bass"] {
        app.keysounds_action(&serde_json::json!({ "kind": "add_track", "name": name })).unwrap();
        assert!(app.has_dirty_keysounds() && !app.has_dirty_beatmap());
        app.save();
        settle(&mut app);
        assert!(!app.has_dirty_keysounds());
        assert_eq!(app.status(), "Saved Thrash.dawsuhs.", "after {name}");
    }
}

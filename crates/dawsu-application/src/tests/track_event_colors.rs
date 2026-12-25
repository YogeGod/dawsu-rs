use super::*;
use crate::view::snapshot_scene;
use dawsu_editor_composer::HitKey;

const COLOR_MAP: &[u8] = b"\
osu file format v14\r\n\r\n\
[General]\r\nAudioFilename: audio.mp3\r\nSampleSet: Normal\r\nMode: 0\r\n\r\n\
[Metadata]\r\nTitle:Colors\r\nArtist:dawsu!\r\nCreator:Tests\r\nVersion:Hard\r\n\r\n\
[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n\
[TimingPoints]\r\n0,500,4,1,0,80,1,0\r\n\r\n\
[HitObjects]\r\n\
256,192,1000,1,8,1:1:0:80:Custom_Kick.wav\r\n\
256,192,1500,1,2,1:1:0:80:\r\n\
256,192,2000,1,8,1:1:0:80:\r\n";

fn open_color_fixture(name: &str) -> (Scratch, Application, PathBuf) {
    let scratch = Scratch::new(name);
    let folder = scratch.path("mapset");
    std::fs::create_dir_all(&folder).unwrap();
    wav(&folder.join("Custom_Kick.wav"), 1200);
    let map = folder.join("dawsu! - Colors (Tests) [Hard].osu");
    std::fs::write(&map, COLOR_MAP).unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, map.clone());
    (scratch, app, map)
}

#[test]
fn track_color_projects_uppercase_custom_sample_undoes_and_persists_without_dirtying_osu() {
    let (_scratch, mut app, map) = open_color_fixture("track-color-roundtrip");
    let snap = snapshot_scene(&app, true).unwrap();
    let custom_lane = snap.lanes.iter().find(|l| l.colour_key.contains("Custom_Kick.wav")).expect("uppercase custom sample lane present");
    let key = custom_lane.colour_key.clone();

    assert!(!app.is_dirty());
    assert!(app.set_lanes_color(std::slice::from_ref(&key), Some("#E04545")).unwrap());
    assert!(!app.is_dirty(), "track color must use affects_save=false");

    let snap2 = snapshot_scene(&app, true).unwrap();
    assert_eq!(
        snap2.lane_layout.as_ref().and_then(|l| l.lane_colour(&key)),
        Some("#e04545"),
        "exact-cased uppercase custom sample key must resolve in SceneLaneLayout"
    );

    // Undo and Redo restore track color cleanly without marking .osu dirty.
    app.command("undo");
    let snap_undo = snapshot_scene(&app, true).unwrap();
    assert_eq!(snap_undo.lane_layout.as_ref().and_then(|l| l.lane_colour(&key)), None);
    assert!(!app.is_dirty());

    app.command("redo");
    let snap_redo = snapshot_scene(&app, true).unwrap();
    assert_eq!(snap_redo.lane_layout.as_ref().and_then(|l| l.lane_colour(&key)), Some("#e04545"));

    // Reopen without Ctrl+S -> persisted SessionSettings restores exact-cased track color.
    let reopened = reopen(&app, &map);
    let snap_reopen = snapshot_scene(&reopened, true).unwrap();
    assert_eq!(snap_reopen.lane_layout.as_ref().and_then(|l| l.lane_colour(&key)), Some("#e04545"));

    // Invalid hex rejected cleanly.
    assert!(app.set_lanes_color(std::slice::from_ref(&key), Some("not-hex")).is_err());
}

#[test]
fn event_color_override_survives_track_change_transforms_undo_and_reopen() {
    let (_scratch, mut app, map) = open_color_fixture("event-color-roundtrip");
    let clap = skin(SampleSet::Normal, Hitsound::Clap);

    // Select the hit at 2000 ms on normal-hitclap.
    let moment_idx = {
        let doc = app.doc_session.document.as_mut().unwrap();
        let idx =
            doc.composer.hitsounds().moments().iter().position(|m| (m.time().ms() - 2000.0).abs() < 1.0 && m.has_hit(&clap)).expect("clap hit at 2000 ms");
        doc.composer.selected.replace([HitKey { moment: idx, lane: clap.clone() }]);
        idx
    };

    assert!(app.set_selected_event_color(Some("#38C2B4")).unwrap());
    assert!(!app.is_dirty(), "event color override must not mark .osu dirty");
    assert_eq!(app.selected_event_color(), Some(Some([0x38, 0xc2, 0xb4])));

    // Verify SceneHitView exposes RGB color and JSON emits 5-element array ONLY for overridden hit.
    let snap = snapshot_scene(&app, true).unwrap();
    let mut saw_colored = false;
    let mut saw_uncolored = false;
    for (_, _, hits) in snap.moments.hits_by_time() {
        for h in hits {
            if h.color == Some([0x38, 0xc2, 0xb4]) {
                saw_colored = true;
            } else if h.color.is_none() {
                saw_uncolored = true;
            }
        }
    }
    assert!(saw_colored && saw_uncolored);
    let json = serde_json::to_value(&snap.moments).unwrap();
    let arr = json.as_array().unwrap();
    let has_5_elem = arr.iter().any(|m| m[3].as_array().unwrap().iter().any(|h| h.as_array().unwrap().len() == 5 && h[4] == "#38c2b4"));
    let has_plain = arr.iter().any(|m| m[3].as_array().unwrap().iter().any(|h| h.as_array().unwrap().len() <= 4));
    assert!(has_5_elem && has_plain);

    // Changing track color does NOT overwrite explicit event color override.
    let clap_key = crate::lane_layout_key(&clap);
    assert!(app.set_lanes_color(std::slice::from_ref(&clap_key), Some("#E04545")).unwrap());
    assert_eq!(app.document().unwrap().composer.hitsounds().hit_color(dawsu_hitsounding::MomentId(moment_idx), &clap), Some("#38c2b4"));

    // Reopen without Ctrl+S -> both track color and event color persist.
    let reopened = reopen(&app, &map);
    let snap_reopen = snapshot_scene(&reopened, true).unwrap();
    assert_eq!(snap_reopen.lane_layout.as_ref().and_then(|l| l.lane_colour(&clap_key)), Some("#e04545"));
    let persisted_color =
        reopened.document().unwrap().composer.hitsounds().moments().iter().find(|m| (m.time().ms() - 2000.0).abs() < 1.0).and_then(|m| m.hit_color(&clap));
    assert_eq!(persisted_color, Some("#38c2b4"));

    // Hit transforms (Copy/Paste + SampleSet change) preserve explicit event color.
    app.command("copy");
    app.seek(3000.0);
    app.command("paste");
    let pasted_color =
        app.document().unwrap().composer.hitsounds().moments().iter().find(|m| (m.time().ms() - 3000.0).abs() < 1.0).and_then(|m| m.hit_color(&clap));
    assert_eq!(pasted_color, Some("#38c2b4"), "paste must preserve event color override");

    assert!(app.doc_session.document.as_mut().unwrap().composer.set_selection_sample_set(SampleSet::Soft));
    let soft_clap = skin(SampleSet::Soft, Hitsound::Clap);
    let moved_color =
        app.document().unwrap().composer.hitsounds().moments().iter().find(|m| (m.time().ms() - 3000.0).abs() < 1.0).and_then(|m| m.hit_color(&soft_clap));
    assert_eq!(moved_color, Some("#38c2b4"), "set_selection_sample_set must preserve event color");

    // Resetting event color clears override back to track color; Undo restores it.
    assert!(app.set_selected_event_color(None).unwrap());
    assert_eq!(app.selected_event_color(), Some(None));
    app.command("undo");
    assert_eq!(app.selected_event_color(), Some(Some([0x38, 0xc2, 0xb4])));
}

#[test]
fn repeated_keysound_color_saves_signal_each_write_without_touching_the_map() {
    let (_scratch, mut app, map) = open_color_fixture("keysound-color-save-events");
    let original = std::fs::read(&map).unwrap();
    let added = app.keysounds_action(&serde_json::json!({ "kind": "add_track", "name": "Lead" })).unwrap();
    for (revision, color) in [(1, "#5ac8fa"), (2, "#e87a35")] {
        app.keysounds_action(&serde_json::json!({ "kind": "set_track_color", "trackId": added["activeTrackId"], "color": color })).unwrap();
        assert!(app.has_dirty_keysounds());
        app.save();
        assert_eq!(app.status(), "Saved Keysound project.");
        assert!(!app.has_dirty_keysounds());
        assert_eq!(app.output_save_revision(), revision);
        assert_eq!(app.beatmap_save_revision(), 0);
    }
    assert_eq!(std::fs::read(map).unwrap(), original);
}

#[test]
fn keysound_track_and_note_colors_validate_undo_and_round_trip_dawsuks() {
    let (_scratch, mut app, map) = open_color_fixture("keysound-color-roundtrip");
    let added = app.keysounds_action(&serde_json::json!({ "kind": "add_track", "name": "Lead" })).unwrap();
    let track_id = added["activeTrackId"].as_u64().unwrap();
    app.keysounds_action(&serde_json::json!({
        "kind": "add_note",
        "trackId": track_id,
        "startMs": 1000.0,
        "endMs": 1400.0,
        "pitch": 60,
        "velocity": 100
    }))
    .unwrap();

    // Malformed hex must return Err without mutating.
    assert!(
        app.keysounds_action(&serde_json::json!({
            "kind": "set_track_color",
            "trackId": track_id,
            "color": "red"
        }))
        .is_err()
    );

    // Valid track color + note color (with out-of-bounds index safely skipped).
    let res = app
        .keysounds_action(&serde_json::json!({
            "kind": "set_track_color",
            "trackId": track_id,
            "color": "#5AC8FA"
        }))
        .unwrap();
    assert_eq!(res["tracks"][0]["color"], "#5ac8fa");

    let res2 = app
        .keysounds_action(&serde_json::json!({
            "kind": "set_note_colors",
            "trackId": track_id,
            "noteIndices": [0, 999],
            "color": "#E87A35"
        }))
        .unwrap();
    assert_eq!(res2["tracks"][0]["notes"][0]["color"], "#e87a35");

    // Undo / Redo restores note color.
    let undone = app.keysounds_action(&serde_json::json!({ "kind": "undo" })).unwrap();
    assert!(undone["tracks"][0]["notes"][0]["color"].is_null());
    let redone = app.keysounds_action(&serde_json::json!({ "kind": "redo" })).unwrap();
    assert_eq!(redone["tracks"][0]["notes"][0]["color"], "#e87a35");

    // Save .dawsuks and reopen -> both colors persist.
    app.keysounds_action(&serde_json::json!({ "kind": "save_dawsuks" })).unwrap();
    let mut reopened = Application::headless_with_projects(app.shell.data_root.clone());
    open(&mut reopened, map);
    let view = reopened.keysounds_action(&serde_json::json!({ "kind": "view" })).unwrap();
    assert_eq!(view["tracks"][0]["color"], "#5ac8fa");
    assert_eq!(view["tracks"][0]["notes"][0]["color"], "#e87a35");

    // Batch add_notes (backing Keysounds Copy/Paste & Duplicate) preserves valid colors and ignores invalid ones.
    let pasted = app
        .keysounds_action(&serde_json::json!({
            "kind": "add_notes",
            "trackId": track_id,
            "notes": [
                { "startMs": 2000.0, "endMs": 2400.0, "pitch": 60, "velocity": 100, "color": "#F59E0B" },
                { "startMs": 2600.0, "endMs": 3000.0, "pitch": 62, "velocity": 90, "color": "bad" }
            ]
        }))
        .unwrap();
    assert_eq!(pasted["tracks"][0]["notes"][1]["color"], "#f59e0b");
    assert!(pasted["tracks"][0]["notes"][2]["color"].is_null());
}

#[test]
fn alternate_lane_hits_preserves_event_color_override() {
    let (_scratch, mut app, _map) = open_color_fixture("alternate-lane-color");
    let clap = skin(SampleSet::Normal, Hitsound::Clap);
    let whistle = skin(SampleSet::Normal, Hitsound::Whistle);

    {
        let doc = app.doc_session.document.as_mut().unwrap();
        let m0 = dawsu_hitsounding::MomentId(0);
        let m2 = dawsu_hitsounding::MomentId(2);
        doc.composer.apply("Color two clap hits", |hits| {
            hits.add_hit_with_volume(m0, clap.clone(), 80);
            hits.add_hit_with_volume(m2, clap.clone(), 80);
            hits.set_hit_color(m0, &clap, Some("#10b981"));
            hits.set_hit_color(m2, &clap, Some("#f59e0b"));
        });
        doc.composer.selected.replace([HitKey { moment: m0.0, lane: clap.clone() }, HitKey { moment: m2.0, lane: clap.clone() }]);
        let moved = doc.composer.alternate_lane_hits(&clap, &whistle);
        assert_eq!(moved, 1);
        assert_eq!(doc.composer.hitsounds().hit_color(m0, &clap), Some("#10b981"));
        assert_eq!(doc.composer.hitsounds().hit_color(m2, &whistle), Some("#f59e0b"));
    }
}

#[test]
fn alternate_says_which_hits_stayed_and_why_nothing_moved() {
    let (_scratch, mut app, _map) = open_color_fixture("alternate-messages");
    let clap = skin(SampleSet::Normal, Hitsound::Clap);
    let whistle = skin(SampleSet::Normal, Hitsound::Whistle);
    // Claps every 500 ms from 1000 to 3500; the whistle lane has hits at 1500 and 3500.
    let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
    for time in [1000.0, 1500.0, 2500.0, 3000.0, 3500.0] {
        composer.add(time, clap.clone(), 80, 1.0);
    }
    composer.add(3500.0, whistle.clone(), 80, 1.0);
    let row = |app: &Application, lane: &SampleIdentity| app.document().unwrap().composer.lanes.iter().position(|l| l == lane).unwrap();
    let alternate = |app: &mut Application, times: &[f64]| {
        let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
        let moments = composer.hitsounds().moments();
        let keys: Vec<HitKey> =
            times.iter().map(|time| HitKey { moment: moments.iter().position(|m| m.time().ms() == *time).unwrap(), lane: clap.clone() }).collect();
        composer.selected.replace(keys);
        let (from, to) = (row(app, &clap), row(app, &whistle));
        app.alternate_variants(from, to)
    };

    let nothing = "Nothing moved. Select two or more hits on this lane, at times where the next lane is empty.";
    assert_eq!(alternate(&mut app, &[1000.0, 1500.0]), Err(nothing.into()));
    assert_eq!(alternate(&mut app, &[1000.0, 1500.0, 2000.0, 2500.0]), Ok((1, 1)));
    assert_eq!(app.shell.status, "Alternated 1 hit from Clap to Whistle. 1 stayed: Whistle already has a hit there.");
    app.command("undo");
    assert_eq!(alternate(&mut app, &[1000.0, 1500.0, 2000.0, 2500.0, 3000.0, 3500.0]), Ok((1, 2)));
    assert_eq!(app.shell.status, "Alternated 1 hit from Clap to Whistle. 2 stayed: Whistle already has hits there.");
}

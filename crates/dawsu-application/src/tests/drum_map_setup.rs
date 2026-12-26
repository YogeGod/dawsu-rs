use super::*;
use crate::drum_view::{DrumMapAction, DrumView};
use dawsu_hitsounding::drums::DEFAULT_OSU_KIT_NAME;

const DRUM_TEST_MAP: &str = "\
osu file format v14

[General]
Mode:0

[Metadata]
Artist:Test
Title:Drums
Version:Hard

[TimingPoints]
0,500,4,1,0,100,1,0

[HitObjects]
256,192,1000,1,0,3:0:0:0:
256,192,1500,1,8,1:1:0:0:
256,192,2000,1,2,2:2:0:0:
256,192,2500,1,4,1:1:0:0:
";

fn open_drum_fixture(name: &str) -> (Scratch, PathBuf, Application) {
    let scratch = Scratch::new(name);
    let folder = scratch.path("mapset");
    std::fs::create_dir_all(&folder).unwrap();
    let map = folder.join("Test - Drums (Me) [Hard].osu");
    std::fs::write(&map, DRUM_TEST_MAP).unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, map);
    let canonical = app.document().unwrap().path.clone();
    (scratch, canonical, app)
}

#[test]
fn new_copy_edit_remove_and_reopen_persist_custom_drum_maps() {
    let (scratch, map, mut app) = open_drum_fixture("drum-setup-library");
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    drums.ensure_initialized(&mut app, &map).unwrap();

    // Create a brand-new user drum map and verify it is active in the left-pane maps list.
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::NewMap).unwrap();
    let snap = drums.build_view(&app, true).unwrap().drum_view;
    assert_eq!(snap.name, "Custom Drum Map");
    assert_eq!(snap.rows.len(), 4);
    let custom_id = snap.active_id.clone();
    assert!(snap.maps.iter().any(|m| m.id == custom_id && !m.builtin && m.active), "new map must appear active in sidebar list");

    // Edit row order, name, I-Note, O-Note, Ch, Snap, and Mute.
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::MoveRow { from_index: 0, to_index: 2 }).unwrap();
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::RenameRow { row_index: 2, name: "Sub Kick".into() }).unwrap();
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::SetInputNote { row_index: 2, note: Some(35) }).unwrap();
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::SetMidiNote { row_index: 2, midi_note: Some(36) }).unwrap();
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::SetMidiChannel { row_index: 2, channel: Some(11) }).unwrap();
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::SetSnapDivisor { row_index: 2, divisor: Some(8) }).unwrap();
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::ToggleRowMute { row_index: 2 }).unwrap();
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::AddRow).unwrap();

    // Copy active map to a second library entry.
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::CopyActiveMap).unwrap();
    let copy_snap = drums.build_view(&app, true).unwrap().drum_view;
    assert_eq!(copy_snap.name, "Custom Drum Map (Copy)");
    assert_eq!(copy_snap.rows.len(), 5);
    let copy_id = copy_snap.active_id.clone();

    // Reopen fresh Application + DrumView using the same data root and verify persistence.
    let mut reopened = Application::headless_with_projects(scratch.path("data"));
    open(&mut reopened, map.clone());
    let mut fresh_drums = DrumView::for_editor();
    fresh_drums.sync_on_document_open(&mut reopened);
    let restored = fresh_drums.build_view(&reopened, true).unwrap().drum_view;
    assert_eq!(restored.name, "Custom Drum Map (Copy)");
    assert_eq!(restored.rows.len(), 5);
    let r2 = &restored.rows[2];
    assert_eq!(r2.name, "Sub Kick");
    assert_eq!(r2.input_note, Some(35));
    assert_eq!(r2.midi_note, Some(36));
    assert_eq!(r2.midi_channel, Some(11));
    assert_eq!(r2.snap_divisor, Some(8));
    assert!(r2.muted, "persisted row mute must sync into reopened app");
    assert!(reopened.is_muted(&skin(SampleSet::Drum, Hitsound::Normal)), "mapped lane must be muted in Application after reopen");

    // Built-in presets cannot be removed; removing active custom map falls back cleanly.
    let err = fresh_drums.apply_action_and_sync(&mut reopened, &map, DrumMapAction::RemoveMap { id: format!("builtin:{DEFAULT_OSU_KIT_NAME}") }).unwrap_err();
    assert!(err.contains("cannot be removed"));

    fresh_drums.apply_action_and_sync(&mut reopened, &map, DrumMapAction::RemoveMap { id: copy_id }).unwrap();
    let after_remove = fresh_drums.build_view(&reopened, true).unwrap().drum_view;
    assert_eq!(after_remove.active_id, custom_id);
}

#[test]
fn editing_a_builtin_preset_persists_across_reopen_without_mutating_builtin() {
    let (scratch, map, mut app) = open_drum_fixture("drum-setup-builtin-edit");
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::LoadBuiltin { name: DEFAULT_OSU_KIT_NAME.into() }).unwrap();
    assert!(app.saved_drum_map().0.is_some(), "LoadBuiltin persists per-diff so sibling switches never clobber it");

    // Reorder row 0 -> 1 on the built-in kit: must promote to per-diff and persist.
    let first_before = drums.build_view(&app, true).unwrap().drum_view.rows[0].name.clone();
    let second_before = drums.build_view(&app, true).unwrap().drum_view.rows[1].name.clone();
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::MoveRow { from_index: 0, to_index: 1 }).unwrap();
    assert!(app.saved_drum_map().0.is_some());

    let mut reopened = Application::headless_with_projects(scratch.path("data"));
    open(&mut reopened, map.clone());
    let mut fresh = DrumView::for_editor();
    fresh.sync_on_document_open(&mut reopened);
    let restored = fresh.build_view(&reopened, true).unwrap().drum_view;
    assert_eq!(restored.rows[0].name, second_before);
    assert_eq!(restored.rows[1].name, first_before);
}

#[test]
fn library_skips_corrupt_files_and_exports_atomically() {
    let (scratch, map, mut app) = open_drum_fixture("drum-setup-corrupt");
    let lib_dir = scratch.path("data").join("drum-maps");
    std::fs::create_dir_all(&lib_dir).unwrap();
    // Corrupt GUID-named file + non-GUID filename must both be skipped cleanly.
    std::fs::write(lib_dir.join("11111111-2222-4333-8444-555555555555.dawsudrum"), "{not valid json").unwrap();
    std::fs::write(lib_dir.join("../escape.dawsudrum"), "ignored").ok();
    std::fs::write(lib_dir.join("not-a-guid.dawsudrum"), "{}").unwrap();

    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::NewMap).unwrap();
    let export_path = scratch.path("exported.dawsudrum");
    drums.export_active_to_path(&app, &export_path).unwrap();
    assert!(export_path.exists());
    // Overwrite export must also succeed via safe_write::replace.
    drums.export_active_to_path(&app, &export_path).unwrap();

    // The exported file of a saved map is that map again; under another name it is a new one.
    let custom = |drums: &DrumView, app: &Application| drums.build_view(app, true).unwrap().drum_view.maps.iter().filter(|m| !m.builtin).count();
    drums.import_and_wait(&mut app, &map, &export_path, true).unwrap();
    assert_eq!(custom(&drums, &app), 1, "the same drum map is not listed twice");
    let name = format!("\"Name\": {}", serde_json::to_string(&drums.active_map(&app).unwrap().name).unwrap());
    let text = std::fs::read_to_string(&export_path).unwrap();
    assert_eq!(text.matches(&name).count(), 1, "{text}");
    std::fs::write(&export_path, text.replace(&name, "\"Name\": \"Another kit\"")).unwrap();
    drums.import_and_wait(&mut app, &map, &export_path, true).unwrap();
    assert_eq!(custom(&drums, &app), 2, "original + imported custom map should both be listed");
}

#[test]
fn editing_builtin_row_does_not_bleed_into_sibling_difficulty() {
    let scratch = Scratch::new("drum-setup-no-sibling-bleed");
    let folder = scratch.path("mapset");
    std::fs::create_dir_all(&folder).unwrap();
    let hard = folder.join("Test - Drums (Me) [Hard].osu");
    let insane = folder.join("Test - Drums (Me) [Insane].osu");
    std::fs::write(&hard, DRUM_TEST_MAP).unwrap();
    std::fs::write(&insane, DRUM_TEST_MAP.replace("Version:Hard", "Version:Insane")).unwrap();

    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, hard);
    let hard_path = app.document().unwrap().path.clone();

    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    drums.apply_action_and_sync(&mut app, &hard_path, DrumMapAction::LoadBuiltin { name: DEFAULT_OSU_KIT_NAME.into() }).unwrap();
    let before = drums.build_view(&app, true).unwrap().drum_view.rows;
    let first_name = before[0].name.clone();
    let second_name = before[1].name.clone();

    // Edit Hard's built-in kit; this must promote Hard to per_diff without mutating mapsets.
    drums.apply_action_and_sync(&mut app, &hard_path, DrumMapAction::MoveRow { from_index: 0, to_index: 1 }).unwrap();

    // Switch to sibling Insane difficulty: Hard's drum map must never bleed into Insane.
    open(&mut app, insane);
    drums.sync_on_document_open(&mut app);
    assert!(drums.active_map(&app).is_none(), "sibling diff must not inherit Hard's drum map");
    // Even if Insane explicitly loads the built-in kit, it gets the unmodified built-in order.
    let insane_path = app.document().unwrap().path.clone();
    drums.apply_action_and_sync(&mut app, &insane_path, DrumMapAction::LoadBuiltin { name: DEFAULT_OSU_KIT_NAME.into() }).unwrap();
    let sibling_rows = drums.build_view(&app, true).unwrap().drum_view.rows;
    assert_eq!(sibling_rows[0].name, first_name, "sibling diff must not inherit per-diff reorder");
    assert_eq!(sibling_rows[1].name, second_name);
    // Switching back to Hard restores Hard's reordered drum map intact.
    open(&mut app, hard_path);
    drums.sync_on_document_open(&mut app);
    let hard_rows = drums.build_view(&app, true).unwrap().drum_view.rows;
    assert_eq!(hard_rows[0].name, second_name, "Hard must keep its own reordered drum map after visiting sibling");
    assert_eq!(hard_rows[1].name, first_name);
}

#[test]
fn importing_exported_builtin_does_not_collide_with_builtin_preset_id() {
    let (scratch, map, mut app) = open_drum_fixture("drum-setup-builtin-import-id");
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::LoadBuiltin { name: DEFAULT_OSU_KIT_NAME.into() }).unwrap();
    let export_path = scratch.path("builtin-export.dawsudrum");
    drums.export_active_to_path(&app, &export_path).unwrap();

    drums.import_and_wait(&mut app, &map, &export_path, true).unwrap();
    let imported = drums.build_view(&app, true).unwrap().drum_view;
    let imported_id = imported.active_id.clone();
    let imported_first = imported.rows[0].name.clone();

    // Switch back to the built-in preset: it must stay identified as builtin, not the imported copy.
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::SelectMap { id: format!("builtin:{DEFAULT_OSU_KIT_NAME}") }).unwrap();
    let on_builtin = drums.build_view(&app, true).unwrap().drum_view;
    assert_eq!(on_builtin.active_id, format!("builtin:{DEFAULT_OSU_KIT_NAME}"));
    assert!(on_builtin.maps.iter().any(|m| m.active && m.builtin), "built-in preset must remain marked builtin after exporting & re-importing it");

    // Editing the built-in must not overwrite the imported custom library entry.
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::RenameRow { row_index: 0, name: "Edited Builtin Kick".into() }).unwrap();
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::SelectMap { id: imported_id }).unwrap();
    let back_to_imported = drums.build_view(&app, true).unwrap().drum_view;
    assert_eq!(back_to_imported.rows[0].name, imported_first);
}

#[test]
fn merged_sibling_mute_stays_synced_across_reopen_and_respects_explicit_rows() {
    let scratch = Scratch::new("drum-setup-merged-mute");
    let folder = scratch.path("mapset");
    std::fs::create_dir_all(&folder).unwrap();
    wav(&folder.join("kick_a.wav"), 1200);
    wav(&folder.join("kick_b.wav"), 1200);
    let map_text = "\
osu file format v14

[General]
Mode:0

[Metadata]
Artist:Test
Title:MergedMute
Version:Hard

[TimingPoints]
0,500,4,1,0,100,1,0

[HitObjects]
256,192,1000,1,0,0:0:0:0:kick_a.wav
256,192,1500,1,0,0:0:0:0:kick_b.wav
";
    let map_path = folder.join("Test - MergedMute (Me) [Hard].osu");
    std::fs::write(&map_path, map_text).unwrap();

    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, map_path);
    let canonical = app.document().unwrap().path.clone();

    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    drums.apply_action_and_sync(&mut app, &canonical, DrumMapAction::NewMap).unwrap();
    // Assign only kick_a.wav to row 0 -> identical-audio kick_b.wav merges as its sibling.
    drums.apply_action_and_sync(&mut app, &canonical, DrumMapAction::AssignRow { row_index: 0, lane_key: Some("BeatmapFile|kick_a.wav".into()) }).unwrap();
    let snap = drums.build_view(&app, true).unwrap().drum_view;
    assert_eq!(snap.rows[0].merged_lane_keys.len(), 2, "identical kick_a.wav and kick_b.wav should merge under row 0");

    drums.apply_action_and_sync(&mut app, &canonical, DrumMapAction::ToggleRowMute { row_index: 0 }).unwrap();
    let kick_a = SampleIdentity::File("kick_a.wav".into());
    let kick_b = SampleIdentity::File("kick_b.wav".into());
    assert!(app.is_muted(&kick_a) && app.is_muted(&kick_b));

    // Reopen fresh Application + DrumView: both primary and merged sibling must remain muted.
    let mut reopened = Application::headless_with_projects(scratch.path("data"));
    open(&mut reopened, canonical.clone());
    let mut fresh = DrumView::for_editor();
    fresh.sync_on_document_open(&mut reopened);
    let restored = fresh.build_view(&reopened, true).unwrap().drum_view;
    assert!(restored.rows[0].muted, "merged row must remain muted after reopen");
    assert!(reopened.is_muted(&kick_a) && reopened.is_muted(&kick_b));

    // Explicitly assign kick_b.wav to row 1: unmute row 0, then mute row 0 -> row 1 must stay unmuted.
    fresh.apply_action_and_sync(&mut reopened, &canonical, DrumMapAction::AssignRow { row_index: 1, lane_key: Some("BeatmapFile|kick_b.wav".into()) }).unwrap();
    reopened.set_lane_muted(&kick_a, false);
    reopened.set_lane_muted(&kick_b, false);
    fresh.apply_action_and_sync(&mut reopened, &canonical, DrumMapAction::ToggleRowMute { row_index: 0 }).unwrap();
    assert!(reopened.is_muted(&kick_a));
    assert!(!reopened.is_muted(&kick_b), "muting row 0 must not mute a lane explicitly assigned to row 1");
}

#[test]
fn copying_long_name_map_truncates_utf16_safely_within_128_units() {
    let (scratch, map, mut app) = open_drum_fixture("drum-setup-long-copy");
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);

    // Import a map with a valid 126 UTF-16 unit name (including multi-byte UTF-8 chars).
    let long_name = format!("{}🥁", "K".repeat(124));
    assert_eq!(long_name.encode_utf16().count(), 126);
    let json = format!(
        r#"{{"Id":"11111111-2222-4333-8444-555555555555","Name":"{long_name}","Rows":[{{"Id":"aaaaaaaa-0000-4000-8000-000000000001","Name":"Kick","LaneKey":null,"SlotKey":null,"MidiNote":36}}]}}"#
    );
    let import_path = scratch.path("long-name.dawsudrum");
    std::fs::write(&import_path, json).unwrap();
    drums.import_and_wait(&mut app, &map, &import_path, true).unwrap();

    // Copying twice must truncate cleanly to <= 128 UTF-16 units without failing validation.
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::CopyActiveMap).unwrap();
    let copy1 = drums.build_view(&app, true).unwrap().drum_view;
    assert!(copy1.name.encode_utf16().count() <= 128);
    assert!(copy1.name.ends_with("(Copy)"));

    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::CopyActiveMap).unwrap();
    let copy2 = drums.build_view(&app, true).unwrap().drum_view;
    assert!(copy2.name.encode_utf16().count() <= 128);
    assert_ne!(copy2.name, copy1.name);
    assert_eq!(copy2.maps.iter().filter(|m| !m.builtin).count(), 3);
}

/// Several rows put on one hitsound get the next index each, top to bottom, up to 99. Lanes a
/// pick made that nothing plays any more are hidden again.
#[test]
fn rows_put_on_one_hitsound_count_up_and_leave_no_empty_lanes() {
    let (scratch, _folder, mut app) = open_drum_fixture("drum-fill-indexes");
    let map = app.document().unwrap().path.clone();
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::NewMap).unwrap();
    let keys = |drums: &DrumView, app: &Application| -> Vec<Option<String>> {
        drums.build_view(app, true).unwrap().drum_view.rows.iter().map(|r| r.lane_key.clone()).collect()
    };
    let shown = |app: &Application, sound, index| {
        let id = crate::drum_library::drum_osu_target(SampleSet::Normal, sound, index);
        let composer = &app.document().unwrap().composer;
        composer.lanes.contains(&id) && !composer.hitsounds().is_lane_hidden(&id)
    };
    let untouched = keys(&drums, &app)[1].clone();

    assert_eq!(drums.assign_osu_sounds(&mut app, &map, &[0, 2, 3], (SampleSet::Normal, Hitsound::Finish, 5)), Ok(0));
    assert!((5..=7).all(|i| shown(&app, Hitsound::Finish, i)));

    assert_eq!(drums.assign_osu_sounds(&mut app, &map, &[0, 2, 3], (SampleSet::Normal, Hitsound::Whistle, 1)), Ok(0));
    let now = keys(&drums, &app);
    assert_eq!(
        [&now[0], &now[2], &now[3]].map(|k| k.as_deref()),
        [Some("Skin|normal-hitwhistle1"), Some("Skin|normal-hitwhistle2"), Some("Skin|normal-hitwhistle3")]
    );
    assert_eq!(now[1], untouched, "a row outside the selection keeps its lane");
    assert!((1..=3).all(|i| shown(&app, Hitsound::Whistle, i)));
    assert!((5..=7).all(|i| !shown(&app, Hitsound::Finish, i)), "the tried lanes are gone");

    assert_eq!(drums.assign_osu_sounds(&mut app, &map, &[0, 2, 3], (SampleSet::Normal, Hitsound::Clap, 98)), Ok(1));
    let now = keys(&drums, &app);
    assert_eq!([&now[2], &now[3]].map(|k| k.as_deref()), [Some("Skin|normal-hitclap99"), Some("Skin|normal-hitwhistle3")]);

    // A note placed on a tried lane and undone can come back with Redo: the lane stays.
    let clap = crate::drum_library::drum_osu_target(SampleSet::Normal, Hitsound::Clap, 98);
    let history = &mut app.doc_session.document.as_mut().unwrap().composer.history;
    history.begin("Place hit");
    let _ = history.edit(true, |hits| {
        hits.add_hit(dawsu_hitsounding::MomentId(0), clap.clone());
        Ok::<_, std::convert::Infallible>(())
    });
    history.commit();
    assert!(history.undo());
    assert_eq!(drums.assign_osu_sounds(&mut app, &map, &[0, 2], (SampleSet::Normal, Hitsound::Finish, 5)), Ok(0));
    assert!(shown(&app, Hitsound::Clap, 98), "Redo would bring its note back");

    // A picked lane that got a sample since stays: its notes may sit on another index.
    let clap_file = scratch.path("new_clap.wav");
    wav(&clap_file, 8000);
    let skin = crate::drum_library::drum_osu_target(SampleSet::Drum, Hitsound::Clap, 0);
    assert_eq!(drums.assign_osu_sounds(&mut app, &map, &[0], (SampleSet::Drum, Hitsound::Clap, 0)), Ok(0));
    let row = app.document().unwrap().composer.lanes.iter().position(|l| *l == skin).unwrap();
    app.set_active_lane(row);
    app.replace_lane_sample(&map, &skin, &clap_file).unwrap();
    assert_eq!(drums.assign_osu_sounds(&mut app, &map, &[0], (SampleSet::Normal, Hitsound::Finish, 9)), Ok(0));
    assert!(!app.document().unwrap().composer.hitsounds().is_lane_hidden(&skin));
}

/// A deleted lane that is picked and left again comes back with its notes on Undo.
#[test]
fn undo_shows_a_deleted_lane_that_was_picked_and_left() {
    let (_scratch, _folder, mut app) = open_drum_fixture("drum-pick-deleted-lane");
    let map = app.document().unwrap().path.clone();
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::NewMap).unwrap();
    let lane = crate::drum_library::drum_osu_target(SampleSet::Soft, Hitsound::Finish, 7);
    let at = dawsu_hitsounding::MomentId(0);
    let step = |app: &mut Application, name: &'static str, edit: &dyn Fn(&mut dawsu_hitsounding::Hitsounds)| {
        let history = &mut app.doc_session.document.as_mut().unwrap().composer.history;
        history.begin(name);
        let _ = history.edit(true, |hits| {
            edit(hits);
            Ok::<_, std::convert::Infallible>(())
        });
        history.commit();
    };
    step(&mut app, "Place hit", &|hits| hits.add_hit(at, lane.clone()));
    step(&mut app, "Delete lane", &|hits| {
        hits.remove_hit(at, &lane);
        hits.set_lane_hidden(&lane, true);
    });

    for (sound, index) in [(Hitsound::Finish, 7), (Hitsound::Clap, 8)] {
        assert_eq!(drums.assign_osu_sounds(&mut app, &map, &[0], (SampleSet::Soft, sound, index)), Ok(0));
    }
    let history = &mut app.doc_session.document.as_mut().unwrap().composer.history;
    assert!(history.undo());
    let hits = app.document().unwrap().composer.hitsounds();
    assert!(hits.moment(at).has_hit(&lane) && !hits.is_lane_hidden(&lane));
}

/// Index 1 picked in the slot grid, without its file: the row keeps its lane when a sample lands.
#[test]
fn a_drum_on_index_1_keeps_its_lane_when_it_gets_a_sample() {
    let scratch = Scratch::new("drum-index-1-sample");
    let folder = scratch.path("mapset");
    std::fs::create_dir_all(&folder).unwrap();
    let kick = scratch.path("new_kick.wav");
    wav(&kick, 8000);
    let map_path = folder.join("Test - Index1 (Me) [Hard].osu");
    std::fs::write(&map_path, "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nArtist:Test\nTitle:Index1\nVersion:Hard\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,3:0:0:0:\n").unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, map_path);
    let map = app.document().unwrap().path.clone();
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::NewMap).unwrap();

    let one = crate::drum_library::drum_osu_target(SampleSet::Drum, Hitsound::Normal, 1);
    let key = app.ensure_drum_target_lane(&one).unwrap();
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::AssignRow { row_index: 0, lane_key: Some(key) }).unwrap();
    assert!(drums.build_view(&app, true).unwrap().drum_view.rows[0].assigned);

    let row = app.document().unwrap().composer.lanes.iter().position(|l| *l == one).unwrap();
    app.set_active_lane(row);
    app.replace_lane_sample(&map, &one, &kick).unwrap();
    drums.sync_on_document_open(&mut app);
    let view = drums.build_view(&app, true).unwrap();
    assert!(view.drum_view.rows[0].assigned, "{:?}", view.drum_view.rows[0].lane_key);
    assert_eq!(view.drum_view.rows[0].sample_label.as_deref(), Some("drum-hitnormal.wav"));
}

#[test]
fn replace_lane_sample_in_drums_view_preserves_mapping_sample_label_and_vst_routing() {
    let scratch = Scratch::new("drum-replace-sample-routing");
    let folder = scratch.path("mapset");
    std::fs::create_dir_all(&folder).unwrap();
    wav(&folder.join("kick_a.wav"), 1200);
    wav(&folder.join("kick_b.wav"), 1200);
    let ext_kick = scratch.path("new_kick.wav");
    let ext_kick_2 = scratch.path("new_kick_2.wav");
    let ext_merged = scratch.path("merged_kick.wav");
    wav(&ext_kick, 8000);
    wav(&ext_kick_2, -6000);
    wav(&ext_merged, 12_000);
    let map_text = "\
osu file format v14

[General]
Mode:0

[Metadata]
Artist:Test
Title:DrumReplace
Version:Hard

[TimingPoints]
0,500,4,1,0,100,1,0

[HitObjects]
256,192,1000,1,0,3:0:0:0:
256,192,1500,1,0,0:0:0:0:kick_a.wav
256,192,2000,1,0,0:0:0:0:kick_b.wav
";
    let map_path = folder.join("Test - DrumReplace (Me) [Hard].osu");
    std::fs::write(&map_path, map_text).unwrap();

    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, map_path);
    let canonical = app.document().unwrap().path.clone();

    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    drums.apply_action_and_sync(&mut app, &canonical, DrumMapAction::NewMap).unwrap();
    // Row 0 = Kick (MIDI 36) -> Skin|drum-hitnormal; Row 1 = Snare (MIDI 38) -> kick_a.wav (merges kick_b.wav).
    drums.apply_action_and_sync(&mut app, &canonical, DrumMapAction::AssignRow { row_index: 0, lane_key: Some("Skin|drum-hitnormal".into()) }).unwrap();
    drums.apply_action_and_sync(&mut app, &canonical, DrumMapAction::AssignRow { row_index: 1, lane_key: Some("BeatmapFile|kick_a.wav".into()) }).unwrap();

    // 1. Replace skin drum lane on Kick twice, verifying mapping, sample_label, VST MIDI routing, and Undo.
    let kick_skin = skin(SampleSet::Drum, Hitsound::Normal);
    let kick_row = app.document().unwrap().composer.lanes.iter().position(|l| l == &kick_skin).unwrap();
    app.set_active_lane(kick_row);
    app.replace_lane_sample(&canonical, &kick_skin, &ext_kick).unwrap();
    drums.sync_on_document_open(&mut app);

    let first_id = app.document().unwrap().composer.lanes[app.active_lane()].clone();
    assert_ne!(first_id, kick_skin);
    let view1 = drums.build_view(&app, true).unwrap();
    let kick_snap1 = view1.drum_rows.as_ref().unwrap().iter().find(|r| r.drum_row_index == Some(0)).expect("Kick drum row stays present");
    assert_eq!(kick_snap1.row, Some(app.active_lane()));
    assert_eq!(view1.drum_view.rows[0].sample_label.as_deref(), Some("drum-hitnormal.wav"), "Drum setup sample_label should reflect the replaced sample");
    assert_eq!(drums.routed_midi_notes(&app).get(&first_id).copied(), Some(36), "VST MIDI routing must follow the replaced backing lane");

    // Replacing a second time in Drums mode updates the same slot (`drum-hitnormal.wav`) in place
    // instead of duplicating into `drum-hitnormal2.wav`.
    app.replace_lane_sample(&canonical, &first_id, &ext_kick_2).unwrap();
    drums.sync_on_document_open(&mut app);
    let second_id = app.document().unwrap().composer.lanes[app.active_lane()].clone();
    assert_eq!(second_id, first_id, "second assign in Drums mode must reuse the drum row's osu! slot");
    let view2 = drums.build_view(&app, true).unwrap();
    assert_eq!(view2.drum_view.rows[0].sample_label.as_deref(), Some("drum-hitnormal.wav"));
    assert_eq!(drums.routed_midi_notes(&app).get(&second_id).copied(), Some(36));
    assert!(app.document().unwrap().pending.get("drum-hitnormal2.wav").is_none(), "must not create duplicate drum-hitnormal2.wav");

    // Two Undos restore the first replacement (ext_kick) and then the original skin lane.
    app.command("undo");
    drums.sync_on_document_open(&mut app);
    assert_eq!(app.document().unwrap().composer.lanes[app.active_lane()], first_id);
    assert_eq!(drums.routed_midi_notes(&app).get(&first_id).copied(), Some(36));
    app.command("undo");
    drums.sync_on_document_open(&mut app);
    assert_eq!(app.document().unwrap().composer.lanes[app.active_lane()], kick_skin);
    assert_eq!(drums.routed_midi_notes(&app).get(&kick_skin).copied(), Some(36));

    // 2. Replace a merged custom-file drum row while active_lane is on its secondary member (`kick_b.wav`).
    let kick_b = SampleIdentity::File("kick_b.wav".into());
    let kick_b_row = app.document().unwrap().composer.lanes.iter().position(|l| l == &kick_b).unwrap();
    app.set_active_lane(kick_b_row);
    app.replace_lane_sample(&canonical, &kick_b, &ext_merged).unwrap();
    drums.sync_on_document_open(&mut app);

    let merged_id = app.document().unwrap().composer.lanes[app.active_lane()].clone();
    assert_ne!(merged_id, kick_b);
    let hits = app.document().unwrap().composer.hitsounds();
    assert!(hits.moments()[1].has_hit(&merged_id) && hits.moments()[2].has_hit(&merged_id), "both merged drum lanes must consolidate onto the replacement");
    assert_eq!(drums.routed_midi_notes(&app).get(&merged_id).copied(), Some(38), "merged drum row keeps its VST MIDI note after replacement");
}

#[test]
fn drums_mode_assign_and_save_overwrites_slot_without_duplicating_files() {
    let scratch = Scratch::new("drum-assign-save-no-dup");
    let folder = scratch.path("mapset");
    std::fs::create_dir_all(&folder).unwrap();
    let ext_1 = scratch.path("kick_v1.wav");
    let ext_2 = scratch.path("kick_v2.wav");
    wav(&ext_1, 5000);
    wav(&ext_2, 11_000);
    let bytes_1 = std::fs::read(&ext_1).unwrap();
    let bytes_2 = std::fs::read(&ext_2).unwrap();

    let map_path = folder.join("Test - DrumSave (Me) [Hard].osu");
    std::fs::write(&map_path, DRUM_TEST_MAP).unwrap();

    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, map_path);
    let canonical = app.document().unwrap().path.clone();

    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    drums.apply_action_and_sync(&mut app, &canonical, DrumMapAction::NewMap).unwrap();
    drums.apply_action_and_sync(&mut app, &canonical, DrumMapAction::AssignRow { row_index: 0, lane_key: Some("Skin|drum-hitnormal".into()) }).unwrap();

    let kick_skin = skin(SampleSet::Drum, Hitsound::Normal);
    let kick_row = app.document().unwrap().composer.lanes.iter().position(|l| l == &kick_skin).unwrap();
    app.set_active_lane(kick_row);

    // 1. Assign first sample and Save -> writes `drum-hitnormal.wav`.
    app.replace_lane_sample(&canonical, &kick_skin, &ext_1).unwrap();
    drums.sync_on_document_open(&mut app);
    let active_after_1 = app.document().unwrap().composer.lanes[app.active_lane()].clone();
    app.command("save");
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.jobs.busy {
        app.poll();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(app.shell.error.is_none(), "save 1 failed: {:?}", app.shell.error);
    assert_eq!(std::fs::read(folder.join("drum-hitnormal.wav")).unwrap(), bytes_1);

    // 2. Assign second sample to the same drum lane and Save -> overwrites `drum-hitnormal.wav` in place!
    app.replace_lane_sample(&canonical, &active_after_1, &ext_2).unwrap();
    assert!(app.is_dirty(), "in-place slot replacement must mark beatmap dirty for Save");
    app.command("save");
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.jobs.busy {
        app.poll();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(app.shell.error.is_none(), "save 2 failed: {:?}", app.shell.error);
    assert_eq!(std::fs::read(folder.join("drum-hitnormal.wav")).unwrap(), bytes_2);
    let wavs: Vec<String> = std::fs::read_dir(&folder)
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".wav"))
        .collect();
    assert_eq!(wavs, vec!["drum-hitnormal.wav"], "must have zero duplicate .wav files in mapset folder");
}

#[test]
fn drums_mode_in_place_overwrite_undo_and_save_leaves_disk_untouched() {
    let scratch = Scratch::new("drum-assign-undo-no-write");
    let folder = scratch.path("mapset");
    std::fs::create_dir_all(&folder).unwrap();
    let ext_1 = scratch.path("kick_v1.wav");
    let ext_2 = scratch.path("kick_v2.wav");
    wav(&ext_1, 5000);
    wav(&ext_2, 11_000);
    let bytes_1 = std::fs::read(&ext_1).unwrap();
    let bytes_2 = std::fs::read(&ext_2).unwrap();

    let map_path = folder.join("Test - DrumUndo (Me) [Hard].osu");
    std::fs::write(&map_path, DRUM_TEST_MAP).unwrap();

    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, map_path);
    let canonical = app.document().unwrap().path.clone();

    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    drums.apply_action_and_sync(&mut app, &canonical, DrumMapAction::NewMap).unwrap();
    drums.apply_action_and_sync(&mut app, &canonical, DrumMapAction::AssignRow { row_index: 0, lane_key: Some("Skin|drum-hitnormal".into()) }).unwrap();

    let kick_skin = skin(SampleSet::Drum, Hitsound::Normal);
    let kick_row = app.document().unwrap().composer.lanes.iter().position(|l| l == &kick_skin).unwrap();
    app.set_active_lane(kick_row);

    // 1. Assign sample 1 and Save -> writes `drum-hitnormal.wav` = bytes_1.
    app.replace_lane_sample(&canonical, &kick_skin, &ext_1).unwrap();
    drums.sync_on_document_open(&mut app);
    let active_after_1 = app.document().unwrap().composer.lanes[app.active_lane()].clone();
    app.command("save");
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.jobs.busy {
        app.poll();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(std::fs::read(folder.join("drum-hitnormal.wav")).unwrap(), bytes_1);

    // 2. Assign sample 2 in place, then immediately Ctrl+Z -> releases pending overwrite, Save leaves bytes_1 intact!
    app.replace_lane_sample(&canonical, &active_after_1, &ext_2).unwrap();
    assert!(app.document().unwrap().pending.get("drum-hitnormal.wav").is_some_and(|p| p.overwrite));
    app.command("undo");
    assert!(app.document().unwrap().pending.get("drum-hitnormal.wav").is_none(), "Undo must release pending overwrite");
    app.command("save");
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.jobs.busy {
        app.poll();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(std::fs::read(folder.join("drum-hitnormal.wav")).unwrap(), bytes_1, "undone overwrite must not touch disk");

    // 3. Redo + Save -> writes bytes_2 and backs up bytes_1 into removed-samples!
    app.command("redo");
    assert!(app.document().unwrap().pending.get("drum-hitnormal.wav").is_some_and(|p| p.overwrite));
    app.command("save");
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.jobs.busy {
        app.poll();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(std::fs::read(folder.join("drum-hitnormal.wav")).unwrap(), bytes_2);
    let prev_sha = dawsu_foundation::digest::sha256_hex(&bytes_1);
    let backup = app.data_root().join("removed-samples").join(format!("{prev_sha}.wav"));
    assert!(backup.exists(), "overwritten previous sample must be backed up in removed-samples");
}

#[test]
fn mixer_solo_targets_replaced_backing_lane() {
    let scratch = Scratch::new("mixer-solo-replaced-backing");
    let folder = scratch.path("mapset");
    std::fs::create_dir_all(&folder).unwrap();
    let ext_kick = scratch.path("kick_custom.wav");
    wav(&ext_kick, 7000);
    let map_path = folder.join("Test - MixerSolo (Me) [Hard].osu");
    std::fs::write(&map_path, DRUM_TEST_MAP).unwrap();

    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, map_path);
    let canonical = app.document().unwrap().path.clone();

    let kick_skin = skin(SampleSet::Drum, Hitsound::Normal);
    let kick_row = app.document().unwrap().composer.lanes.iter().position(|l| l == &kick_skin).unwrap();
    app.set_active_lane(kick_row);
    app.replace_lane_sample(&canonical, &kick_skin, &ext_kick).unwrap();

    let backing_row = app.active_lane();
    let backing_id = app.document().unwrap().composer.lanes[backing_row].clone();
    assert_ne!(backing_id, kick_skin);

    // 1. `lane_by_key` with the logical slot key must resolve to the active backing lane.
    let logical_key = crate::presentation::scene_lane_key(&kick_skin);
    assert_eq!(crate::presentation::lane_by_key(&app, &logical_key).unwrap(), backing_id);

    // 2. `mix_rows` must solo the backing lane (and toggle off cleanly).
    crate::presentation::mix_rows(&mut app, &[backing_row], "solo");
    assert!(app.is_solo(&backing_id), "Mixer Solo must activate on the replaced backing lane");
    assert!(!app.is_solo(&kick_skin), "Solo must not land on the hidden skin slot");

    crate::presentation::mix_rows(&mut app, &[backing_row], "solo");
    assert!(!app.is_solo(&backing_id));
}

#[test]
fn auto_detect_uses_prepared_sounds_and_reads_replacements_immediately() {
    let scratch = Scratch::new("drum-detection");
    let folder = scratch.path("mapset");
    std::fs::create_dir_all(&folder).unwrap();
    let map = folder.join("drums.osu");
    let mut text = DRUM_TEST_MAP.to_owned();
    for i in 0..60 {
        let name = if i == 0 { "kick.wav".to_owned() } else { format!("sample{i}.wav") };
        let pcm: Vec<_> = (0..44100).map(|n| (n as f32 * (0.01 + i as f32 * 0.001)).sin()).collect();
        let mut bytes = crate::bounce_plan::encode_wav16_stereo(&pcm, 44100);
        if i == 0 {
            dawsu_audio::add_wav_title(&mut bytes, "China");
        }
        std::fs::write(folder.join(&name), bytes).unwrap();
        text.push_str(&format!("256,192,{},1,0,0:0:0:0:{name}\n", 3000 + 100 * i));
    }
    std::fs::write(&map, text).unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, map);
    let path = app.document().unwrap().path.clone();
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    drums.auto_detect_now(&app, &path).unwrap();
    let rows = &drums.active_map(&app).unwrap().rows;
    assert!(rows.iter().filter(|r| r.lane.as_deref().is_some_and(|s| s.starts_with("BeatmapFile|"))).count() >= 60);
    assert!(rows.iter().any(|r| r.name == "China" && r.lane.as_deref() == Some("BeatmapFile|kick.wav")));
    let prepared = drums.active_map(&app).unwrap().clone();
    let sounds = std::mem::take(&mut app.playback.drum_sounds);
    drums.auto_detect_now(&app, &path).unwrap();
    assert_eq!(drums.active_map(&app).unwrap(), &prepared);
    app.playback.drum_sounds = sounds;
    // A replacement clip invalidates the prepared answer, even for the same path.
    let kick = folder.join("kick.wav");
    let mut wav = crate::bounce_plan::encode_wav16_stereo(&[0.5; 256], 44100);
    dawsu_audio::add_wav_title(&mut wav, "Splash");
    std::fs::write(&kick, wav).unwrap();
    app.playback.samples.insert(SampleIdentity::File("kick.wav".into()), dawsu_audio::decode(&kick).unwrap());
    drums.apply_action_and_sync(&mut app, &path, DrumMapAction::AutoDetect).unwrap();
    let replaced = drums.active_map(&app).unwrap().clone();
    assert!(replaced.rows.iter().any(|r| r.name == "Splash" && r.lane.as_deref() == Some("BeatmapFile|kick.wav")));
}

#[test]
fn a_detected_kit_with_a_choke_group_and_a_strength_stays_when_auto_detect_goes_off() {
    let (_scratch, map, mut app) = open_drum_fixture("drum-detected-edits");
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    drums.set_auto_detect(&mut app, &map, true).unwrap();
    let detected = drums.active_map(&app).unwrap().clone();
    drums.set_auto_detect(&mut app, &map, false).unwrap();
    assert_ne!(drums.active_map(&app).unwrap(), &detected, "a kit nobody touched is replaced by the built-in one");

    type Edit = fn(&mut DrumView, &mut Application, &std::path::Path);
    let edits: [(&str, Edit); 2] = [
        ("choke group", |drums, app, map| drums.set_row_choke_group_and_sync(app, map, 0, Some(4)).unwrap()),
        ("strength", |drums, app, map| drums.set_row_dynamics(app, map, 1, Some(91), Some([50, 80])).unwrap()),
    ];
    let mut lost = Vec::new();
    for (name, edit) in edits {
        drums.set_auto_detect(&mut app, &map, true).unwrap();
        edit(&mut drums, &mut app, &map);
        let edited = drums.active_map(&app).unwrap().clone();
        assert_ne!(edited, detected, "{name}: the edit is in the kit");
        drums.set_auto_detect(&mut app, &map, false).unwrap();
        if drums.active_map(&app).unwrap() != &edited {
            lost.push(name);
        }
    }
    assert_eq!(lost, [""; 0], "the kit with these edits was replaced");
}

#[test]
fn a_new_sound_for_a_merged_drum_lane_keeps_how_hard_its_hits_were_played() {
    use dawsu_hitsounding::{MomentId, model::DrumStrike};

    let scratch = Scratch::new("drum-merged-strike");
    let folder = scratch.path("mapset");
    std::fs::create_dir_all(&folder).unwrap();
    wav(&folder.join("kick_a.wav"), 1200);
    wav(&folder.join("kick_b.wav"), 1200);
    let new_kick = scratch.path("new_kick.wav");
    wav(&new_kick, 12_000);
    let map_path = folder.join("Test - DrumStrike (Me) [Hard].osu");
    let objects = "256,192,1000,1,0,0:0:0:0:kick_a.wav\n256,192,2000,1,0,0:0:0:0:kick_b.wav\n";
    std::fs::write(&map_path, format!("{}[HitObjects]\n{objects}", DRUM_TEST_MAP.split("[HitObjects]").next().unwrap())).unwrap();

    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, map_path);
    let canonical = app.document().unwrap().path.clone();
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    drums.apply_action_and_sync(&mut app, &canonical, DrumMapAction::NewMap).unwrap();
    drums.apply_action_and_sync(&mut app, &canonical, DrumMapAction::AssignRow { row_index: 1, lane_key: Some("BeatmapFile|kick_a.wav".into()) }).unwrap();

    // Only the hit on the second lane was recorded.
    let kick_b = SampleIdentity::File("kick_b.wav".into());
    let strike = DrumStrike { velocity: 68, row_id: Some(drums.active_map(&app).unwrap().rows[1].id.clone()) };
    app.doc_session.document.as_mut().unwrap().composer.apply("Strike", |hits| {
        assert!(hits.set_strike(MomentId(1), &kick_b, strike.clone()));
    });
    let kick_b_row = app.document().unwrap().composer.lanes.iter().position(|lane| lane == &kick_b).unwrap();
    app.set_active_lane(kick_b_row);
    app.replace_lane_sample(&canonical, &kick_b, &new_kick).unwrap();

    let composer = &app.document().unwrap().composer;
    let new_lane = &composer.lanes[app.active_lane()];
    let moments = composer.hitsounds().moments();
    assert!(moments[0].has_hit(new_lane) && moments[1].has_hit(new_lane), "both lanes are on the new sound");
    assert_eq!(moments[1].strike(new_lane), Some(&strike), "the recorded hit keeps its strength");
}

/// A new drum map whose first two rows both play the drum hitnormal lane.
fn two_rows_on_one_lane(name: &str) -> (Scratch, PathBuf, Application, DrumView, SampleIdentity) {
    let (scratch, map, mut app) = open_drum_fixture(name);
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::NewMap).unwrap();
    for row_index in [0, 1] {
        drums.apply_action_and_sync(&mut app, &map, DrumMapAction::AssignRow { row_index, lane_key: Some("Skin|drum-hitnormal".into()) }).unwrap();
    }
    (scratch, map, app, drums, skin(SampleSet::Drum, Hitsound::Normal))
}

#[test]
fn muting_two_rows_of_one_lane_mutes_the_lane() {
    let (_scratch, map, mut app, mut drums, lane) = two_rows_on_one_lane("drum-setup-mute-two-rows");
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::SetRowsMuted { rows: vec![0, 1], muted: true }).unwrap();
    assert!(app.is_muted(&lane), "Mute all on both rows mutes their lane");
    let rows = drums.build_view(&app, true).unwrap().drum_view.rows;
    assert!(rows[0].muted && rows[1].muted, "both rows show it");
}

#[test]
fn a_lane_unmuted_on_its_other_row_still_plays_after_reopening() {
    let (scratch, map, mut app, mut drums, lane) = two_rows_on_one_lane("drum-setup-unmute-other-row");
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::ToggleRowMute { row_index: 0 }).unwrap();
    assert!(app.is_muted(&lane));
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::ToggleRowMute { row_index: 1 }).unwrap();
    assert!(!app.is_muted(&lane), "the other row unmutes the lane");

    let mut reopened = Application::headless_with_projects(scratch.path("data"));
    open(&mut reopened, map);
    DrumView::for_editor().sync_on_document_open(&mut reopened);
    assert!(!reopened.is_muted(&lane), "the lane still plays after the map is opened again");
}

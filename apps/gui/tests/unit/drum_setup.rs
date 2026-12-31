use super::*;

#[test]
fn pitch_parser_round_trips_all_128_yamaha_cubase_midi_notes() {
    for note in 0..=127u8 {
        let label = format_pitch_short(Some(note));
        assert_eq!(parse_midi_note_input(&label), Some(note), "note {note} -> {label}");
    }
    assert_eq!(format_pitch_short(Some(36)), "C1");
    assert_eq!(format_pitch_short(Some(60)), "C3");
    assert_eq!(format_pitch_short(Some(0)), "C-2");
    assert_eq!(format_pitch_short(Some(127)), "G8");
    assert_eq!(format_pitch_short(None), "—");
    assert_eq!(parse_midi_note_input("db1"), Some(37));
    assert_eq!(parse_midi_note_input("36"), Some(36));
    assert_eq!(parse_midi_note_input("128"), None);
    assert_eq!(parse_midi_note_input("-1"), None);
    assert_eq!(parse_midi_note_input("H3"), None);
}

#[test]
fn drop_gap_and_move_destination_handle_up_down_and_boundaries() {
    let rects: Vec<Rect> = (0..4).map(|i| Rect::from_min_size(Pos2::new(0.0, i as f32 * 30.0), egui::vec2(400.0, 28.0))).collect();
    assert_eq!(drop_gap_index(5.0, &rects), 0);
    assert_eq!(drop_gap_index(20.0, &rects), 1);
    assert_eq!(drop_gap_index(70.0, &rects), 2);
    assert_eq!(drop_gap_index(115.0, &rects), 4);

    // Downward drags: gap after row 2 (gap = 3) moves row 0 -> index 2.
    assert_eq!(compute_move_destination(0, 0, 4), 0);
    assert_eq!(compute_move_destination(0, 1, 4), 0);
    assert_eq!(compute_move_destination(0, 2, 4), 1);
    assert_eq!(compute_move_destination(0, 3, 4), 2);
    assert_eq!(compute_move_destination(0, 4, 4), 3);
    // Upward drags: gap before row 1 (gap = 1) moves row 3 -> index 1.
    assert_eq!(compute_move_destination(3, 0, 4), 0);
    assert_eq!(compute_move_destination(3, 1, 4), 1);
    assert_eq!(compute_move_destination(3, 3, 4), 3);
    assert_eq!(compute_move_destination(3, 4, 4), 3);
}

/// Issue #129 (PL-I129): Drum Map Setup's Save carries the samples of the preset chosen in
/// "Include samples from preset", through the preset worker; there is no separate button.
#[test]
fn kittest_drum_map_setup_save_includes_preset_samples() {
    use crate::smoke_tests::{build_harness, copy_fixture_map, open_copied_map, seed_smoke_preset};
    use dawsu_hitsounding::drums::read_dawsudrum;
    use dawsu_test_support::Scratch;
    use egui_kittest::kittest::Queryable;

    let scratch = Scratch::new("kittest-drum-map-save-with-samples");
    let map_path = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Save With Samples (Tests) [Test].osu");
    seed_smoke_preset(&scratch);

    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map_path);
    harness.state_mut().drum_ui.setup = true;
    harness.run_steps(3);
    // The preset list is read on the worker when the window opens.
    for _ in 0..400 {
        harness.run_steps(1);
        let state = harness.state();
        if !state.app.sample_preset_job_running() && !state.app.sample_presets().is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(harness.query_by_label("Save map with these samples…").is_none(), "no separate button");
    harness.get_by_value("No samples").click();
    harness.run_steps(2);
    harness.get_by_label("Smoke kit").click();
    harness.run_steps(2);

    let out = scratch.path("Exported.dawsudrum");
    harness.state_mut().drum_ui.setup_ui.save_path_for_test = Some(out.clone());
    // The title bar has a Save too; Drum Map Setup's window is drawn after it.
    harness.query_all_by_label("Save").last().expect("Drum Map Setup's Save").click();
    harness.run_steps(1);
    for _ in 0..400 {
        harness.run_steps(1);
        let state = harness.state();
        if !state.app.sample_preset_job_running() && state.drum_ui.setup_ui.presets.status.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    harness.run_steps(2);
    let status = harness.state().drum_ui.setup_ui.presets.status.clone();
    let status = status.expect("Save reports").expect("Save succeeds");
    assert!(status.starts_with("Saved drum map "), "{status}");
    let saved = read_dawsudrum(&std::fs::read_to_string(&out).unwrap()).unwrap();
    assert!(!saved.audio.is_empty(), "the saved drum map carries the preset's samples");
    assert!(harness.state().app.error().is_none());
}

/// UX review L5: a typed note that does not parse is named, not dropped without a word.
#[test]
fn a_note_that_does_not_parse_says_why() {
    use crate::drum_setup_table::note_input_error;
    assert_eq!(note_input_error("C1"), None);
    assert_eq!(note_input_error(" 36 "), None);
    assert_eq!(note_input_error(""), None);
    assert_eq!(note_input_error("—"), None);
    assert_eq!(note_input_error("H3").as_deref(), Some("\"H3\" is not a MIDI note. Type 0 to 127, or a note name such as C1 or F#1."));
    assert!(note_input_error("128").is_some());
}

type Harness = egui_kittest::Harness<'static, crate::Native>;

/// UX review L5: Rename is on the instrument name's right-click menu too.
#[test]
fn kittest_rename_from_the_right_click_menu() {
    use dawsu_test_support::Scratch;
    use egui_kittest::kittest::Queryable;

    let scratch = Scratch::new("kittest-drum-map-rename-menu");
    let mut harness = open_setup(&scratch, "dawsu! - Rename Menu (Tests) [Test].osu");
    let row = harness.state().drum_view.as_ref().unwrap().rows[0].clone();
    harness.query_all_by_label(&row.name).last().expect("the row's name").click_secondary();
    harness.run_steps(2);
    harness.get_by_label("Rename").click();
    harness.run_steps(2);
    let renaming = harness.state().drum_ui.setup_ui.rename_row.clone();
    assert_eq!(renaming.map(|(index, _)| index), Some(row.index), "Rename opens the name field");
}

/// Opens a copied map with Drum Map Setup open and its first jobs settled.
fn open_setup(scratch: &dawsu_test_support::Scratch, file_name: &str) -> Harness {
    use crate::smoke_tests::{build_harness, copy_fixture_map, open_copied_map, settle_jobs};
    let map_path = copy_fixture_map(scratch, "synthetic/custom-samples-and-edges.osu", file_name);
    let mut harness = build_harness(scratch);
    open_copied_map(&mut harness, map_path);
    harness.state_mut().drum_ui.setup = true;
    harness.run_steps(3);
    settle_jobs(&mut harness, "after opening Drum Map Setup");
    harness
}

fn custom_map_count(harness: &Harness) -> usize {
    harness.state().drum_view.as_ref().unwrap().maps.iter().filter(|m| !m.builtin).count()
}

/// UX review H1: the trash button deletes the map's file from disk, so it asks first; Cancel
/// keeps the map and "Yes, remove" removes it.
#[test]
fn kittest_removing_a_custom_drum_map_asks_first() {
    use crate::smoke_tests::settle_jobs;
    use dawsu_test_support::Scratch;
    use egui_kittest::kittest::Queryable;

    let scratch = Scratch::new("kittest-drum-map-remove-asks");
    let mut harness = open_setup(&scratch, "dawsu! - Remove Asks (Tests) [Test].osu");
    harness.get_by_label("+ New Map").click();
    harness.run_steps(3);
    assert_eq!(custom_map_count(&harness), 1);

    settle_jobs(&mut harness, "before Remove drum map");
    harness.get_by_label("Remove drum map").click();
    harness.run_steps(3);
    assert_eq!(custom_map_count(&harness), 1, "one click on the trash button removes nothing");
    assert!(harness.query_by_label("Yes, remove").is_some(), "the trash button asks first");

    harness.query_all_by_label("Cancel").last().expect("the question's Cancel").click();
    harness.run_steps(3);
    assert_eq!(custom_map_count(&harness), 1, "Cancel keeps the map");
    assert!(harness.query_by_label("Yes, remove").is_none());

    harness.get_by_label("Remove drum map").click();
    harness.run_steps(3);
    settle_jobs(&mut harness, "before Yes, remove");
    harness.get_by_label("Yes, remove").click();
    harness.run_steps(3);
    assert_eq!(custom_map_count(&harness), 0, "Yes, remove removes the map");
    assert!(harness.state().app.error().is_none());
}

/// UX review M3: "Auto-detect now" and switching "Auto-detect on open" on replace the drum rows
/// and drop this difficulty's row edits, so both ask first.
#[test]
fn kittest_auto_detect_asks_before_replacing_rows() {
    use crate::smoke_tests::settle_jobs;
    use dawsu_test_support::Scratch;
    use egui_kittest::kittest::Queryable;

    let scratch = Scratch::new("kittest-drum-map-auto-detect-asks");
    let mut harness = open_setup(&scratch, "dawsu! - Auto Detect Asks (Tests) [Test].osu");
    let rows = |h: &Harness| h.state().drum_view.as_ref().unwrap().rows.len();
    let before = rows(&harness);
    harness.get_by_label("+ Add Sound").click();
    harness.run_steps(3);
    let edited = rows(&harness);
    assert_eq!(edited, before + 1, "the row edit lands");

    settle_jobs(&mut harness, "before Auto-detect now");
    harness.get_by_label("Auto-detect now").click();
    harness.run_steps(3);
    assert_eq!(rows(&harness), edited, "one click on Auto-detect now replaces nothing");
    assert!(harness.query_by_label("Yes, replace rows").is_some(), "Auto-detect now asks first");
    harness.query_all_by_label("Cancel").last().expect("the question's Cancel").click();
    harness.run_steps(3);
    assert_eq!(rows(&harness), edited, "Cancel keeps the edited rows");
    assert!(harness.query_by_label("Yes, replace rows").is_none());

    if harness.state().drum_view.as_ref().unwrap().auto_detect {
        // Switching it off replaces nothing, so it does not ask.
        settle_jobs(&mut harness, "before switching Auto-detect on open off");
        harness.get_by_label("Options").click();
        harness.run_steps(3);
        harness.get_by_label("Auto-detect on open").click();
        harness.run_steps(3);
        assert!(harness.query_by_label("Yes, replace rows").is_none(), "switching it off does not ask");
        assert!(!harness.state().drum_view.as_ref().unwrap().auto_detect);
    }
    let edited = rows(&harness);
    harness.get_by_label("Options").click();
    harness.run_steps(3);
    harness.get_by_label("Auto-detect on open").click();
    harness.run_steps(3);
    assert!(!harness.state().drum_view.as_ref().unwrap().auto_detect, "switching it on waits for the answer");
    assert_eq!(rows(&harness), edited);
    assert!(harness.query_by_label("Yes, replace rows").is_some(), "switching it on asks first");
    settle_jobs(&mut harness, "before Yes, replace rows");
    harness.get_by_label("Yes, replace rows").click();
    harness.run_steps(3);
    assert!(harness.state().drum_view.as_ref().unwrap().auto_detect, "Yes turns it on");
    assert!(harness.query_by_label("Yes, replace rows").is_none());
    assert!(harness.state().app.error().is_none());
}

/// R-VST3-SINGLE-LOAD: "Load VST3 file…" reads only the chosen plug-in and lists it; the
/// plug-in in the library folder stays unscanned, and Scan VST3 never runs.
#[test]
fn kittest_load_vst3_file_reads_only_that_plugin() {
    use crate::smoke_tests::step_until;
    use dawsu_test_support::{Scratch, moduleinfo_bundle};
    use egui_kittest::kittest::Queryable;

    let scratch = Scratch::new("kittest-drum-vst3-single-pick");
    let mut harness = open_setup(&scratch, "dawsu! - Single Pick (Tests) [Test].osu");
    let library = scratch.path("vst3-library");
    moduleinfo_bundle(&library, "Library Kit");
    let picked = moduleinfo_bundle(&scratch.path("elsewhere"), "Picked Kit");
    harness.state_mut().app.set_vst3_manager_for_test(
        dawsu_application::vst3::Vst3Manager::with_search_dirs(vec![library])
            .with_host_executable(scratch.path("missing-host.exe"))
            .with_blacklist_path(scratch.path("data").join("vst3-blacklist.json")),
    );
    harness.run_steps(2);

    // The file dialog answers the file inside the bundle, as Windows' dialog does.
    let inner = std::fs::read_dir(picked.join("Contents")).unwrap().flatten().find(|e| e.path().is_dir() && e.file_name() != "Resources").unwrap().path();
    let inner_file = std::fs::read_dir(&inner).unwrap().flatten().next().unwrap().path();
    VST3_PICK_FOR_TEST.with(|p| *p.borrow_mut() = Some(inner_file));
    harness.get_by(|n| n.role() == egui::accesskit::Role::ComboBox && n.value().as_deref() == Some(crate::drums::LANE_SAMPLES)).click();
    harness.run_steps(2);
    harness.get_by_label("Load VST3 file…").click();
    harness.run_steps(1);
    step_until(&mut harness, std::time::Duration::from_secs(10), |n| n.app.vst3_pick_running(Vst3PickFor::DrumKit).is_none());
    harness.run_steps(3);

    let names: Vec<String> = harness.state().app.scanned_vst3_plugins().iter().map(|p| p.name.clone()).collect();
    assert_eq!(names, ["Picked Kit"], "only the picked plug-in was read");
    assert_eq!(harness.state().app.scanned_vst3_plugins()[0].path, picked, "the inner file maps to its bundle");
    assert!(!harness.state().drum_ui.scanning, "no library scan ran");
    assert!(harness.state().drum_ui.scanned_plugins().iter().any(|c| c.name == "Picked Kit"), "the Output list shows it");
}

#[test]
fn drum_map_setup_scroll_room_is_generous_on_900p_and_1080p() {
    let (_w_cramped, _h_cramped, body_cramped) = setup_modal_dimensions(egui::vec2(1024.0, 640.0));
    assert!(maps_list_height(body_cramped) >= 240.0, "even on 640p, maps list stays comfortably scrollable");

    let (_, _, body_720) = setup_modal_dimensions(egui::vec2(1280.0, 720.0));
    assert!(body_720 - maps_list_height(body_720) >= 320.0, "keep room for the preset controls at 720p");

    let (w_900, _h_900, body_900) = setup_modal_dimensions(egui::vec2(1600.0, 900.0));
    let list_900 = maps_list_height(body_900);
    assert!(w_900 >= 1180.0, "wide modal on 1600x900, got {w_900}");
    assert!(list_900 >= 260.0, "maps list scroll height on 900p must be >= 260 px, got {list_900}");

    let (_w_1080, _h_1080, body_1080) = setup_modal_dimensions(egui::vec2(1920.0, 1080.0));
    let list_1080 = maps_list_height(body_1080);
    assert!(list_1080 >= 360.0, "maps list scroll height on 1080p must be >= 360 px, got {list_1080}");
}

#[test]
fn kittest_drum_map_setup_lists_and_selects_pack_drum_maps() {
    use crate::smoke_tests::settle_jobs;
    use dawsu_test_support::Scratch;
    use egui_kittest::kittest::{NodeT, Queryable};

    let scratch = Scratch::new("kittest-drum-map-pack-list");
    let mut harness = open_setup(&scratch, "dawsu! - Pack Drum Maps (Tests) [Test].osu");
    assert!(harness.query_by_label("Pack drum maps").is_some(), "sidebar shows Pack drum maps section");
    assert!(harness.query_by_label("midorijeon [BASIC] Metal").is_some(), "community pack drum map is listed");

    settle_jobs(&mut harness, "before selecting pack drum map");
    harness.get_by_label("midorijeon [BASIC] Metal").click_accesskit();
    harness.run_steps(3);
    let view = harness.state().drum_view.as_ref().unwrap();
    assert_eq!(view.name, "midorijeon [BASIC] Metal");
    assert!(!view.rows.is_empty(), "selected pack drum map loads its rows");
    assert!(harness.get_by_label("Remove drum map").accesskit_node().is_disabled(), "Remove button stays disabled for pack drum maps");
    assert!(harness.state().app.error().is_none());
}

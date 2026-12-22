//! Headless `egui_kittest` user-journey smoke tests for PR 3A (`W3-Q1` Option A):
//! Cubase 2-pane Drum Map Setup modal, vertical-grip drag-to-reorder, mute sync,
//! multi-map persistence, and cramped-viewport bounds.

use super::{CRAMPED_SIZE, assert_label_in_viewport, build_harness, build_harness_with_size, copy_fixture_map, open_copied_map, settle_jobs};
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::kittest::{NodeT, Queryable};

#[test]
fn drum_map_setup_two_pane_lifecycle_and_no_legacy_arrows() {
    let scratch = Scratch::new("kittest-drum-map-setup-2pane");
    let map_path = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Drum Setup (Tests) [Test].osu");

    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map_path);

    // Click "Drums" once to enter Drums mode, then click again to open Drum Map Setup.
    harness.get_by_label("Drums").click();
    harness.run_steps(3);
    assert!(harness.state().drum_view.as_ref().is_some_and(|v| v.enabled), "first click on Drums pill should enter Drums mode");

    harness.get_by_label("Drums").click();
    harness.run_steps(3);
    assert!(harness.state().drum_ui.setup, "second click on Drums pill should open Drum Map Setup");
    assert!(harness.state().app.error().is_none());

    // Verify 2-pane headings, sidebar controls, and the plain table headers (MIDI columns hidden).
    for label in [
        "Drum maps",
        "+ New Map",
        "Copy",
        "Load",
        "Save",
        "Output",
        "Pitch",
        "Instrument",
        "Snap",
        "Mute",
        "Listen",
        "Sample",
        "osu! lane",
        "Show MIDI columns",
        "+ Add Sound",
        "Done",
    ] {
        assert!(harness.query_all_by_label(label).next().is_some(), "Drum Map Setup should display {label:?}");
    }

    // Legacy up/down arrow buttons must be completely gone.
    assert!(harness.query_by_label("↑").is_none() && harness.query_by_label("↓").is_none(), "legacy up/down arrow buttons must be replaced by grip handles");
    assert!(!harness.state().drum_ui.setup_ui.grip_rects.is_empty(), "each sound row should paint a leading grip drag handle");

    // + New Map creates a saved custom drum map and activates it, once the preset list the
    // window asked for on opening is read (drum map actions are refused while a job runs).
    settle_jobs(&mut harness, "before + New Map");
    harness.get_by_label("+ New Map").click();
    harness.run_steps(3);
    let view = harness.state().drum_view.as_ref().unwrap();
    assert_eq!(view.name, "Custom Drum Map", "+ New Map should create and activate Custom Drum Map");
    assert!(view.maps.iter().any(|m| m.active && !m.builtin && m.name == "Custom Drum Map"), "new map should become the active custom map in the sidebar");
    let custom_after_new = view.maps.iter().filter(|m| !m.builtin).count();
    assert_eq!(custom_after_new, 1, "sidebar should list 1 saved custom map");

    // + Add Sound appends a new row to the active custom map.
    let rows_before = view.rows.len();
    settle_jobs(&mut harness, "before + Add Sound");
    harness.get_by_label("+ Add Sound").click();
    harness.run_steps(3);
    let rows_after = harness.state().drum_view.as_ref().unwrap().rows.len();
    assert_eq!(rows_after, rows_before + 1, "+ Add Sound should append a row");

    // Copy duplicates the active map into another custom map.
    settle_jobs(&mut harness, "before Copy");
    harness.get_by_label("Copy").click();
    harness.run_steps(3);
    assert_eq!(
        harness.state().drum_view.as_ref().unwrap().maps.iter().filter(|m| !m.builtin).count(),
        2,
        "Copy should duplicate the active map into a second custom map"
    );

    // Removing the copied custom map drops the custom count back to 1.
    settle_jobs(&mut harness, "before Remove drum map");
    harness.get_by_label("Remove drum map").click();
    harness.run_steps(3);
    harness.get_by_label("Yes, remove").click();
    harness.run_steps(3);
    assert_eq!(harness.state().drum_view.as_ref().unwrap().maps.iter().filter(|m| !m.builtin).count(), 1, "Remove should delete the active custom map");

    // Selecting a built-in preset switches back and disables Remove.
    let builtin_name = dawsu_hitsounding::drums::DEFAULT_OSU_KIT_NAME;
    settle_jobs(&mut harness, "before choosing the built-in kit");
    harness.get_by_label(builtin_name).click();
    harness.run_steps(3);
    let view = harness.state().drum_view.as_ref().unwrap();
    assert_eq!(view.name, builtin_name);
    let remove_node = harness.get_by_label("Remove drum map");
    assert!(remove_node.accesskit_node().is_disabled(), "Remove button must be disabled when a built-in preset is active");
}

#[test]
fn drum_map_setup_grip_drag_reorders_rows_and_mute_syncs_across_reopen() {
    let scratch = Scratch::new("kittest-drum-map-drag-persist");
    let map_path = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Drum Drag (Tests) [Test].osu");

    let (reordered_first_name, reordered_second_name, muted_row_name) = {
        let mut harness = build_harness(&scratch);
        open_copied_map(&mut harness, map_path.clone());

        harness.get_by_label("Drums").click();
        harness.run_steps(3);
        harness.get_by_label("Drums").click();
        harness.run_steps(3);

        settle_jobs(&mut harness, "before the grip drag");
        let initial_rows = harness.state().drum_view.as_ref().unwrap().rows.clone();
        assert!(initial_rows.len() >= 4, "kit should have at least 4 rows");
        let first_name = initial_rows[0].name.clone();
        let second_name = initial_rows[1].name.clone();

        // Drag row 0's leading grip handle past row 2's midpoint and release -> row 0 moves to index 2.
        let start = harness.state().drum_ui.setup_ui.grip_rects[0].center();
        let row2 = harness.state().drum_ui.setup_ui.row_rects[2];
        let drop_target = egui::pos2(start.x, row2.bottom() - 2.0);

        harness.input_mut().events.push(egui::Event::PointerMoved(start));
        harness.step();
        harness.input_mut().events.push(egui::Event::PointerButton {
            pos: start,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        });
        harness.run_steps(2);
        assert_eq!(harness.state().drum_ui.setup_ui.drag_from, Some(0), "pressing on row 0 grip should start drag");

        harness.input_mut().events.push(egui::Event::PointerMoved(drop_target));
        harness.run_steps(2);
        harness.input_mut().events.push(egui::Event::PointerButton {
            pos: drop_target,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        });
        harness.run_steps(3);

        let after_drag = harness.state().drum_view.as_ref().unwrap().rows.clone();
        assert_eq!(after_drag[0].name, second_name, "row 1 should shift up to index 0");
        assert_eq!(after_drag[2].name, first_name, "dragged row 0 should land at index 2");

        // Toggle inline Mute on the first assigned row (or row 0) and verify snapshot + app state.
        let target_row = after_drag.iter().find(|r| r.assigned).unwrap_or(&after_drag[0]).clone();
        let mute_label = format!("Mute {}", target_row.name);
        settle_jobs(&mut harness, "before Mute");
        harness
            .query_all_by_label(&mute_label)
            .find(|n| n.accesskit_node().role() == egui::accesskit::Role::Button)
            .expect("modal Mute button for target row")
            .click();
        harness.run_steps(3);

        let muted_after = harness.state().drum_view.as_ref().unwrap().rows.iter().find(|r| r.name == target_row.name).expect("muted row still present");
        assert!(muted_after.muted, "clicking M should mute the drum row");

        // Close modal via Done button.
        harness.get_by_label("Done").click();
        harness.run_steps(2);
        assert!(!harness.state().drum_ui.setup);

        (first_name, second_name, target_row.name)
    };

    // Reopen the same map in a fresh Harness using the same scratch data dir:
    // custom row order and muted flag must reload cleanly.
    let mut reopened = build_harness(&scratch);
    open_copied_map(&mut reopened, map_path);
    reopened.get_by_label("Drums").click();
    reopened.run_steps(3);
    reopened.get_by_label("Drums").click();
    reopened.run_steps(3);
    settle_jobs(&mut reopened, "after reopening Drum Map Setup");

    let persisted_rows = &reopened.state().drum_view.as_ref().unwrap().rows;
    assert_eq!(persisted_rows[0].name, reordered_second_name, "reordered row 0 should persist");
    assert_eq!(persisted_rows[2].name, reordered_first_name, "reordered row 2 should persist");
    assert!(persisted_rows.iter().find(|r| r.name == muted_row_name).is_some_and(|r| r.muted), "row mute state should persist across reopen");
}

#[test]
fn drum_map_setup_opens_from_hitsounds_mode_and_fits_cramped_viewport() {
    let scratch = Scratch::new("kittest-drum-map-cramped");
    let map_path = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Cramped Setup (Tests) [Test].osu");

    let mut harness = build_harness_with_size(&scratch, CRAMPED_SIZE);
    open_copied_map(&mut harness, map_path);

    // Open Drum Map Setup directly while still in Hitsounds mode (before Drums view was ever toggled).
    harness.state_mut().drum_ui.setup = true;
    harness.run_steps(3);
    assert!(harness.state().drum_ui.setup, "modal should stay open after lazy ensure_initialized");
    assert!(harness.state().app.error().is_none());

    for label in ["Drum maps", "+ New Map", "Instrument", "osu! lane", "Done"] {
        assert_label_in_viewport(&harness, label, "Drum Map Setup @ 1024x640");
    }
}

/// P2-02 S5: In note, Out note and Channel hide behind "Show MIDI columns" (off by default) and
/// come back, header and cells together, when it is ticked.
#[test]
fn drum_map_midi_columns_toggle() {
    let scratch = Scratch::new("kittest-drum-map-midi-columns");
    let map_path = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Drum Setup (Tests) [Test].osu");
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map_path);
    harness.state_mut().drum_ui.setup = true;
    harness.run_steps(3);

    for label in ["In note", "Out note", "Channel"] {
        assert!(harness.query_by_label(label).is_none(), "{label:?} is hidden by default");
    }
    assert_cells_under_headers(&harness);
    let rows = harness.state().drum_ui.setup_ui.row_rects.len();
    assert!(rows > 0, "the table has rows");
    let narrow = harness.state().drum_ui.setup_ui.row_rects[0].width();

    harness.get_by_label("Show MIDI columns").click();
    harness.run_steps(3);
    for label in ["In note", "Out note", "Channel"] {
        assert!(harness.query_by_label(label).is_some(), "{label:?} shows after ticking the box");
    }
    let wide = harness.state().drum_ui.setup_ui.row_rects[0].width();
    assert!(wide > narrow + 100.0, "the rows gain the three MIDI cells too ({narrow} -> {wide})");
    assert_cells_under_headers(&harness);
}

/// The Mute and Listen cells sit centred under their headers, so the header and the row cells
/// stay in step (Listen comes after the optional MIDI columns).
fn assert_cells_under_headers(harness: &egui_kittest::Harness<'_, crate::Native>) {
    use egui_kittest::kittest::By;
    for (header, cell) in [("Mute", "Mute "), ("Listen", "Audition ")] {
        let head = harness.get_by_label(header).rect().center().x;
        let row = harness.state().drum_ui.setup_ui.row_rects[0];
        let first = harness
            .query_all(By::new().label_contains(cell))
            .map(|n| n.rect().center())
            .find(|c| row.contains(*c))
            .unwrap_or_else(|| panic!("no {cell:?} cell in the first table row"))
            .x;
        assert!((head - first).abs() <= 2.0, "{header:?} header at x={head}, cell at x={first}");
    }
}

/// PL-FINDING-1: in Drums, dragging a timeline lane header reorders the drum map rows, as the
/// setup table's grip does, across sample sets (drum rows have no folders).
#[test]
fn drums_lane_header_drag_reorders_drum_rows() {
    let scratch = Scratch::new("kittest-drum-header-reorder");
    let map_path = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Drum Header (Tests) [Test].osu");
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map_path);
    harness.get_by_label("Drums").click();
    harness.run_steps(3);
    assert!(harness.state().drum_view.as_ref().is_some_and(|v| v.enabled) && !harness.state().drum_ui.setup);
    let lane_names = |h: &egui_kittest::Harness<'_, crate::Native>| h.state().lanes.rows.iter().map(|r| r.name.clone()).collect::<Vec<_>>();
    let before = lane_names(&harness);
    assert!(before.len() >= 3, "need three drum rows on the timeline, got {before:?}");
    let (from, to) = {
        let rects = &harness.state().view.header_rects;
        let r0 = rects[0].1;
        let r2 = rects[2].1;
        (egui::pos2(r0.left() + 20.0, r0.center().y), egui::pos2(r0.left() + 20.0, r2.bottom() - 2.0))
    };
    harness.input_mut().events.push(egui::Event::PointerMoved(from));
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(2);
    harness.input_mut().events.push(egui::Event::PointerMoved(to));
    harness.run_steps(2);
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(4);
    let after = lane_names(&harness);
    assert_eq!(after[0], before[1], "row 1 moves up: {before:?} -> {after:?}");
    assert_eq!(after[2], before[0], "dragged row lands at index 2: {before:?} -> {after:?}");
}

/// PL-FINDING-4: Alt+K turns Musical Typing on in Hitsounds; A S D … then play the visible rows
/// top-down (the row becomes the active lane) without Tap record armed, and record nothing.
#[test]
fn alt_k_musical_typing_plays_visible_rows_in_hitsounds() {
    let scratch = Scratch::new("kittest-hs-musical-typing");
    let map_path = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Typing (Tests) [Test].osu");
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map_path);
    harness.run_steps(3);
    assert!(!harness.state().app.tap_recording_armed());
    let third = {
        let s = harness.state();
        let visible: Vec<usize> = s
            .lanes
            .header
            .iter()
            .filter_map(|h| match h {
                crate::lanes::HeaderRow::Lane(i) => Some(s.lanes.rows[*i].scene_row),
                _ => None,
            })
            .collect();
        assert!(visible.len() >= 3, "need three visible lanes, got {visible:?}");
        visible[2]
    };
    harness.key_press(egui::Key::D);
    harness.run_steps(2);
    assert_ne!(harness.state().app.active_lane(), third, "D alone must not tap while typing is off");
    harness.key_press_modifiers(egui::Modifiers::ALT, egui::Key::K);
    harness.run_steps(2);
    harness.key_press(egui::Key::D);
    harness.run_steps(2);
    assert_eq!(harness.state().app.active_lane(), third, "D plays the third visible row");
    assert_eq!(harness.state().app.tap_recorded_count(), 0, "unarmed typing records nothing");
}

/// R-P2-FU-TYPING-UI: while Musical Typing is on in Hitsounds/Drums, the status bar shows a lit
/// "Typing" chip; a click on it or Alt+K ends the mode, and Keysounds mode turns it off.
#[test]
fn musical_typing_chip_shows_state_and_keysounds_turns_it_off() {
    let scratch = Scratch::new("kittest-hs-typing-chip");
    let map_path = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Typing Chip (Tests) [Test].osu");
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map_path);
    harness.run_steps(3);
    let chip =
        |h: &egui_kittest::Harness<'_, crate::Native>| h.query_by_role_and_label(egui::accesskit::Role::Button, "Typing").map(|n| n.accesskit_node().toggled());
    assert_eq!(chip(&harness), None, "no chip while typing is off");
    harness.key_press_modifiers(egui::Modifiers::ALT, egui::Key::K);
    harness.run_steps(2);
    assert!(harness.state().musical_typing);
    assert_eq!(chip(&harness), Some(Some(egui::accesskit::Toggled::True)), "Alt+K shows the lit chip");
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Typing").click();
    harness.run_steps(2);
    assert!(!harness.state().musical_typing, "a click on the chip ends typing");
    assert_eq!(chip(&harness), None, "the chip goes with it");
    harness.key_press_modifiers(egui::Modifiers::ALT, egui::Key::K);
    harness.run_steps(2);
    assert!(harness.state().musical_typing, "Alt+K turns it back on");
    harness.state_mut().keys_mode = true;
    harness.run_steps(3);
    assert!(!harness.state().musical_typing, "Keysounds mode turns Hitsounds typing off");
}

/// A 16-bit mono WAV of `n` samples at `level`.
fn smoke_wav(n: usize, level: i16) -> Vec<u8> {
    let data = (n * 2) as u32;
    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&44_100u32.to_le_bytes());
    out.extend_from_slice(&88_200u32.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    for _ in 0..n {
        out.extend_from_slice(&level.to_le_bytes());
    }
    out
}

/// Issue #129 S4: a seeded sample preset shows in Drum Map Setup's "Sample presets" section with
/// its size; Apply runs on the worker, shows a spinner meanwhile, and ends with a status line.
#[test]
fn drum_map_setup_applies_a_seeded_sample_preset() {
    applies_a_seeded_sample_preset("kittest-drum-map-sample-presets", true);
}

/// View > Open drum map… opens Drum Map Setup while still in Hitsounds mode (lib.rs, `Ask::Window`):
/// the presets still fit the drum rows and Apply still finds them.
#[test]
fn drum_map_setup_from_hitsounds_mode_applies_a_seeded_sample_preset() {
    applies_a_seeded_sample_preset("kittest-drum-map-sample-presets-hs", false);
}

/// Writes the "Smoke kit" sample preset into the scratch data folder; returns its id and the
/// label the Sample presets list shows for it.
fn seed_smoke_preset(scratch: &Scratch) -> (String, String) {
    use dawsu_hitsounding::drums::{DrumAudio, DrumMap, DrumRow, write_dawsudrum};
    // One sample for each hit sound of each set, so the preset fits whatever rows the kit has.
    let mut rows = Vec::new();
    let mut audio = Vec::new();
    for (i, set) in ["normal", "soft", "drum"].into_iter().enumerate() {
        for (j, sound) in ["hitnormal", "hitwhistle", "hitfinish", "hitclap"].into_iter().enumerate() {
            let key = format!("Skin|{set}-{sound}");
            let n = (i * 4 + j) as u64;
            rows.push(DrumRow {
                id: format!("e1000000-0000-4000-8000-{n:012x}"),
                name: format!("{set} {sound}"),
                lane: None,
                slot: Some(key.clone()),
                midi_note: None,
                choke_group: None,
                input_note: None,
                midi_channel: None,
                strength: None,
                input_velocity: None,
                snap_divisor: None,
                muted: false,
                kind: dawsu_hitsounding::drums::DrumKind::Other,
                color: None,
            });
            audio.push(DrumAudio { lane: key.clone(), slot: key, bytes: smoke_wav(64 + n as usize, 1000 + n as i16) });
        }
    }
    let id = "e2000000-0000-4000-8000-000000000001";
    let preset = DrumMap { id: id.into(), name: "Smoke kit".into(), rows, audio };
    let dir = scratch.path("data").join("drum-maps").join("sample-presets");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(format!("{id}.dawsudrum"));
    std::fs::write(&file, write_dawsudrum(&preset).unwrap()).unwrap();
    let label = format!("Smoke kit ({})", crate::drum_setup::drum_setup_presets::size_label(std::fs::metadata(&file).unwrap().len()));
    (id.to_string(), label)
}

fn applies_a_seeded_sample_preset(scratch_name: &str, via_drums_mode: bool) {
    let scratch = Scratch::new(scratch_name);
    let map_path = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Sample Presets (Tests) [Test].osu");
    let (_, label) = seed_smoke_preset(&scratch);

    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map_path);
    if via_drums_mode {
        // Enter Drums mode, then open Drum Map Setup, as a user does.
        harness.get_by_label("Drums").click();
        harness.run_steps(3);
        harness.get_by_label("Drums").click();
        harness.run_steps(3);
    } else {
        // Through the menu: View > Open drum map… (lib.rs, `Ask::Window("drumMap")`).
        super::click_menu_item(&mut harness, "View", "Open drum map…");
        harness.run_steps(3);
        assert!(!harness.state().drum_view.as_ref().is_some_and(|v| v.enabled), "still in Hitsounds mode");
    }
    assert!(harness.state().drum_ui.setup);
    // The list is read on the worker when the window opens.
    for _ in 0..400 {
        harness.run_steps(1);
        if harness.query_by_label(&label).is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    for text in ["Sample presets", "Apply", "Delete", "Save samples as preset…", label.as_str()] {
        assert!(harness.query_all_by_label(text).next().is_some(), "Drum Map Setup should display {text:?}");
    }
    assert!(harness.get_by_label("Apply").accesskit_node().is_disabled(), "Apply waits for a choice");

    harness.get_by_label(&label).click();
    harness.run_steps(2);
    harness.get_by_label("Apply").click();
    harness.run_steps(1);
    settle_jobs(&mut harness, "after Apply");
    harness.run_steps(2);
    let status = harness.state().drum_ui.setup_ui.presets.status.clone();
    let status = status.expect("Apply reports").expect("Apply succeeds");
    assert!(status.starts_with("Applied "), "{status}");
    assert!(harness.query_by_label(&status).is_some(), "the status line shows {status:?}");
    assert!(harness.state().app.error().is_none());

    // Save samples as preset… puts the keyboard in its name field; Escape cancels it.
    // The section sits low in the scrolling left pane: click it through accesskit.
    harness.get_by_label("Save samples as preset…").click_accesskit();
    harness.run_steps(3);
    assert!(harness.query_by_label("Save samples as preset…").is_none(), "the name field replaces the button");
    assert!(harness.ctx.memory(|m| m.focused()).is_some(), "the name field takes focus");
    harness.key_press(egui::Key::Escape);
    harness.run_steps(3);
    assert!(harness.query_by_label("Save samples as preset…").is_some(), "Escape cancels the name field");
    assert!(harness.state().drum_ui.setup, "Escape in the field leaves Drum Map Setup open");
}

/// GATE-7 follow-up (UI side of `crates/dawsu-application/tests/stale_job_status.rs`): a Delete
/// that finishes after Drum Map Setup closes leaves its status in the app unread. Reopening the
/// window lists the presets again (Refresh) before it reads a job result, and the closed window's
/// state is reset, so the old "Deleted sample preset" line never shows. Fails if
/// `PresetsUi::reset` stops clearing `refreshed`, or if `presets_section` reads the job result
/// before it sends Refresh.
#[test]
fn reopened_drum_map_setup_does_not_show_a_closed_windows_preset_status() {
    use dawsu_application::drum_view_presets::PresetAction;
    let scratch = Scratch::new("kittest-drum-map-stale-preset-status");
    let map_path = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Stale Preset Status (Tests) [Test].osu");
    let (id, label) = seed_smoke_preset(&scratch);
    let preset_file = scratch.path("data").join("drum-maps").join("sample-presets").join(format!("{id}.dawsudrum"));

    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map_path);
    super::click_menu_item(&mut harness, "View", "Open drum map…");
    harness.run_steps(3);
    assert!(harness.state().drum_ui.setup, "Drum Map Setup opens");
    settle_jobs(&mut harness, "after opening Drum Map Setup");
    harness.run_steps(2);
    assert!(harness.query_by_label(&label).is_some(), "the seeded preset is listed");

    // The user picks the preset, asks to delete it and confirms. A worker job can finish inside
    // the frame that started it, so the test cannot win the race between "Yes, delete" and Done
    // through clicks; it closes the window first and then sends the same Delete the confirm
    // button sends, so the job finishes while the window is closed and its status stays unread.
    harness.get_by_label(&label).click_accesskit();
    harness.run_steps(2);
    // "Delete" also names a row button in the sound table: take the last one (the presets section
    // sits below the drum map list).
    let delete = harness
        .query_all_by_label("Delete")
        .rfind(|n| n.accesskit_node().role() == egui::accesskit::Role::Button && !n.accesskit_node().is_disabled())
        .expect("Delete button");
    delete.click_accesskit();
    harness.run_steps(2);
    assert!(harness.query_by_label("Yes, delete").is_some(), "Delete asks to confirm");
    harness.get_by_label("Done").click_accesskit();
    harness.run_steps(2);
    assert!(!harness.state().drum_ui.setup, "Done closes Drum Map Setup");
    {
        let native = harness.state_mut();
        crate::drum_setup::drum_setup_presets::send(&mut native.app, &mut native.drums, &mut native.drum_ui.setup_ui.presets, PresetAction::Delete { id });
    }
    assert!(harness.state().app.sample_preset_job_running(), "the Delete job runs");
    settle_jobs(&mut harness, "after Delete with the window closed");
    harness.run_steps(2);
    assert!(!preset_file.exists(), "the Delete job ran while the window was closed");
    assert!(harness.state().drum_ui.setup_ui.presets.status.is_none(), "a closed window reads no job status");

    // Reopen: the window lists again and shows no status from the closed window's job.
    super::click_menu_item(&mut harness, "View", "Open drum map…");
    harness.run_steps(3);
    assert!(harness.state().drum_ui.setup, "Drum Map Setup opens again");
    settle_jobs(&mut harness, "after reopening Drum Map Setup");
    harness.run_steps(2);
    let status = harness.state().drum_ui.setup_ui.presets.status.clone();
    assert!(status.is_none(), "the reopened window must not show the closed window's Delete status: {status:?}");
    assert!(harness.query_by_label_contains("Deleted sample preset").is_none(), "no stale Delete status line");
}

struct SilentDrumProcessor;
impl dawsu_application::drum_vst::DrumBlockProcessor for SilentDrumProcessor {
    fn process_block(&mut self, _sample_rate: f64, _events: &[dawsu_application::drum_vst::ShmEvent], left: &mut [f32], right: &mut [f32]) -> bool {
        left.fill(0.0);
        right.fill(0.0);
        true
    }
}

/// Opens a copy of the synthetic map with a silent "GGD P5" Drum VST3 live and its kit built,
/// with Drum Map Setup open.
fn harness_with_a_drum_vst_kit<'a>(scratch: &Scratch, file_name: &str) -> egui_kittest::Harness<'a, crate::Native> {
    let map_path = copy_fixture_map(scratch, "synthetic/custom-samples-and-edges.osu", file_name);
    let mut harness = build_harness(scratch);
    open_copied_map(&mut harness, map_path);
    harness.get_by_label("Drums").click();
    harness.run_steps(3);
    settle_jobs(&mut harness, "before building the VST kit");
    {
        let native = harness.state_mut();
        let (handle, _source) = dawsu_application::drum_vst::DrumVstLiveHandle::new(
            "vst-smoke".into(),
            "GGD P5".into(),
            "GGD P5.vst3".into(),
            None,
            true,
            Box::new(SilentDrumProcessor),
        );
        let doc_path = native.app.document().expect("a map is open").path.clone();
        native.app.install_drum_vst_for_test(handle);
        native
            .drums
            .build_from_instrument(&mut native.app, &doc_path, Some("GGD P5"), false, Some(true), false)
            .unwrap_or_else(|e| panic!("build the GGD P5 kit: {e}"));
    }
    harness.run_steps(2);
    harness.get_by_label("Drums").click();
    harness.run_steps(3);
    assert!(harness.state().drum_ui.setup, "Drum Map Setup is open");
    assert!(harness.state().app.drum_vst().is_some_and(|v| v.is_enabled()), "the Drum VST3 is live");
    harness
}

/// The index of the Kick row in the drum view.
fn kick_row(harness: &egui_kittest::Harness<'_, crate::Native>) -> usize {
    harness.state().drum_view.as_ref().unwrap().rows.iter().find(|r| r.name.eq_ignore_ascii_case("kick")).expect("a Kick row").index
}

#[test]
fn kick_audition_velocity_is_separate_from_song_edits() {
    let scratch = Scratch::new("kittest-drum-strength");
    let mut h = harness_with_a_drum_vst_kit(&scratch, "dawsu! - Strength (Tests) [Test].osu");
    let version = h.state().app.document().unwrap().composer.history.version();
    let pos = h.get_by_label("Audition Kick").rect().center();
    h.event(egui::Event::PointerMoved(pos));
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Secondary, pressed, modifiers: egui::Modifiers::NONE });
        h.step();
    }
    h.run_steps(3);
    h.get_by_label("Preview at 100").click();
    h.run_steps(2);
    h.event(egui::Event::PointerMoved(pos));
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Secondary, pressed, modifiers: egui::Modifiers::NONE });
        h.step();
    }
    h.run_steps(3);
    h.get_by_label("Use for this row").click();
    h.run_steps(2);
    let json = h.state().app.saved_drum_map().0.unwrap();
    let map = dawsu_hitsounding::drums::read_dawsudrum(json).unwrap();
    assert_eq!(map.rows[kick_row(&h)].strength, Some(100));
    h.run_steps(2);
    assert_eq!(h.state().app.document().unwrap().composer.history.version(), version);
}

/// R-DRUM-OSU-SOUND: with a Drum VST3 kit live, the osu! lane picker still offers every osu!
/// hitsound, and picking soft-hitwhistle for the Kick row (on drum-hitnormal) assigns it there.
#[test]
fn drum_map_setup_picks_an_osu_hitsound_with_a_drum_vst_live() {
    let scratch = Scratch::new("kittest-drum-osu-target");
    let mut harness = harness_with_a_drum_vst_kit(&scratch, "dawsu! - Drum Target (Tests) [Test].osu");
    let kick = kick_row(&harness);
    settle_jobs(&mut harness, "before picking the osu! hitsound");
    // Owner 2026-12-08: the kit makes no vst-drum-* lane; the Kick row starts on drum-hitnormal.
    assert_eq!(harness.state().drum_view.as_ref().unwrap().rows[kick].lane_key.as_deref(), Some("Skin|drum-hitnormal"));
    harness.get_by_value("drum-hitnormal").click();
    harness.run_steps(2);
    // The osu! hitsound section comes first in the picker, above the lanes this map shows.
    let target = harness.query_all_by_label("soft-hitwhistle").next().expect("the picker offers soft-hitwhistle");
    assert!(!target.accesskit_node().is_disabled(), "the osu! hitsound picker is enabled with the VST3 live");
    target.click();
    harness.run_steps(3);
    let view = harness.state().drum_view.as_ref().unwrap();
    let row = &view.rows[kick];
    assert!(row.assigned, "the Kick row is assigned: {:?}", row.lane_key);
    assert_eq!(row.lane_key.as_deref(), Some("Skin|soft-hitwhistle"));
}

/// The timeline lanes colored `hex` in the current scene.
fn lanes_colored(native: &crate::Native, hex: &str) -> usize {
    let Some(scene) = native.scene.as_ref() else { return 0 };
    let Some(layout) = scene.lane_layout.as_ref() else { return 0 };
    scene.lanes.iter().filter(|l| layout.lane_colour(&l.colour_key).is_some_and(|c| c.eq_ignore_ascii_case(hex))).count()
}

/// R-DRUM-KIT-COLORS (was R-DRUM-OSU-SOUND item 10): a drum row's color swatch sets the
/// instrument's own color in the drum map, and its Drums view lane shows it. The osu! lane's own
/// color (Ctrl+Alt+wheel) is left as it was.
#[test]
fn drum_map_setup_color_swatch_sets_the_instrument_color() {
    let scratch = Scratch::new("kittest-drum-lane-color");
    let map_path = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Drum Color (Tests) [Test].osu");
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map_path);
    harness.get_by_label("Drums").click();
    harness.run_steps(3);
    harness.get_by_label("Drums").click();
    harness.run_steps(3);
    settle_jobs(&mut harness, "before coloring a drum");
    assert!(harness.state().drum_ui.setup, "Drum Map Setup is open");
    assert_eq!(lanes_colored(harness.state(), "#ef4444"), 0, "no lane is Coral Red yet");

    let name = harness.state().drum_view.as_ref().unwrap().rows.iter().find(|r| r.assigned).expect("an assigned drum row").name.clone();
    let swatch_label = format!("Instrument color {name}");
    let swatch = harness.get_by_label(&swatch_label);
    assert!(!swatch.accesskit_node().is_disabled(), "an assigned row's swatch is enabled");
    swatch.click();
    harness.run_steps(2);
    harness.get_by_label("Coral Red (#ef4444)").click();
    harness.run_steps(3);
    assert!(harness.state().app.error().is_none(), "{:?}", harness.state().app.error());
    let row = harness.state().drum_view.as_ref().unwrap().rows.iter().find(|r| r.name == name).expect("the colored row").clone();
    assert_eq!(row.color.as_deref(), Some("#ef4444"), "the drum map holds the instrument's color");
    assert!(harness.state().lanes.rows.iter().any(|l| l.colour.as_deref() == Some("#ef4444")), "the drum's Drums view lane is Coral Red");
    assert_eq!(lanes_colored(harness.state(), "#ef4444"), 0, "the osu! lane's own color is not changed");
    assert!(harness.state().app.saved_drum_map().0.is_some_and(|json| json.contains("#ef4444")), "the session file saves the color");
}

/// R-DRUM-KIT-COLORS fix round 2: a lane color control on a Drums view lane (color popover, lane
/// menu) sets the instrument's color, which that lane shows; on a Hitsounds view lane it still
/// sets the osu! lane color.
#[test]
fn a_lane_color_pick_on_a_drums_view_lane_changes_the_shown_color() {
    use crate::color_popover::ColorTarget;
    let scratch = Scratch::new("kittest-drum-lane-color-controls");
    let map_path = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Drum Lane Color (Tests) [Test].osu");
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map_path);
    settle_jobs(&mut harness, "after opening the map");
    let ctx = harness.ctx.clone();

    // Hitsounds view: the color popover sets the osu! lane color.
    let lane = harness.state().lanes.rows.first().expect("a Hitsounds view lane").clone();
    let target = ColorTarget::HitsoundTracks { keys: lane.member_colour_keys.clone(), label: lane.name.clone(), current: lane.colour.clone() };
    harness.state_mut().color_popover.open_at(&ctx, egui::pos2(300.0, 200.0), target);
    harness.run_steps(2);
    harness.get_by_label("Coral Red (#ef4444)").click();
    harness.run_steps(3);
    assert!(lanes_colored(harness.state(), "#ef4444") > 0, "a Hitsounds view lane takes the osu! lane color");

    harness.get_by_label("Drums").click();
    harness.run_steps(3);
    settle_jobs(&mut harness, "after entering the Drums view");
    assert!(harness.state().drum_view.as_ref().is_some_and(|v| v.enabled), "the Drums view is on");
    let name = harness.state().drum_view.as_ref().unwrap().rows.iter().find(|r| r.assigned).expect("an assigned drum row").name.clone();
    let drum_lane = |native: &crate::Native| native.lanes.rows.iter().find(|l| l.name == name).expect("the drum's Drums view lane").clone();
    let row_color = |native: &crate::Native| native.drum_view.as_ref().unwrap().rows.iter().find(|r| r.name == name).and_then(|r| r.color.clone());

    // The color popover on the drum's lane: the lane shows the pick, the osu! lane color stays.
    let lane = drum_lane(harness.state());
    let target = ColorTarget::HitsoundTracks { keys: lane.member_colour_keys.clone(), label: lane.name.clone(), current: lane.colour.clone() };
    harness.state_mut().color_popover.open_at(&ctx, egui::pos2(300.0, 200.0), target);
    harness.run_steps(2);
    harness.get_by_label("Tangerine (#f97316)").click();
    harness.run_steps(3);
    assert!(harness.state().app.error().is_none(), "{:?}", harness.state().app.error());
    assert_eq!(row_color(harness.state()).as_deref(), Some("#f97316"), "the pick is the instrument's color");
    assert_eq!(drum_lane(harness.state()).colour.as_deref(), Some("#f97316"), "the Drums view lane shows the pick");
    assert_eq!(lanes_colored(harness.state(), "#f97316"), 0, "the hidden osu! lane color is not changed");

    // The lane menu's Lane color… dialog does the same.
    let map = harness.state().app.document().unwrap().path.clone();
    let lane = drum_lane(harness.state());
    {
        let native = harness.state_mut();
        native.lane_menu.colour_instrument = native.drums.instrument_color_of_colour_keys(&native.app, native.scene.as_ref(), &lane.member_colour_keys);
        native.lane_menu.colour = Some((map, lane.member_colour_keys.clone(), lane.name.clone()));
    }
    assert_eq!(harness.state().lane_menu.colour_instrument, Some(Some("#f97316".into())), "the dialog knows the instrument's color");
    // The modal settles its position over the first frames.
    harness.run_steps(4);
    assert!(harness.query_by_label_contains(&format!("Instrument color · {name}")).is_some(), "the dialog names the instrument color");
    assert!(harness.query_by_label_contains("Propagates to non-overridden notes").is_none(), "no osu! lane hint on a drum lane");
    harness.get_by_label("Amber (#f59e0b)").click();
    harness.run_steps(3);
    assert!(harness.state().app.error().is_none(), "{:?}", harness.state().app.error());
    assert_eq!(row_color(harness.state()).as_deref(), Some("#f59e0b"), "the lane menu's pick is the instrument's color");
    assert_eq!(drum_lane(harness.state()).colour.as_deref(), Some("#f59e0b"), "the Drums view lane shows the lane menu's pick");
    assert_eq!(lanes_colored(harness.state(), "#f59e0b"), 0);

    // Several picked drum lanes at once: each instrument takes the color.
    let drums: Vec<_> = harness.state().drum_view.as_ref().unwrap().rows.iter().filter(|r| r.assigned).map(|r| r.name.clone()).take(2).collect();
    let picked: Vec<_> = harness.state().lanes.rows.iter().filter(|l| drums.contains(&l.name)).cloned().collect();
    assert_eq!(picked.len(), 2, "two drum lanes to pick");
    let keys = picked.iter().flat_map(|l| l.member_colour_keys.clone()).collect();
    harness.state_mut().color_popover.open_at(&ctx, egui::pos2(300.0, 200.0), ColorTarget::HitsoundTracks { keys, label: "2 lanes".into(), current: None });
    harness.run_steps(2);
    harness.get_by_label("Gold (#eab308)").click();
    harness.run_steps(3);
    let shown: Vec<_> = harness.state().lanes.rows.iter().filter(|l| drums.contains(&l.name)).map(|l| l.colour.clone()).collect();
    assert_eq!(shown, [Some("#eab308".to_string()), Some("#eab308".to_string())], "both picked drum lanes show the pick");
    assert_eq!(lanes_colored(harness.state(), "#eab308"), 0);
}

/// R-DRUM-KIT-COLORS fix round 3: Ctrl+Alt+wheel over a Drums view lane's header sets the
/// instrument's color, and the track header's Reset lane color clears only that color: the osu!
/// lane color (the Hitsounds view's) stays.
#[test]
fn ctrl_alt_wheel_and_reset_on_a_drums_view_lane_change_only_the_instrument_color() {
    let scratch = Scratch::new("kittest-drum-lane-wheel-reset");
    let map_path = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Drum Lane Wheel (Tests) [Test].osu");
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map_path);
    harness.get_by_label("Drums").click();
    harness.run_steps(3);
    settle_jobs(&mut harness, "after entering the Drums view");
    assert!(harness.state().drum_view.as_ref().is_some_and(|v| v.enabled), "the Drums view is on");
    let name = harness.state().drum_view.as_ref().unwrap().rows.iter().find(|r| r.assigned).expect("an assigned drum row").name.clone();
    let row_color = |native: &crate::Native| native.drum_view.as_ref().unwrap().rows.iter().find(|r| r.name == name).and_then(|r| r.color.clone());
    let lane_index = harness.state().lanes.rows.iter().position(|l| l.name == name).expect("the drum's Drums view lane");
    let lane = harness.state().lanes.rows[lane_index].clone();
    // An osu! lane color set before (in the Hitsounds view): it must stay through both controls.
    harness.state_mut().app.set_lanes_color(&lane.member_colour_keys, Some("#010203")).unwrap();
    harness.run_steps(2);
    let osu_lane_colored = lanes_colored(harness.state(), "#010203");
    assert!(osu_lane_colored > 0, "the osu! lane color is set");

    // Ctrl+Alt+wheel over the lane's header.
    let header = harness.state().view.header_rects.iter().find(|(i, _)| *i == lane_index).expect("the lane's header").1;
    harness.input_mut().events.push(egui::Event::PointerMoved(header.center()));
    harness.step();
    let modifiers = egui::Modifiers::CTRL.plus(egui::Modifiers::COMMAND).plus(egui::Modifiers::ALT);
    harness.input_mut().events.push(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: egui::vec2(0.0, -1.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers,
    });
    harness.run_steps(3);
    assert!(harness.state().app.error().is_none(), "{:?}", harness.state().app.error());
    let picked = row_color(harness.state()).expect("Ctrl+Alt+wheel sets the instrument's color");
    let shown = harness.state().lanes.rows.iter().find(|l| l.name == name).and_then(|l| l.colour.clone());
    assert_eq!(shown.as_deref(), Some(picked.as_str()), "the Drums view lane shows the wheel's color");
    assert_eq!(lanes_colored(harness.state(), "#010203"), osu_lane_colored, "the wheel does not change the osu! lane color");

    // Track header: Reset lane color on the active drum lane.
    harness.state_mut().app.set_active_lane(lane.scene_row);
    harness.run_steps(2);
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Track presets").click();
    harness.run_steps(2);
    harness.get_by_label("Reset lane color").click();
    harness.run_steps(3);
    assert!(harness.state().app.error().is_none(), "{:?}", harness.state().app.error());
    assert_eq!(row_color(harness.state()), None, "Reset clears the instrument's color");
    assert_eq!(lanes_colored(harness.state(), "#010203"), osu_lane_colored, "Reset does not change the osu! lane color");
}

/// R-DRUM-DEFAULTS-SETUP: "Drum sound defaults…" opens its window over Drum Map Setup, a picker
/// changes a default (kept in preferences), Apply reports, and Escape closes only that window.
#[test]
fn drum_sound_defaults_window_changes_a_default() {
    let scratch = Scratch::new("kittest-drum-sound-defaults");
    let map_path = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Drum Defaults (Tests) [Test].osu");
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map_path);
    harness.state_mut().drum_ui.setup = true;
    harness.run_steps(3);
    settle_jobs(&mut harness, "after opening Drum Map Setup");

    // The button sits low in the scrolling left pane: click it through accesskit.
    harness.get_by_label("Drum sound defaults…").click_accesskit();
    harness.run_steps(3);
    assert!(harness.state().drum_ui.setup_ui.defaults.open, "the window opens");
    assert!(harness.query_by_label("Reset to dawsu! defaults").is_some());

    // The Kick is the first sound and shows the dawsu! default; the window is drawn last.
    harness
        .query_all_by(|n| n.role() == egui::accesskit::Role::ComboBox && n.value().as_deref() == Some("drum-hitnormal"))
        .last()
        .expect("the Kick picker shows drum-hitnormal")
        .click();
    harness.run_steps(2);
    harness.query_all_by_label("normal-hitnormal").last().expect("the picker offers normal-hitnormal").click();
    harness.run_steps(3);
    assert_eq!(harness.state().app.drum_sound_choices().get("kick").map(String::as_str), Some("normal-hitnormal"));
    assert!(harness.query_by_label("changed").is_some(), "the changed sound is marked");

    settle_jobs(&mut harness, "before Apply");
    harness.get_by_label("Apply to all drum maps").click();
    harness.run_steps(3);
    let status = harness.state().drum_ui.setup_ui.defaults.status.clone();
    assert!(matches!(status, Some(Ok(_))), "Apply reports: {status:?}");
    assert!(harness.state().app.error().is_none());

    harness.key_press(egui::Key::Escape);
    harness.run_steps(3);
    assert!(!harness.state().drum_ui.setup_ui.defaults.open, "Escape closes the window");
    assert!(harness.state().drum_ui.setup, "Drum Map Setup stays open");
}

/// R-DRUM-DEFAULTS-SETUP acceptance 2 through the window: with Replace off, Apply keeps a Kick row
/// the user put on soft-hitwhistle; with Replace on, "Yes, overwrite" puts it on the Kick default.
#[test]
fn drum_sound_defaults_apply_keeps_a_chosen_row_unless_replace_is_confirmed() {
    let scratch = Scratch::new("kittest-drum-defaults-replace");
    let mut harness = harness_with_a_drum_vst_kit(&scratch, "dawsu! - Drum Replace (Tests) [Test].osu");
    let kick = kick_row(&harness);
    settle_jobs(&mut harness, "before choosing the Kick's hitsound");
    {
        let native = harness.state_mut();
        let doc_path = native.app.document().expect("a map is open").path.clone();
        let whistle = dawsu_application::drum_library::drum_osu_target(dawsu_foundation::SampleSet::Soft, dawsu_foundation::Hitsound::Whistle, 0);
        let key = native.app.ensure_drum_target_lane(&whistle).expect("the soft-hitwhistle lane");
        let assign = dawsu_application::drum_view::DrumMapAction::AssignRow { row_index: kick, lane_key: Some(key) };
        native.drums.apply_action_and_sync(&mut native.app, &doc_path, assign).unwrap_or_else(|e| panic!("assign the Kick row: {e}"));
        native.app.set_drum_sound_default("kick", "normal-hitnormal").unwrap();
    }
    harness.run_steps(3);
    let kick_lane = |harness: &egui_kittest::Harness<'_, crate::Native>| harness.state().drum_view.as_ref().unwrap().rows[kick].lane_key.clone();
    assert_eq!(kick_lane(&harness).as_deref(), Some("Skin|soft-hitwhistle"), "the user's choice");

    harness.get_by_label("Drum sound defaults…").click_accesskit();
    harness.run_steps(3);
    assert!(harness.state().drum_ui.setup_ui.defaults.open, "the window opens");
    settle_jobs(&mut harness, "before Apply");
    harness.get_by_label("Apply to all drum maps").click_accesskit();
    harness.run_steps(3);
    let status = harness.state().drum_ui.setup_ui.defaults.status.clone();
    assert!(matches!(status, Some(Ok(_))), "Apply reports: {status:?}");
    assert_eq!(kick_lane(&harness).as_deref(), Some("Skin|soft-hitwhistle"), "Replace off keeps the user's choice");

    harness.get_by_label("Replace current assignments").click_accesskit();
    harness.run_steps(2);
    assert!(harness.state().drum_ui.setup_ui.defaults.replace, "Replace is on");
    harness.get_by_label("Apply to all drum maps").click_accesskit();
    harness.run_steps(2);
    assert_eq!(kick_lane(&harness).as_deref(), Some("Skin|soft-hitwhistle"), "nothing changes before the confirmation");
    harness.get_by_label("Yes, overwrite").click_accesskit();
    harness.run_steps(3);
    assert!(harness.state().app.error().is_none(), "{:?}", harness.state().app.error());
    assert_eq!(kick_lane(&harness).as_deref(), Some("Skin|normal-hitnormal"), "Replace on overwrites it");
}

/// "Make hitsound pack from kit" must render above Drum Map Setup's modal backdrop so real pointer
/// clicks reach its controls and Cancel/Escape close only the pack dialog.
#[test]
fn vst3_pack_dialog_opens_above_drum_map_setup_and_accepts_clicks() {
    let scratch = Scratch::new("kittest-vst3-pack-modal-zorder");
    let mut harness = harness_with_a_drum_vst_kit(&scratch, "dawsu! - Pack ZOrder (Tests) [Test].osu");
    settle_jobs(&mut harness, "before opening pack dialog");

    harness.get_by_label("Save samples as preset…").click_accesskit();
    harness.run_steps(3);
    assert!(harness.state().drum_ui.pack.is_some(), "pack dialog opens");

    // Real pointer click on Cancel must hit the pack dialog, not Drum Map Setup's backdrop behind it.
    harness.query_all_by_label("Cancel").last().expect("Cancel button in pack dialog").click();
    harness.run_steps(3);
    assert!(harness.state().drum_ui.pack.is_none(), "clicking Cancel closes the pack dialog");
    assert!(harness.state().drum_ui.setup, "Drum Map Setup stays open after cancelling pack dialog");

    // Re-open, change Kick's sound via real pointer click, and close with Escape.
    harness.get_by_label("Save samples as preset…").click_accesskit();
    harness.run_steps(3);
    assert!(harness.state().drum_ui.pack.is_some());
    harness
        .query_all_by(|n| n.role() == egui::accesskit::Role::ComboBox && n.value().as_deref() == Some("drum-hitnormal"))
        .last()
        .expect("Kick sound ComboBox in pack dialog")
        .click();
    harness.run_steps(2);
    harness.query_all_by_label("soft-hitclap").last().expect("soft-hitclap option").click();
    harness.run_steps(2);
    assert_eq!(
        harness.state().drum_ui.pack.as_ref().unwrap().rows[0].target,
        Some(dawsu_foundation::SampleIdentity::Standard {
            set: dawsu_foundation::SampleSet::Soft,
            sound: dawsu_foundation::Sound::Hit(dawsu_foundation::Hitsound::Clap),
            index: dawsu_foundation::CustomIndex::new(1),
        }),
        "pointer click changes the pack row's target sound"
    );

    harness.key_press(egui::Key::Escape);
    harness.run_steps(3);
    assert!(harness.state().drum_ui.pack.is_none(), "Escape closes only the pack dialog");
    assert!(harness.state().drum_ui.setup, "Drum Map Setup stays open on Escape");
}

/// The pack maker with the Sample Editor inside: a group edit reaches every sound, Cancel hands
/// the Sample Editor back, and the map is never touched.
#[test]
fn vst3_pack_dialog_group_edits_in_the_sample_editor() {
    use dawsu_application::bounce_plan::vst3_pack::PackNormalizeMode;
    let scratch = Scratch::new("kittest-vst3-pack-sample-editor");
    let mut harness = harness_with_a_drum_vst_kit(&scratch, "dawsu! - Pack Editor (Tests) [Test].osu");
    settle_jobs(&mut harness, "before opening pack dialog");
    let version = harness.state().app.document().unwrap().composer.history.version();
    let lane = harness.state().app.document().unwrap().composer.lanes.iter().position(|_| true).unwrap();
    let lane_open = harness.state_mut().app.open_sample_editor_for_lane(lane).is_ok();

    harness.get_by_label("Save samples as preset…").click_accesskit();
    harness.run_steps(3);
    let pack = harness.state_mut().drum_ui.pack.as_mut().expect("pack dialog opens");
    let files = pack.live_plan();
    assert!(files.len() >= 2, "at least two output files in kit plan");
    for file in &files {
        let tone = (0..22_050).flat_map(|i| [0.5 * (i as f32 * 0.02).sin() * (1.0 - i as f32 / 22_050.0); 2]).collect::<Vec<f32>>();
        pack.seed_preview_cache(&file.file_name, file.render_signature(), file.layers.iter().map(|_| tone.clone()).collect());
    }
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.run_steps(4);
    assert!(harness.state().app.sample_editor_is_kit_sound());
    harness.query_all_by_role_and_label(egui::accesskit::Role::Tab, "Fades & Trim").last().expect("Fades & Trim tab").click();
    harness.run_steps(3);
    harness.query_all_by_label("Reverse").last().expect("Reverse checkbox").click();
    harness.run_steps(3);
    let plan = harness.state().drum_ui.pack.as_ref().unwrap().live_plan();
    assert!(plan.iter().all(|f| f.recipe.reverse), "every selected file is reversed");

    harness
        .query_all_by(|n| n.role() == egui::accesskit::Role::ComboBox && n.value().as_deref() == Some("Per-sample + Gain"))
        .last()
        .expect("Normalize ComboBox")
        .click();
    harness.run_steps(2);
    harness.query_all_by_label("Off").last().expect("Off normalize option").click();
    harness.run_steps(2);
    assert_eq!(harness.state().drum_ui.pack.as_ref().unwrap().export_settings.normalize_mode, PackNormalizeMode::Off);
    assert!(harness.query_by_label("Ceiling").is_none(), "Ceiling hides when Normalize is Off");

    harness.query_all_by_label("Cancel").last().expect("Cancel button").click();
    harness.run_steps(3);
    let app = &harness.state().app;
    assert!(harness.state().drum_ui.pack.is_none() && !app.sample_editor_is_kit_sound());
    assert_eq!(app.sample_editor_is_open(), lane_open, "the lane's Sample Editor is back");
    assert_eq!(app.document().unwrap().composer.history.version(), version, "the map is untouched");
}

/// Renders the pack maker to `target/mockups/pack-maker*.png` when `DAWSU_MOCKUP=pack-maker`.
#[test]
fn pack_maker_picture() {
    if !crate::mockups::wanted(crate::mockups::selector().as_deref(), "pack-maker") {
        return;
    }
    let scratch = Scratch::new("kittest-pack-maker-picture");
    for (size, name) in [(egui::vec2(1600.0, 940.0), "pack-maker"), (egui::vec2(1024.0, 700.0), "pack-maker-small")] {
        let mut harness = harness_with_a_drum_vst_kit(&scratch, &format!("dawsu! - {name} (Tests) [Test].osu"));
        harness.set_size(size);
        harness.get_by_label("Save samples as preset…").click_accesskit();
        harness.run_steps(3);
        let pack = harness.state_mut().drum_ui.pack.as_mut().expect("pack dialog opens");
        for file in pack.live_plan() {
            let tone = (0..44_100).flat_map(|i| [0.6 * (i as f32 * 0.05).sin() * (-(i as f32) / 9_000.0).exp(); 2]).collect::<Vec<f32>>();
            pack.seed_preview_cache(&file.file_name, file.render_signature(), file.layers.iter().map(|_| tone.clone()).collect());
        }
        pack.selected = (0..4).collect();
        pack.edits
            .insert(pack.live_plan()[0].file_name.clone(), dawsu_application::sample_editor::SampleEditRecipe { comp_enabled: true, ..Default::default() });
        for _ in 0..20 {
            harness.run_steps(2);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let dir = crate::mockups::gallery_dir();
        std::fs::create_dir_all(&dir).unwrap();
        harness.render().unwrap().save(dir.join(format!("{name}.png"))).unwrap();
    }
}

fn send_header_wheel(harness: &mut egui_kittest::Harness<'_, crate::Native>, pt: egui::Pos2, delta_y: f32, modifiers: egui::Modifiers) {
    harness.input_mut().events.push(egui::Event::PointerMoved(pt));
    harness.step();
    harness.input_mut().events.push(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: egui::vec2(0.0, delta_y),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers,
    });
    harness.run_steps(3);
}

#[test]
fn ctrl_alt_wheel_on_folder_header_cycles_and_persists_folder_color() {
    let scratch = Scratch::new("kittest-folder-header-wheel-color");
    let map_path = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Folder Wheel Color (Tests) [Test].osu");
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map_path);
    settle_jobs(&mut harness, "after opening the map");

    let (slot, group) = harness
        .state()
        .lanes
        .header
        .iter()
        .enumerate()
        .find_map(|(i, h)| match h {
            crate::lanes::HeaderRow::Folder { group, .. } => Some((i, group.clone())),
            _ => None,
        })
        .expect("a sample-set folder header");
    let geom = harness.state().view.drop_geom;
    let folder_pt = egui::pos2(geom.outer.left() + 60.0, geom.rows_top + (slot as f32 + 0.5) * geom.row_h);
    let swatches = crate::colour::palette();
    let ctrl_alt_raw = egui::Modifiers::CTRL.plus(egui::Modifiers::ALT);
    let ctrl_cmd_alt = egui::Modifiers::CTRL.plus(egui::Modifiers::COMMAND).plus(egui::Modifiers::ALT);

    assert_eq!(harness.state().lanes.folder_colours.get(&group), None, "folder starts uncolored");

    // Scroll down twice (testing raw CTRL+ALT as well as CTRL+COMMAND+ALT): None -> swatch[0] -> swatch[1].
    send_header_wheel(&mut harness, folder_pt, -1.0, ctrl_alt_raw);
    assert_eq!(harness.state().app.error(), None);
    assert_eq!(harness.state().lanes.folder_colours.get(&group).map(String::as_str), Some(swatches[0].as_str()));

    send_header_wheel(&mut harness, folder_pt, -1.0, ctrl_cmd_alt);
    assert_eq!(harness.state().app.error(), None);
    assert_eq!(harness.state().lanes.folder_colours.get(&group).map(String::as_str), Some(swatches[1].as_str()));
    let persisted = harness.state().app.document().and_then(|d| d.lane_layout()).and_then(|l| l.folder_colours.get(&group)).cloned();
    assert_eq!(persisted.as_deref(), Some(swatches[1].as_str()), "folder colour persists in lane layout");

    // Scroll up twice: swatch[1] -> swatch[0] -> None, then up once more wraps to last swatch.
    send_header_wheel(&mut harness, folder_pt, 1.0, ctrl_alt_raw);
    assert_eq!(harness.state().lanes.folder_colours.get(&group).map(String::as_str), Some(swatches[0].as_str()));

    send_header_wheel(&mut harness, folder_pt, 1.0, ctrl_alt_raw);
    assert_eq!(harness.state().lanes.folder_colours.get(&group), None, "scrolling up from first swatch clears folder colour");

    send_header_wheel(&mut harness, folder_pt, 1.0, ctrl_alt_raw);
    assert_eq!(harness.state().lanes.folder_colours.get(&group).map(String::as_str), Some(swatches[swatches.len() - 1].as_str()));
}

#[test]
fn ctrl_alt_wheel_in_drums_tab_cycles_assigned_and_unassigned_rows_both_directions() {
    use dawsu_application::drum_view::DrumMapAction;
    let scratch = Scratch::new("kittest-drums-tab-wheel-both");
    let map_path = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Drums Wheel Both (Tests) [Test].osu");
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map_path);
    harness.get_by_label("Drums").click();
    harness.run_steps(3);
    settle_jobs(&mut harness, "after entering Drums tab");

    // Load a fresh built-in drum map (lives in mapsets, not yet promoted to per_diff).
    {
        let native = harness.state_mut();
        let doc = native.app.document().unwrap().path.clone();
        native
            .drums
            .apply_action_and_sync(&mut native.app, &doc, DrumMapAction::LoadBuiltin { name: dawsu_hitsounding::drums::DEFAULT_OSU_KIT_NAME.into() })
            .unwrap();
    }
    harness.run_steps(3);
    let swatches = crate::colour::palette();
    let ctrl_alt_raw = egui::Modifiers::CTRL.plus(egui::Modifiers::ALT);

    // 1. Assigned drum lane on fresh built-in map: cycle down twice, up twice (back to standard_color), and up to last swatch.
    let (assigned_name, standard_color) = harness
        .state()
        .drum_view
        .as_ref()
        .unwrap()
        .rows
        .iter()
        .find(|r| r.assigned && r.color.is_none())
        .map(|r| (r.name.clone(), r.standard_color.clone()))
        .expect("an assigned drum row on the fresh built-in map");
    let lane_idx = harness.state().lanes.rows.iter().position(|l| l.name == assigned_name).expect("assigned drum lane");
    let header_rect = harness.state().view.header_rects.iter().find(|(i, _)| *i == lane_idx).expect("assigned drum header rect").1;
    let assigned_own = |n: &crate::Native| n.drum_view.as_ref().unwrap().rows.iter().find(|r| r.name == assigned_name).and_then(|r| r.color.clone());
    let assigned_shown = |n: &crate::Native| n.lanes.rows.iter().find(|l| l.name == assigned_name).and_then(|l| l.colour.clone());

    assert_eq!(assigned_own(harness.state()), None);
    assert_eq!(assigned_shown(harness.state()).as_deref(), Some(standard_color.as_str()));

    send_header_wheel(&mut harness, header_rect.center(), -1.0, ctrl_alt_raw);
    assert_eq!(harness.state().app.error(), None);
    assert_eq!(assigned_own(harness.state()).as_deref(), Some(swatches[0].as_str()));
    assert_eq!(assigned_shown(harness.state()).as_deref(), Some(swatches[0].as_str()));

    send_header_wheel(&mut harness, header_rect.center(), -1.0, ctrl_alt_raw);
    assert_eq!(assigned_own(harness.state()).as_deref(), Some(swatches[1].as_str()));
    assert_eq!(assigned_shown(harness.state()).as_deref(), Some(swatches[1].as_str()));

    send_header_wheel(&mut harness, header_rect.center(), 1.0, ctrl_alt_raw);
    assert_eq!(assigned_own(harness.state()).as_deref(), Some(swatches[0].as_str()));

    send_header_wheel(&mut harness, header_rect.center(), 1.0, ctrl_alt_raw);
    assert_eq!(assigned_own(harness.state()), None, "scrolling up from first swatch restores standard color");
    assert_eq!(assigned_shown(harness.state()).as_deref(), Some(standard_color.as_str()));

    send_header_wheel(&mut harness, header_rect.center(), 1.0, ctrl_alt_raw);
    assert_eq!(assigned_own(harness.state()).as_deref(), Some(swatches[swatches.len() - 1].as_str()));

    // 2. Unassigned HeaderRow::Drum row: show unassigned rows, add one, scroll into view if needed, then cycle down twice and up once.
    {
        let native = harness.state_mut();
        let doc = native.app.document().unwrap().path.clone();
        native.drums.apply_action_and_sync(&mut native.app, &doc, DrumMapAction::SetHideUnassigned { on: false }).unwrap();
        native.drums.apply_action_and_sync(&mut native.app, &doc, DrumMapAction::AddRow).unwrap();
    }
    harness.run_steps(3);
    let (unassigned_slot, unassigned_idx) = harness
        .state()
        .lanes
        .header
        .iter()
        .enumerate()
        .find_map(|(slot, h)| match h {
            crate::lanes::HeaderRow::Drum { index: Some(idx), .. } => Some((slot, *idx)),
            _ => None,
        })
        .expect("an unassigned HeaderRow::Drum row");
    let geom = harness.state().view.drop_geom;
    let raw_y = geom.rows_top + (unassigned_slot as f32 + 0.5) * geom.row_h;
    if raw_y >= geom.outer.bottom() {
        harness.state_mut().view.row_scroll += (raw_y - geom.outer.bottom()) + geom.row_h * 2.0;
        harness.run_steps(2);
    }
    let geom = harness.state().view.drop_geom;
    let unassigned_pt = egui::pos2(geom.outer.left() + 60.0, geom.rows_top + (unassigned_slot as f32 + 0.5) * geom.row_h);
    assert!(geom.outer.contains(unassigned_pt), "unassigned row must be visible at {unassigned_pt:?} inside {:?}", geom.outer);
    let unassigned_own = |n: &crate::Native| n.drum_view.as_ref().unwrap().rows.get(unassigned_idx).and_then(|r| r.color.clone());

    assert_eq!(unassigned_own(harness.state()), None);
    send_header_wheel(&mut harness, unassigned_pt, -1.0, ctrl_alt_raw);
    assert_eq!(harness.state().app.error(), None);
    assert_eq!(unassigned_own(harness.state()).as_deref(), Some(swatches[0].as_str()));

    send_header_wheel(&mut harness, unassigned_pt, -1.0, ctrl_alt_raw);
    assert_eq!(unassigned_own(harness.state()).as_deref(), Some(swatches[1].as_str()));

    send_header_wheel(&mut harness, unassigned_pt, 1.0, ctrl_alt_raw);
    assert_eq!(unassigned_own(harness.state()).as_deref(), Some(swatches[0].as_str()));
    assert!(harness.state().app.saved_drum_map().0.is_some_and(|json| json.contains(swatches[0].as_str())), "unassigned drum row colour persists in session");
}

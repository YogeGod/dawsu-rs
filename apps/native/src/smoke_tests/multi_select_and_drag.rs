//! Headless `egui_kittest` journeys for multi-lane drag-to-reorder and multi-file selection
//! across Add Lane and the Media Browser.

use super::sample_browser::show_library;
use super::{
    CTRL, DEFAULT_WITH_OVERVIEW, build_harness, build_harness_with_size, copy_synthetic_multi_diff, drag_via, open_copied_map, step_until, wait_imports,
};
use crate::add_lane::ADD_LANE_FILES_FOR_TEST;
use dawsu_test_support::{Scratch, wav16};
use eframe::egui;
use egui_kittest::kittest::Queryable;
use std::fs;
use std::path::Path;
use std::time::Duration;

fn write_wav(path: &Path) {
    let samples: Vec<i16> = (0..4_410).map(|i| ((i as f32 * 0.15).sin() * 12_000.0) as i16).collect();
    fs::write(path, wav16(44_100, 1, &samples)).expect("write synthetic wav");
}

fn click_at(harness: &mut egui_kittest::Harness<'_, crate::Native>, pos: egui::Pos2, modifiers: egui::Modifiers) {
    harness.input_mut().events.push(egui::Event::ModifiersChanged(modifiers));
    harness.input_mut().events.push(egui::Event::PointerMoved(pos));
    for pressed in [true, false] {
        harness.input_mut().events.push(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers });
    }
    harness.step();
    harness.input_mut().events.push(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    harness.run_steps(2);
}

#[test]
fn dragging_multiple_selected_lanes_moves_block_in_one_undo_step() {
    let scratch = Scratch::new("kittest-multi-lane-drag");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness_with_size(&scratch, DEFAULT_WITH_OVERVIEW);
    open_copied_map(&mut harness, source);
    harness.state_mut().app.reset_fresh_open_for_tests();
    harness.run_steps(2);

    // Find 3 movable non-layer lanes in the same folder group.
    let same_group: Vec<(usize, egui::Rect, String)> = {
        let s = harness.state();
        let outer_bottom = s.view.drop_geom.outer.bottom();
        let lanes = s.view.header_rects.iter().map(|&(idx, rect)| (idx, rect, &s.lanes.rows[idx]));
        let movable: Vec<_> = lanes.filter(|(_, rect, r)| !r.layer && !r.colour_key.is_empty() && rect.bottom() <= outer_bottom).collect();
        let in_group = |group| movable.iter().filter(move |(_, _, r)| r.group == group);
        let group = movable.iter().map(|(_, _, r)| r.group).find(|&g| in_group(g).count() >= 3).expect("need at least 3 movable lanes in one folder");
        in_group(group).take(3).map(|&(idx, rect, r)| (idx, rect, r.colour_key.clone())).collect()
    };
    assert_eq!(same_group.len(), 3);
    let order_before: Vec<String> = same_group.iter().map(|(_, _, k)| k.clone()).collect();

    // Select lanes 0 and 1 via click + Ctrl+click on their header strips.
    let p0 = egui::pos2(same_group[0].1.left() + 18.0, same_group[0].1.center().y);
    let p1 = egui::pos2(same_group[1].1.left() + 18.0, same_group[1].1.center().y);
    let below_2 = egui::pos2(same_group[2].1.left() + 18.0, same_group[2].1.bottom() - 4.0);

    click_at(&mut harness, p0, egui::Modifiers::NONE);
    click_at(&mut harness, p1, CTRL);
    assert!(crate::lane_select::selected_rows(&harness.state().app).len() >= 2, "two lanes must be selected");

    // Drag lane 0 down past lane 2: both selected lanes [0, 1] move together below lane 2.
    drag_via(&mut harness, p0, egui::pos2(p0.x, p0.y + 12.0), below_2);

    let after_keys: Vec<String> = {
        let s = harness.state();
        s.lanes.rows.iter().filter(|r| order_before.contains(&r.colour_key)).map(|r| r.colour_key.clone()).collect()
    };
    assert_eq!(
        after_keys,
        vec![order_before[2].clone(), order_before[0].clone(), order_before[1].clone()],
        "both selected lanes must move together after lane 2"
    );

    // One Ctrl+Z undoes the entire multi-lane reorder.
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(3);
    let undone_keys: Vec<String> = {
        let s = harness.state();
        s.lanes.rows.iter().filter(|r| order_before.contains(&r.colour_key)).map(|r| r.colour_key.clone()).collect()
    };
    assert_eq!(undone_keys, order_before, "single Undo must restore original order of both lanes");
}

#[test]
fn add_lane_modal_multi_selects_candidates_and_browses_multiple_files() {
    let scratch = Scratch::new("kittest-add-lane-multi");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    harness.run_steps(2);

    let rows_before = harness.state().lanes.rows.len();
    {
        let native = harness.state_mut();
        native.add_lane.open(&mut native.app);
    }
    harness.run_steps(3);
    assert!(harness.state().add_lane.open);

    // Candidate 0 is pre-selected; check a second candidate via Select all or clicking the second checkbox.
    let candidates = harness.state().app.lane_add_candidates();
    assert!(candidates.len() >= 2, "need at least 2 hidden candidates");
    harness.get_by_label("Select all").click();
    harness.run_steps(2);
    let expected_add = candidates.len();
    let add_label = format!("Add ({expected_add})");
    harness.get_by_label(&add_label).click();
    harness.run_steps(3);

    assert!(!harness.state().add_lane.open);
    assert_eq!(harness.state().lanes.rows.len(), rows_before + expected_add, "all checked candidate lanes must be revealed");

    // Single Undo hides all revealed lanes together.
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(3);
    assert_eq!(harness.state().lanes.rows.len(), rows_before, "single Undo must undo multi-lane Add");

    // Now test Browse files… with 2 external WAV files via test hook.
    let ext_a = scratch.path("ext_kick_a.wav");
    let ext_b = scratch.path("ext_snare_b.wav");
    write_wav(&ext_a);
    write_wav(&ext_b);
    ADD_LANE_FILES_FOR_TEST.with(|slot| {
        *slot.borrow_mut() = Some(vec![ext_a.clone(), ext_b.clone()]);
    });
    {
        let native = harness.state_mut();
        native.add_lane.open(&mut native.app);
    }
    harness.run_steps(3);
    harness.get_by_label("Browse files…").click();
    harness.run_steps(3);
    assert!(!harness.state().add_lane.open);
    assert_eq!(harness.state().lanes.rows.len(), rows_before + 2, "Browse files… must add both selected audio files as lanes");
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(3);
    assert_eq!(harness.state().lanes.rows.len(), rows_before, "single Undo must undo multi-file Browse");
}

#[test]
fn media_browser_ctrl_shift_multi_select_imports_and_drags_multiple_samples() {
    let scratch = Scratch::new("kittest-browser-multi-select");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let lib = scratch.path("library");
    fs::create_dir_all(&lib).unwrap();
    write_wav(&lib.join("a_kick.wav"));
    write_wav(&lib.join("b_snare.wav"));
    write_wav(&lib.join("c_hat.wav"));

    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    show_library(&mut harness, &scratch, &lib);

    // Click a_kick.wav, then Ctrl+click c_hat.wav -> 2 items selected.
    let pos_a = harness.get_by_label("a_kick.wav").rect().center();
    let pos_c = harness.get_by_label("c_hat.wav").rect().center();
    click_at(&mut harness, pos_a, egui::Modifiers::NONE);
    click_at(&mut harness, pos_c, CTRL);
    assert_eq!(harness.state().browser.selected_keys.len(), 2, "Ctrl+click must select two samples");

    // Wait for the selected preview so the import starts from a known state.
    step_until(&mut harness, Duration::from_secs(5), |n| {
        n.app.media_preview_snapshot().is_some_and(|s| Some(s.key.as_str()) == n.browser.selected_key.as_deref() && !s.loading)
    });
    harness.run_steps(2);
    // Click "Add 2 lanes" -> adds both lanes in one undo step.
    let lanes_before = harness.state().lanes.rows.len();
    harness.get_by_label("Add 2 lanes").click();
    harness.run_steps(3);
    wait_imports(&mut harness);
    assert_eq!(
        harness.state().lanes.rows.len(),
        lanes_before + 2,
        "Add 2 lanes must add both samples as lanes. error={:?}, status={}",
        harness.state().app.error(),
        harness.state().app.status()
    );
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(3);
    assert_eq!(harness.state().lanes.rows.len(), lanes_before, "single Undo must remove both imported lanes");

    // Shift+click from a_kick.wav to c_hat.wav selects all 3; drag batch onto empty timeline space.
    click_at(&mut harness, pos_a, egui::Modifiers::NONE);
    click_at(&mut harness, pos_c, egui::Modifiers::SHIFT);
    assert_eq!(harness.state().browser.selected_keys.len(), 3, "Shift+click must select contiguous range of 3 samples");

    let empty_timeline_pos = egui::pos2(harness.state().view.drop_geom.time_left + 120.0, harness.state().view.drop_geom.outer.bottom() - 20.0);
    drag_via(&mut harness, pos_a, egui::pos2(pos_a.x + 20.0, pos_a.y), empty_timeline_pos);
    wait_imports(&mut harness);
    assert_eq!(harness.state().lanes.rows.len(), lanes_before + 3, "dragging 3 selected browser samples onto empty space must add all 3 lanes");
}

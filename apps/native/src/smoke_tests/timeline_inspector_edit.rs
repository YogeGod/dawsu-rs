//! Phase 2 user-journey tests: Timeline canvas & tools (`timeline.rs`, `tools.rs`),
//! Inspector editing & text-input focus isolation (`inspector.rs`), and Edit dialogs
//! (`edit_dialogs.rs`), including `1024x640` cramped viewport checks.

use super::{
    CRAMPED_SIZE, CTRL, assert_label_in_viewport, assert_rect_in_viewport, build_harness, build_harness_with_size, click_menu_item, copy_synthetic_multi_diff,
    open_copied_map, replace_focused_text, selection_count, step_until, total_hits,
};
use dawsu_editor::tools::ToolKind;
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use std::fs;
use std::time::{Duration, Instant};

#[test]
fn design_c_editor_font_coverage_and_readout_widths() {
    let scratch = Scratch::new("design-c-fonts");
    let h = build_harness(&scratch);
    h.ctx.fonts_mut(|f| {
        let mono = egui::FontId::monospace(18.);
        for (face, expected) in [
            (egui::FontId::proportional(13.), "Lato"),
            (crate::theme::medium(13.), "Lato"),
            (crate::theme::semibold(13.), "Lato Semibold"),
            (mono.clone(), "Roboto Mono"),
        ] {
            assert_eq!(f.definitions().families[&face.family][0], expected);
            assert!(f.has_glyphs(&face, "⚠✓−∞…0123456789"));
        }
        let width = |f: &mut egui::epaint::text::FontsView<'_>, s: &str| f.layout_no_wrap(s.to_owned(), mono.clone(), egui::Color32::WHITE).size().x;
        assert_eq!(width(f, "11:11.111"), width(f, "08:58.888"));
        assert_eq!(width(f, "−11.11"), width(f, "−88.88"));
    });
}

#[test]
fn design_c_inspector_separates_lane_gain_and_hit_volume() {
    let scratch = Scratch::new("design-c-inspector");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, source);
    h.state_mut().app.reset_fresh_open_for_tests();
    h.key_press_modifiers(CTRL, egui::Key::A);
    h.run_steps(4);
    let count = selection_count(h.state());
    assert!(count > 1);
    let active = h.state().app.active_lane();
    let volumes = crate::inspector::selected_volume_range(&h.state().lanes).unwrap();
    let lane_label = h.get_by_label("Active lane").rect();
    let start = h.get_by_role_and_label(egui::accesskit::Role::Label, "Start").rect();
    let volume = h.get_by_role_and_label(egui::accesskit::Role::Label, "Hit volume").rect();
    let summary = h.get_by_label("What plays here").rect();
    assert!(lane_label.bottom() < start.top() && start.bottom() < volume.top() && volume.bottom() < summary.top());
    h.get_by_label("Track presets").click();
    h.run_steps(3);
    h.get_by_label("Soft (70%)").click();
    h.run_steps(4);
    assert!((h.state().scene.as_ref().unwrap().lanes[active].gain - 0.7).abs() < 0.001);
    assert_eq!(crate::inspector::selected_volume_range(&h.state().lanes).unwrap(), volumes);
    assert_eq!(selection_count(h.state()), count);
    // Narrow Inspector names must stop before the presets button, including multi-byte labels.
    h.set_size(egui::vec2(976., 948.));
    h.run_steps(8);
    let name = "Normal 128 · Très longue piste · αβγδ · дорожка";
    let lane = h.state_mut().lanes.rows.iter_mut().find(|row| row.members.contains(&active)).unwrap();
    lane.name = name.into();
    h.run_steps(2);
    let title = h.get_by_role_and_label(egui::accesskit::Role::Label, name).rect();
    let preset = h.get_by_label("Track presets").rect();
    assert!(title.right() < preset.left());
    assert_rect_in_viewport(title, h.state().zones.left_inspector.unwrap(), "active lane name");
    let gain = h.get_by_role_and_label(egui::accesskit::Role::Slider, "Track gain").rect();
    assert!(gain.width() >= 60., "compact gain needs a usable track, got {gain:?}");
    assert!(h.query_by_role_and_label(egui::accesskit::Role::Button, "Move").is_none());
    assert!(h.query_by_role_and_label(egui::accesskit::Role::Button, "Duplicate").is_none());
    h.get_by_label("More selection actions").click();
    h.run_steps(3);
    assert!(h.query_by_role_and_label(egui::accesskit::Role::Button, "Duplicate").is_some());
}

#[test]
fn design_c_mixer_uses_the_centre_and_restores_the_saved_height() {
    let scratch = Scratch::new("design-c-mixer-layout");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut h = build_harness_with_size(&scratch, egui::vec2(1936., 1048.));
    open_copied_map(&mut h, source);
    h.state_mut().app.reset_fresh_open_for_tests();
    h.state_mut().app.update_preferences(|p| {
        p.show_browser = true;
        p.show_inspector = true;
        p.show_controller = true;
    });
    h.state_mut().mixer.open();
    h.state_mut().view.sizes.mixer = Some(300.);
    for (w, height, expected_w, expected_h) in [(1920., 1032., 1388., 300.), (960., 932., 765., 208.), (601., 932., 601., 58.), (1920., 1032., 1388., 300.)] {
        h.set_size(egui::vec2(w + 16., height + 16.));
        h.run_steps(12);
        let n = h.state();
        let mixer = n.mixer_rect.unwrap();
        let timeline = n.view.drop_geom.timeline;
        assert!((mixer.width() - expected_w).abs() <= 1. && (mixer.height() - expected_h).abs() <= 1., "mixer at {w}: {mixer:?}");
        assert_eq!(mixer.left(), timeline.left());
        assert_eq!(mixer.right(), timeline.right());
        assert_eq!(n.view.sizes.mixer, Some(300.));
        if w == 1920. {
            use egui::accesskit::Role;
            let x = n.view.drop_geom.time_left + n.view.x_of(1000.);
            let heights =
                |h: &Harness<'_, crate::Native>| ["Song fader", "Master fader"].map(|name| h.get_by_role_and_label(Role::Slider, name).rect().height());
            let saved = heights(&h);
            h.get_by_role_and_label(Role::Button, "Expand").click();
            h.run_steps(4);
            assert_eq!(heights(&h), saved.map(|v| v + 120.));
            assert_eq!(h.state().view.drop_geom.time_left + h.state().view.x_of(1000.), x);
            h.get_by_role_and_label(Role::Button, "Collapse").click();
            h.run_steps(4);
            assert_eq!(h.state().mixer_rect.unwrap(), mixer);
            assert_eq!(heights(&h), saved);
        }
    }
}

/// Performs a real primary-button click at `pos` on the egui canvas.
fn click_canvas(harness: &mut Harness<'_, crate::Native>, pos: egui::Pos2) {
    harness.input_mut().events.push(egui::Event::PointerMoved(pos));
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE });
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE });
    harness.run_steps(2);
}

/// Performs a real primary-button box drag from `from` to `to` on the egui canvas.
fn drag_canvas(harness: &mut Harness<'_, crate::Native>, from: egui::Pos2, to: egui::Pos2) {
    harness.input_mut().events.push(egui::Event::PointerMoved(from));
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerMoved(to));
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(2);
}

#[test]
fn timeline_tools_draw_select_delete_undo_redo_and_save_on_disk() {
    let t0 = Instant::now();
    let scratch = Scratch::new("kittest-timeline-journey");
    let (source, _target) = copy_synthetic_multi_diff(&scratch);
    let original_bytes = fs::read(&source).expect("read original .osu");

    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source.clone());
    assert!(harness.state().app.error().is_none());
    assert!(!harness.state().app.is_dirty());
    assert!(harness.query_by_role_and_label(egui::accesskit::Role::Button, "Save").is_some(), "Clean map header should show 'Save' without dirty marker");

    let hits_before = total_hits(harness.state());
    assert!(hits_before > 0, "fixture should load hits");

    // 1. Switch to Draw tool via real toolbar pill (never app.set_tool).
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Draw").click();
    harness.run_steps(2);
    assert_eq!(harness.state().app.tool(), ToolKind::Draw, "Clicking Draw pill must activate Draw");

    // 2. Compute an actual painted lane coordinate at an existing object timestamp (1000 ms)
    //    on a visible lane that does NOT already have a hit at 1000 ms.
    let target_ms = 1000.0;
    let click_pos = {
        let state = harness.state();
        assert!(!state.view.header_rects.is_empty(), "Timeline must paint lane header rects");
        let (lane_idx, header_rect) = state
            .view
            .header_rects
            .iter()
            .copied()
            .find(|&(idx, _)| state.lanes.rows.get(idx).is_some_and(|r| !r.hits_ms.iter().any(|&t| (t - target_ms).abs() < 2.0)))
            .expect("at least one painted lane should be empty at 1000 ms");
        let _ = lane_idx;
        let x = header_rect.right() + state.view.x_of(target_ms);
        let y = header_rect.center().y;
        egui::pos2(x, y)
    };
    assert_rect_in_viewport(egui::Rect::from_center_size(click_pos, egui::vec2(4.0, 4.0)), harness.ctx.content_rect(), "painted lane draw target");

    // Click actual painted lane rect to place a hit.
    click_canvas(&mut harness, click_pos);
    assert_eq!(total_hits(harness.state()), hits_before + 1, "Clicking painted lane rect with Draw tool must place a hit");
    assert!(harness.state().app.is_dirty(), "Placing a hit must mark document dirty");
    assert!(
        harness.query_by_role_and_label(egui::accesskit::Role::Button, "Save •").is_some(),
        "Header Save button must show visible dirty badge ('Save •') when unsaved edits exist"
    );

    // 3. Switch to Select tool via real keyboard shortcut ('1' in DAW preset).
    harness.key_press(egui::Key::Num1);
    harness.run_steps(2);
    assert_eq!(harness.state().app.tool(), ToolKind::Select, "Pressing '1' must switch back to Select tool");

    // 4. Box-select the newly placed hit on the painted lane rect.
    let box_from = egui::pos2(click_pos.x - 12.0, click_pos.y - 10.0);
    let box_to = egui::pos2(click_pos.x + 12.0, click_pos.y + 10.0);
    drag_canvas(&mut harness, box_from, box_to);
    assert_eq!(selection_count(harness.state()), 1, "Box-selecting the placed hit must select 1 hit");
    assert!(
        harness.query_by_role_and_label(egui::accesskit::Role::Button, "Selection · 1 hit").is_some(),
        "Inspector should display visible 'Selection · 1 hit' count"
    );

    // 5. Delete via real Delete key, then Ctrl+Z / Ctrl+Y / Ctrl+Z round-trip.
    harness.key_press(egui::Key::Delete);
    harness.run_steps(2);
    assert_eq!(total_hits(harness.state()), hits_before, "Delete must remove the selected hit");
    assert_eq!(selection_count(harness.state()), 0);
    assert!(harness.query_by_label("Nothing selected").is_some(), "Inspector must show 'Nothing selected' after deleting selected hit");

    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(2);
    assert_eq!(total_hits(harness.state()), hits_before + 1, "Ctrl+Z must restore deleted hit");

    harness.key_press_modifiers(CTRL, egui::Key::Y);
    harness.run_steps(2);
    assert_eq!(total_hits(harness.state()), hits_before, "Ctrl+Y must re-delete hit");

    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(2);
    assert_eq!(total_hits(harness.state()), hits_before + 1, "Ctrl+Z must restore hit before save");

    // 6. Save via real Ctrl+S and verify disk round-trip + clean dirty badge.
    harness.key_press_modifiers(CTRL, egui::Key::S);
    step_until(&mut harness, Duration::from_secs(10), |n| !n.app.is_busy() && !n.app.is_dirty());
    harness.run_steps(2);
    assert!(harness.state().app.error().is_none());
    assert!(harness.query_by_role_and_label(egui::accesskit::Role::Button, "Save").is_some(), "Dirty badge must clear back to 'Save' after Ctrl+S");
    let saved_bytes = fs::read(&source).expect("read saved .osu");
    assert_ne!(saved_bytes, original_bytes, "Ctrl+S must persist the placed hit to disk");
    let saved_text = String::from_utf8(saved_bytes).expect("saved .osu must be valid UTF-8");
    assert!(saved_text.contains("[HitObjects]"));
    eprintln!("[timing] timeline_tools_journey: {} ms", t0.elapsed().as_millis());
}

#[test]
fn inspector_editing_volume_additions_undo_and_text_focus_isolation() {
    let t0 = Instant::now();
    let scratch = Scratch::new("kittest-inspector-journey");
    let (source, _target) = copy_synthetic_multi_diff(&scratch);

    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    assert!(!harness.state().app.is_dirty());

    // Select all hits via real Ctrl+A.
    harness.key_press_modifiers(CTRL, egui::Key::A);
    harness.run_steps(2);
    let sel_count = selection_count(harness.state());
    assert!(sel_count >= 4, "Ctrl+A should select all hits");
    let want_header = if sel_count == 1 { "Selection · 1 hit".to_string() } else { format!("Selection · {sel_count} hits") };
    assert!(
        harness.query_by_role_and_label(egui::accesskit::Role::Button, &want_header).is_some(),
        "Inspector should display selection count in Cubase header ({want_header})"
    );

    // 1. Change selection volume via real Inspector '−5' button, verify UI + scene update, undo.
    let vols_before: Vec<Vec<Option<i32>>> = harness.state().lanes.rows.iter().map(|r| r.volumes.clone()).collect();
    let range_before = crate::inspector::selected_volume_range(&harness.state().lanes).expect("selected hits should have volumes");

    let insp_rect = harness.state().zones.left_inspector.expect("Left Inspector panel must be visible");
    let minus_btn = harness.get_by_label("−5");
    let minus_rect_before = minus_btn.rect();
    if minus_rect_before.bottom() > insp_rect.bottom() - 8.0 {
        super::scroll_at(&mut harness, insp_rect.center(), -(minus_rect_before.bottom() - insp_rect.bottom() + 60.0));
    }
    let minus_rect = harness.get_by_label("−5").rect();
    harness.get_by_label("−5").click();
    harness.run_steps(2);
    let range_after = crate::inspector::selected_volume_range(&harness.state().lanes).expect("selected hits still have volumes");
    assert_ne!(range_after, range_before, "Inspector '−5' must update selection volume (insp_rect={insp_rect:?}, minus_rect={minus_rect:?})");
    assert!(harness.state().app.is_dirty());

    // Also test expanding Batch Volume & Scale and clicking Apply (100% Set all default).
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Batch Volume & Scale").click();
    harness.run_steps(2);
    harness.get_by_label("Apply").click();
    harness.run_steps(2);
    let range_set_all = crate::inspector::selected_volume_range(&harness.state().lanes).unwrap();
    assert_eq!(range_set_all, (100, 100), "Set all Apply (100%) must set all selected hits to 100%");
    assert!(
        harness.query_all_by_role_and_label(egui::accesskit::Role::Label, "100%").count() >= 2,
        "Inspector volume readout must visibly update to '100%' alongside Track Header gain readout"
    );

    // Undo twice to return to original volumes cleanly.
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(2);
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(2);
    let vols_restored: Vec<Vec<Option<i32>>> = harness.state().lanes.rows.iter().map(|r| r.volumes.clone()).collect();
    assert_eq!(vols_restored, vols_before, "Ctrl+Z must revert Inspector volume edits");

    // 2. Toggle a sample set pill ('Normal' or 'Normal*' when mixed) and addition pill ('W'/'W*')
    //    via real Inspector buttons, verify scene updates, and undo cleanly.
    super::scroll_at(&mut harness, insp_rect.center(), 400.0);
    let lanes_before: Vec<String> = harness.state().lanes.rows.iter().map(|r| format!("{}:{}", r.set, r.hit_count)).collect();
    let normal_pill = harness
        .query_by_role_and_label(egui::accesskit::Role::Button, "Normal*")
        .or_else(|| harness.query_by_role_and_label(egui::accesskit::Role::Button, "Normal"))
        .expect("Inspector sample-set 'Normal' button must render");
    normal_pill.click();
    harness.run_steps(2);
    let lanes_after_normal: Vec<String> = harness.state().lanes.rows.iter().map(|r| format!("{}:{}", r.set, r.hit_count)).collect();
    assert_ne!(lanes_after_normal, lanes_before, "Clicking 'Normal' pill must change selection sample set");
    // Toggle Clap ('C' / 'C*') addition pill and verify it updates the scene.
    let clap_pill = harness
        .query_by_role_and_label(egui::accesskit::Role::Button, "C*")
        .or_else(|| harness.query_by_role_and_label(egui::accesskit::Role::Button, "C"))
        .expect("Inspector Clap ('C') addition button must render");
    clap_pill.click();
    harness.run_steps(2);
    let lanes_after_clap: Vec<String> = harness.state().lanes.rows.iter().map(|r| format!("{}:{}", r.set, r.hit_count)).collect();
    assert_ne!(lanes_after_clap, lanes_after_normal, "Clicking 'C' pill must toggle Clap addition");
    // Undo both Clap and Normal edits.
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(2);
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(2);
    let lanes_reverted: Vec<String> = harness.state().lanes.rows.iter().map(|r| format!("{}:{}", r.set, r.hit_count)).collect();
    assert_eq!(lanes_reverted, lanes_before, "Ctrl+Z must revert sample set and addition changes");

    // 3. Focus isolation: re-select hits (undoing sample-set/addition edits clears selection),
    //    then while typing inside Inspector 'Start' TextInput, editor shortcuts
    //    (Delete, Ctrl+A, tool keys '3'/'4') must stay in the text field and NOT mutate the map.
    harness.key_press_modifiers(CTRL, egui::Key::A);
    harness.run_steps(2);
    assert!(selection_count(harness.state()) > 0);
    let hits_before_typing = total_hits(harness.state());
    let tool_before_typing = harness.state().app.tool();
    let dirty_before_typing = harness.state().app.is_dirty();

    let start_input =
        harness.query_by_role_and_label(egui::accesskit::Role::TextInput, "Start").expect("Inspector 'Start' TextEdit should have accessible label 'Start'");
    start_input.click();
    harness.run_steps(2);

    // Press shortcuts that would normally select-all, delete hits, or switch tools!
    harness.key_press_modifiers(CTRL, egui::Key::A);
    harness.step();
    harness.key_press(egui::Key::Delete);
    harness.step();
    harness.key_press(egui::Key::Num3);
    harness.input_mut().events.push(egui::Event::Text("3".into()));
    harness.step();
    harness.key_press(egui::Key::Num4);
    harness.input_mut().events.push(egui::Event::Text("4".into()));
    harness.run_steps(2);

    assert_eq!(total_hits(harness.state()), hits_before_typing, "Delete inside Inspector Start text input must NOT delete beatmap hits");
    assert_eq!(harness.state().app.tool(), tool_before_typing, "Tool keys inside Inspector Start text input must NOT switch editor tool");
    assert_eq!(harness.state().app.is_dirty(), dirty_before_typing, "Typing inside Inspector Start text input must NOT dirty the beatmap");
    let typed_val = harness.get_by_role_and_label(egui::accesskit::Role::TextInput, "Start").accesskit_node().value();
    assert_eq!(typed_val.as_deref(), Some("34"), "Typed characters must stay inside the focused Inspector Start field");

    // Escape cancels the Start edit without mutating the map.
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    assert_eq!(total_hits(harness.state()), hits_before_typing);
    assert!(harness.state().app.error().is_none());
    eprintln!("[timing] inspector_journey: {} ms", t0.elapsed().as_millis());
}

#[test]
fn edit_dialogs_quantize_repeat_scale_cancel_apply_and_undo() {
    let t0 = Instant::now();
    let scratch = Scratch::new("kittest-edit-dialogs");
    let (source, _target) = copy_synthetic_multi_diff(&scratch);

    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    let initial_hits = total_hits(harness.state());

    // 0. With no selection, Edit -> Quantize… and Repeat… must be gated (disabled) in the menu.
    assert_eq!(selection_count(harness.state()), 0);
    super::open_menu(&mut harness, "Edit");
    for gated in ["Quantize…", "Repeat…"] {
        let item = harness
            .query_all_by_label_contains(gated)
            .find(|n| n.rect().top() > 40.0 && n.rect().left() < 350.0)
            .unwrap_or_else(|| panic!("Edit menu must list {gated:?}"));
        assert!(item.accesskit_node().is_disabled(), "Edit -> {gated} must be disabled when selection is empty");
    }
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);

    // Select all hits so Quantize… and Repeat… are enabled in Edit menu.
    harness.key_press_modifiers(CTRL, egui::Key::A);
    harness.run_steps(2);
    assert!(selection_count(harness.state()) > 0);

    // 1. Edit -> Quantize…: verify out-of-range input ('0') is clamped to >= 1%, Esc closes cleanly.
    click_menu_item(&mut harness, "Edit", "Quantize…");
    assert!(harness.state().edit_dialog.is_open(), "Edit -> Quantize… must open Quantize dialog");
    let strength_field = harness.get_by_role_and_label(egui::accesskit::Role::SpinButton, "Strength (%)");
    strength_field.click();
    harness.run_steps(2);
    replace_focused_text(&mut harness, "0");
    harness.key_press(egui::Key::Enter);
    harness.run_steps(2);
    let clamped_strength = harness.get_by_role_and_label(egui::accesskit::Role::SpinButton, "Strength (%)").accesskit_node().numeric_value().unwrap_or(0.0);
    assert!(clamped_strength >= 1.0, "Quantize Strength (%) must clamp invalid '0' to >= 1.0, got {clamped_strength}");
    assert!(harness.query_by_role_and_label(egui::accesskit::Role::Button, "Quantize").is_some());
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    assert!(!harness.state().edit_dialog.is_open(), "Esc must close Quantize dialog");
    assert!(!harness.state().app.is_dirty(), "Esc from Quantize must leave map clean");

    // 2. Edit -> Repeat…: out-of-range Copies ('999') clamps to <= 64, Cancel leaves clean state;
    //    Apply adds repeated hits; Ctrl+Z undoes cleanly.
    click_menu_item(&mut harness, "Edit", "Repeat…");
    assert!(harness.state().edit_dialog.is_open());
    harness.get_by_role_and_label(egui::accesskit::Role::SpinButton, "Copies").click();
    harness.run_steps(2);
    replace_focused_text(&mut harness, "999");
    harness.key_press(egui::Key::Enter);
    harness.run_steps(2);
    let clamped_copies = harness.get_by_role_and_label(egui::accesskit::Role::SpinButton, "Copies").accesskit_node().numeric_value().unwrap_or(999.0);
    assert!((1.0..=64.0).contains(&clamped_copies), "Repeat Copies must clamp invalid '999' into 1..=64, got {clamped_copies}");
    harness.get_by_label("Cancel").click();
    harness.run_steps(2);
    assert!(!harness.state().edit_dialog.is_open(), "Cancel must close Repeat dialog");
    assert!(!harness.state().app.is_dirty(), "Cancel from Repeat must leave map clean");
    assert_eq!(total_hits(harness.state()), initial_hits);

    click_menu_item(&mut harness, "Edit", "Repeat…");
    assert!(harness.state().edit_dialog.is_open());
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Repeat").click();
    harness.run_steps(2);
    assert!(!harness.state().edit_dialog.is_open(), "Repeat submit must close dialog");
    assert!(total_hits(harness.state()) > initial_hits, "Repeat must add hits to the timeline");
    assert!(harness.state().app.is_dirty());

    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(2);
    assert_eq!(total_hits(harness.state()), initial_hits, "Ctrl+Z must undo Repeat cleanly");

    // 3. Edit -> Scale by volume…: non-numeric input ('abc') is rejected, Esc leaves clean state,
    //    valid Scale (50%) changes volumes, and Ctrl+Z reverts cleanly.
    let vols_before: Vec<Vec<Option<i32>>> = harness.state().lanes.rows.iter().map(|r| r.volumes.clone()).collect();
    click_menu_item(&mut harness, "Edit", "Scale by volume…");
    assert!(harness.state().edit_dialog.is_open());
    assert!(harness.query_by_label("Scale by volume").is_some());

    harness.get_by_role_and_label(egui::accesskit::Role::SpinButton, "Scale by (%)").click();
    harness.run_steps(2);
    replace_focused_text(&mut harness, "abc");
    harness.key_press(egui::Key::Enter);
    harness.run_steps(2);
    let after_garbage = harness.get_by_role_and_label(egui::accesskit::Role::SpinButton, "Scale by (%)").accesskit_node().numeric_value().unwrap_or(0.0);
    assert_eq!(after_garbage, 100.0, "Scale by (%) must reject non-numeric input 'abc' and retain 100");
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    assert!(!harness.state().edit_dialog.is_open());

    click_menu_item(&mut harness, "Edit", "Scale by volume…");
    assert!(harness.state().edit_dialog.is_open());
    // Edit the Scale by (%) numeric field to 50 via real keyboard entry.
    let scale_field = harness
        .query_by_role_and_label(egui::accesskit::Role::SpinButton, "Scale by (%)")
        .expect("Scale by (%) DragValue should be accessible via SpinButton role + label");
    scale_field.click();
    harness.run_steps(2);
    replace_focused_text(&mut harness, "50");
    harness.key_press(egui::Key::Enter);
    harness.run_steps(2);

    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Scale").click();
    harness.run_steps(2);
    assert!(!harness.state().edit_dialog.is_open(), "Scale submit must close dialog");
    let vols_after: Vec<Vec<Option<i32>>> = harness.state().lanes.rows.iter().map(|r| r.volumes.clone()).collect();
    assert_ne!(vols_after, vols_before, "Scale by volume (50%) must change hit volumes");

    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(2);
    let vols_reverted: Vec<Vec<Option<i32>>> = harness.state().lanes.rows.iter().map(|r| r.volumes.clone()).collect();
    assert_eq!(vols_reverted, vols_before, "Ctrl+Z must revert Scale by volume cleanly");
    assert!(harness.state().app.error().is_none());
    eprintln!("[timing] edit_dialogs_journey: {} ms", t0.elapsed().as_millis());
}

#[test]
fn timeline_inspector_and_edit_dialog_fit_cramped_viewport() {
    let t0 = Instant::now();
    let scratch = Scratch::new("kittest-phase2-cramped");
    let (source, _target) = copy_synthetic_multi_diff(&scratch);

    let mut harness = build_harness_with_size(&scratch, CRAMPED_SIZE);
    open_copied_map(&mut harness, source);
    let viewport = harness.ctx.content_rect();

    // 1. Timeline painted lanes must be non-zero and inside 1024x640 viewport.
    assert!(!harness.state().view.header_rects.is_empty(), "Timeline must paint lanes at 1024x640");
    let (_, first_header) = harness.state().view.header_rects[0];
    assert_rect_in_viewport(first_header, viewport, "1024x640 timeline lane header");
    let lane_strip =
        egui::Rect::from_min_max(egui::pos2(first_header.right(), first_header.top()), egui::pos2(first_header.right() + 100.0, first_header.bottom()));
    assert_rect_in_viewport(lane_strip, viewport, "1024x640 timeline lane canvas");

    // 2. Tool controls must fit inside 1024x640 viewport.
    for tool_label in ["Select", "Draw", "Erase"] {
        assert_label_in_viewport(&harness, tool_label, "1024x640 tool controls");
    }

    // 3. Inspector primary controls must fit inside 1024x640 viewport (empty + selected states).
    let insp_rect = harness.state().zones.left_inspector.expect("Left Inspector panel must render at 1024x640");
    assert_rect_in_viewport(insp_rect, viewport, "1024x640 Inspector panel");
    assert_label_in_viewport(&harness, "Selection", "1024x640 Selection header");
    assert_label_in_viewport(&harness, "Nothing selected", "1024x640 empty Selection state");
    harness.key_press_modifiers(CTRL, egui::Key::A);
    harness.run_steps(2);
    assert_label_in_viewport(&harness, "Batch Volume & Scale", "1024x640 Batch Volume header");
    assert_label_in_viewport(&harness, "Start", "1024x640 Selection Start control");
    assert_label_in_viewport(&harness, "Move", "1024x640 Selection Move button");

    // 4. Edit dialog Apply/Cancel buttons must fit inside 1024x640 viewport.
    click_menu_item(&mut harness, "Edit", "Scale by volume…");
    assert!(harness.state().edit_dialog.is_open());
    assert_label_in_viewport(&harness, "Scale", "1024x640 Edit dialog Apply");
    assert_label_in_viewport(&harness, "Cancel", "1024x640 Edit dialog Cancel");
    harness.get_by_label("Cancel").click();
    harness.run_steps(2);
    assert!(!harness.state().edit_dialog.is_open());
    assert!(harness.state().app.error().is_none());
    eprintln!("[timing] phase2_cramped: {} ms", t0.elapsed().as_millis());
}

#[test]
fn keysounds_zero_tracks_inspector_isolates_hitsound_cards() {
    let scratch = Scratch::new("kittest-fix12-inspector-isolation");
    let (source, _target) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);

    // Hitsounds mode renders Hitsounds cards (Selection + Sample & Routing).
    assert_eq!(harness.state().inspector.mode, crate::inspector::InspectorMode::Hitsounds);
    assert!(harness.query_by_label("Sample & Routing").is_some(), "Hitsounds mode should show Sample & Routing");

    // Switch to Keysounds mode with 0 tracks: Hitsounds/Drums cards must NOT leak.
    harness.state_mut().keys_mode = true;
    harness.run_steps(3);
    assert_eq!(harness.state().inspector.mode, crate::inspector::InspectorMode::Keysounds);
    assert!(harness.query_by_label("Keysounds section").is_some(), "Keysounds mode should render its Keysounds section");
    assert!(harness.query_by_label("Sample & Routing").is_none(), "0-track Keysounds mode must never leak Sample & Routing card");
    assert!(harness.query_by_label("Nothing selected").is_none(), "0-track Keysounds mode must never leak Hitsounds Selection card");

    // Switching back to Hitsounds restores Hitsounds mode and Sample & Routing.
    harness.state_mut().keys_mode = false;
    harness.run_steps(3);
    assert_eq!(harness.state().inspector.mode, crate::inspector::InspectorMode::Hitsounds);
    assert!(harness.query_by_label("Sample & Routing").is_some());
}

/// P2-02 (owner decision 2026-12-03): Batch Volume & Scale shows only when hits are selected or a
/// range is marked. Edit range… stays usable with a range and no selected hits.
#[test]
fn batch_volume_shows_only_with_selection_or_range() {
    use dawsu_application::PointerPhase;
    use dawsu_editor::tools::PointerInput;
    let scratch = Scratch::new("kittest-batch-volume-visibility");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    harness.state_mut().app.reset_fresh_open_for_tests();
    harness.run_steps(3);
    let range = |h: &Harness<'_, crate::Native>| h.state().scene.as_ref().and_then(|s| s.range);

    // Neither: hidden.
    assert_eq!(selection_count(harness.state()), 0);
    assert!(range(&harness).is_none());
    assert!(harness.query_by_label("Batch Volume & Scale").is_none(), "hidden with no selection and no range");

    // Selection only: shown.
    harness.key_press_modifiers(CTRL, egui::Key::A);
    harness.run_steps(2);
    assert!(selection_count(harness.state()) > 0);
    assert!(range(&harness).is_none());
    assert!(harness.query_by_label("Batch Volume & Scale").is_some(), "shown with selected hits");

    // Range only: shown, and Edit range… is enabled.
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    assert_eq!(selection_count(harness.state()), 0, "Escape clears the selection");
    assert!(harness.query_by_label("Batch Volume & Scale").is_none());
    let app = &mut harness.state_mut().app;
    app.set_tool(ToolKind::Range);
    app.pointer(PointerPhase::Down, PointerInput::at(1000.0, 0));
    app.pointer(PointerPhase::Move, PointerInput::at(3000.0, 0));
    app.pointer(PointerPhase::Up, PointerInput::at(3000.0, 0));
    harness.run_steps(3);
    assert!(range(&harness).is_some(), "the Range tool marks a range");
    assert_eq!(selection_count(harness.state()), 0, "range only, no selected hits");
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Batch Volume & Scale").click();
    harness.run_steps(2);
    let edit_range = harness.get_by_label("Edit range…");
    assert!(!edit_range.accesskit_node().is_disabled(), "Edit range… is enabled with a marked range");
}

#[test]
fn workspace_drag_grips_persist_dimensions() {
    let scratch = Scratch::new("workspace-grips");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let open = || {
        let mut h = build_harness(&scratch);
        open_copied_map(&mut h, source.clone());
        h.state_mut().app.update_preferences(|p| p.show_browser = true);
        h.state_mut().mixer.open();
        h.run_steps(5);
        h
    };
    let mut h = open();
    let left = h.state().zones.left_inspector.unwrap();
    let right = h.state().zones.right_zone.unwrap();
    let mixer = h.state().mixer_rect.unwrap();
    for (from, delta) in [(left.right_center() - egui::vec2(3., 0.), egui::vec2(45., 0.)), (right.left_center() + egui::vec2(3., 0.), egui::vec2(-52., 0.))] {
        drag_canvas(&mut h, from, from + delta);
    }
    let from = h.state().mixer_rect.unwrap().center_top() + egui::vec2(0., 2.);
    drag_canvas(&mut h, from, from - egui::vec2(0., 36.));
    let check = |n: &crate::Native| {
        assert!((n.zones.left_inspector.unwrap().width() - left.width() - 45.).abs() < 2.);
        assert!((n.zones.right_zone.unwrap().width() - right.width() - 52.).abs() < 2.);
        assert!((n.mixer_rect.unwrap().height() - mixer.height() - 36.).abs() < 2.);
        assert!(!n.app.is_dirty());
    };
    check(h.state());
    drop(h);
    check(open().state());
}

#[test]
fn design_c_overlay_uses_a_single_action_row_and_keeps_numeric_entry() {
    use egui::accesskit::Role::{Button, TextInput};
    let scratch = Scratch::new("inspector-action-row");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, source);
    h.state_mut().app.reset_fresh_open_for_tests();
    h.key_press_modifiers(CTRL, egui::Key::A);
    h.run_steps(6);
    let count = selection_count(h.state());
    assert!(count > 1);
    h.set_size(egui::vec2(617., 948.));
    h.run_steps(8);
    h.get_by_role_and_label(Button, "Left Inspector").click();
    h.run_steps(8);
    let overlay = h.state().zones.left_inspector.unwrap();
    let summary = h.get_by_label("What plays here").rect();
    assert!((summary.center().y - overlay.top() - 449.).abs() < 22., "summary {summary:?} vs overlay {overlay:?}");
    let button = |s: &str| h.get_by_role_and_label(Button, s).rect();
    assert!(h.query_by_role_and_label(Button, "Move").is_none());
    let start = h.get_by_role_and_label(TextInput, "Start").rect();
    assert!(start.width() >= 120. && overlay.contains_rect(start));
    let more = button("More selection actions");
    for name in ["Quantize…", "Repeat…"] {
        let r = button(name);
        assert!(overlay.contains_rect(r) && (r.center().y - more.center().y).abs() <= 1.);
    }
    h.get_by_label("More selection actions").click();
    h.run_steps(5);
    assert!(h.query_by_role_and_label(TextInput, "Hit volume").is_some());
    for name in ["Duplicate", "Delete", "Audition selected hits", "−5", "+5"] {
        assert!(h.query_by_role_and_label(Button, name).is_some(), "{name}");
    }
    assert_eq!(selection_count(h.state()), count);
}
#[test]
fn design_c_wide_inspector_puts_numeric_volume_and_steps_on_one_line() {
    use egui::accesskit::Role::{Button, Label, TextInput};
    let scratch = Scratch::new("design-c-volume-row");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut h = build_harness_with_size(&scratch, egui::vec2(1936., 1048.));
    open_copied_map(&mut h, source);
    h.state_mut().app.reset_fresh_open_for_tests();
    h.key_press_modifiers(CTRL, egui::Key::A);
    h.run_steps(7);
    let area = h.state().zones.left_inspector.unwrap();
    let label = h.get_by_role_and_label(Label, "Hit volume").rect();
    let entry = h.get_by_role_and_label(TextInput, "Hit volume").rect();
    let plus = h.get_by_role_and_label(Button, "+5").rect();
    assert!(area.contains_rect(entry) && area.contains_rect(plus));
    assert!(
        (entry.center().y - label.center().y).abs() < 2. && (plus.center().y - label.center().y).abs() < 2.,
        "label {label:?} entry {entry:?} plus {plus:?}"
    );
    assert!(entry.left() >= plus.right() && plus.left() > label.right());
}

#[test]
fn compact_panel_escape_then_drag_allows_immediate_undo_and_redo() {
    let scratch = Scratch::new("compact-undo-drag");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut h = build_harness_with_size(&scratch, egui::vec2(617., 948.));
    open_copied_map(&mut h, source);
    h.state_mut().app.reset_fresh_open_for_tests();
    h.state_mut().view.ms_per_px = 4.;
    h.state_mut().view.start_ms = 0.;
    h.run_steps(8);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Side Panel").click();
    h.run_steps(6);
    assert!(h.state().zones.right_zone.is_some());
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    let n = h.state();
    assert!(n.zones.right_zone.is_none());
    let (_, r) = n.view.header_rects.iter().find(|(i, _)| n.lanes.rows[*i].hits_ms.contains(&1000.)).unwrap();
    let from = egui::pos2(r.right() + n.view.x_of(1000.), r.center().y);
    drag_canvas(&mut h, from, from + egui::vec2(32., 0.));
    let start = |n: &crate::Native| n.scene.as_ref().unwrap().selection.as_ref().unwrap().start;
    let moved = start(h.state());
    assert!(moved > 1000. && h.state().app.is_dirty());
    h.key_press_modifiers(CTRL, egui::Key::Z);
    h.run_steps(3);
    assert!(!h.state().app.is_dirty(), "Ctrl+Z must reach the timeline after a drag");
    assert_eq!(start(h.state()), 1000.);
    h.key_press_modifiers(CTRL, egui::Key::Y);
    h.run_steps(3);
    assert_eq!(start(h.state()), moved);
}

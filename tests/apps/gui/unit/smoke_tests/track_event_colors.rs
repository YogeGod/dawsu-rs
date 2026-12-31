//! Headless `egui_kittest` user-journey smoke tests for PR 3B (`W3-Q2` Option A):
//! Alt-click Track Color 8×2 Cubase swatch popover, independent toolbar Event Color
//! override + Reset to Default, Undo/Redo, reopen persistence, Keysounds colorizing,
//! and cramped-viewport popover clamping.

use super::{CRAMPED_SIZE, CTRL, assert_label_in_viewport, build_harness, build_harness_with_size, copy_fixture_map, open_copied_map, selection_count};
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::kittest::{NodeT, Queryable};

#[test]
fn kittest_diamond_meters_follow_note_colors_in_hitsounds_and_drums() {
    use crate::event_color::{NoteColors, VOLUME_METER_H, VOLUME_METER_W, note_colors};
    let scratch = Scratch::new("diamond-meter-modes");
    let (source, _) = super::copy_synthetic_multi_diff(&scratch);
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, source);
    super::finish_opening(&mut h);
    h.state_mut().app.set_row_height(40.);
    h.state_mut().view.start_ms = 0.;
    h.state_mut().view.ms_per_px = 4.;
    h.run_steps(3);
    let mut results = Vec::new();
    for editor in ["hitsounds", "drums"] {
        if editor == "drums" {
            super::project_file::click(&mut h, "Drums");
        }
        for (choice, mode) in [("Lane color", NoteColors::Lane), ("Volume", NoteColors::Volume)] {
            super::click_submenu_item(&mut h, "View", "Note colors", choice);
            h.hover_at(egui::pos2(5., 5.));
            h.run_steps(3);
            assert_eq!(note_colors(), mode);
            let g = h.state().view.drop_geom;
            let meters = super::color_schemes::shapes(&h)
                .filter(|s| {
                    matches!(s,
                        egui::Shape::Rect(r) if g.outer.contains(r.rect.center()) && r.rect.left() >= g.time_left
                            && r.rect.size() == egui::vec2(VOLUME_METER_W, VOLUME_METER_H)
                    )
                })
                .count();
            results.push((editor, mode, meters > 0));
            super::project_file::shoot(&mut h, &format!("{editor}-{mode:?}"));
        }
    }
    for (editor, mode, visible) in results {
        assert_eq!(visible, mode == NoteColors::Lane, "{editor} in {mode:?} colors");
    }
}

#[test]
fn kittest_custom_hit_colors_do_not_bring_back_inset_meters_in_volume_mode() {
    let scratch = Scratch::new("diamond-meter-custom");
    let (source, _) = super::copy_synthetic_multi_diff(&scratch);
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, source);
    super::finish_opening(&mut h);
    h.state_mut().app.set_row_height(26.);
    h.state_mut().view.start_ms = 0.;
    h.state_mut().view.ms_per_px = 4.;
    h.key_press_modifiers(CTRL, egui::Key::A);
    h.run_steps(2);
    assert!(h.state_mut().app.set_selected_event_color(Some("#f59e0b")).unwrap());
    h.run_steps(3);
    let g = h.state().view.drop_geom;
    let has_inset = super::color_schemes::shapes(&h).any(|s| {
        matches!(s, egui::Shape::Mesh(mesh)
        if mesh.vertices.iter().any(|v| g.outer.contains(v.pos) && v.pos.x >= g.time_left && v.color == egui::Color32::from_white_alpha(235)))
    });
    assert!(!has_inset, "custom hits still follow the selected Note colors mode for meters");
}

fn alt_click_rect_center(harness: &mut egui_kittest::Harness<'_, crate::Native>, rect: egui::Rect) {
    let pos = rect.center();
    harness.input_mut().events.push(egui::Event::ModifiersChanged(egui::Modifiers::ALT));
    harness.input_mut().events.push(egui::Event::PointerMoved(pos));
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::ALT });
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::ALT });
    harness.run_steps(2);
    harness.input_mut().events.push(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    harness.step();
}

#[test]
fn track_alt_click_popover_and_toolbar_event_color_override_undo_and_persist() {
    let scratch = Scratch::new("kittest-track-event-colors");
    let map_path = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Colorize (Tests) [Test].osu");

    let lane_key = {
        let mut harness = build_harness(&scratch);
        open_copied_map(&mut harness, map_path.clone());

        // Toolbar Event Color button stays clickable with empty selection so the Volume/Lane Note colors toggle is always reachable.
        let evt_btn = harness.get_by_label("Event Color");
        assert!(!evt_btn.accesskit_node().is_disabled(), "Event Color button must stay clickable in Hitsounds to toggle Note colors");
        evt_btn.click();
        harness.run_steps(2);
        assert!(harness.state().color_popover.is_open(), "Event Color popover opens even with 0 selection for Note colors toggle");
        assert!(
            harness.query_by_role_and_label(egui::accesskit::Role::Button, "Volume").is_some()
                && harness.query_by_role_and_label(egui::accesskit::Role::Button, "Lane").is_some()
        );
        harness.key_press(egui::Key::Escape);
        harness.run_steps(2);
        assert!(!harness.state().color_popover.is_open());

        // Alt-click lane 0's left color strip -> opens Cubase 8x2 Track Color popover.
        let first_row = harness.state().lanes.rows[0].clone();
        let strip_label = format!("Track color strip 1 {}", first_row.name);
        let strip_rect = harness.get_by_label(&strip_label).rect();
        alt_click_rect_center(&mut harness, strip_rect);

        assert!(harness.state().color_popover.is_open(), "Alt-click on lane strip must open Track Color popover");
        assert!(harness.query_by_label("Choose Track Color").is_some());
        assert!(harness.query_by_label("Reset to Default").is_some());

        // Pick Emerald (#10b981) -> propagates to lane without dirtying .osu.
        harness.get_by_label("Emerald (#10b981)").click();
        harness.run_steps(3);
        assert!(!harness.state().color_popover.is_open());
        assert!(!harness.state().app.is_dirty(), "track color must not mark .osu dirty");
        assert_eq!(harness.state().lanes.rows[0].colour.as_deref(), Some("#10b981"));

        // Select all hits -> Event Color button enables -> pick Amber (#f59e0b).
        harness.key_press_modifiers(CTRL, egui::Key::A);
        harness.run_steps(2);
        assert!(selection_count(harness.state()) > 0);
        let evt_btn = harness.get_by_label("Event Color");
        assert!(!evt_btn.accesskit_node().is_disabled());
        evt_btn.click();
        harness.run_steps(2);
        assert!(harness.query_by_label("Choose Event Color").is_some());

        harness.get_by_label("Amber (#f59e0b)").click();
        harness.run_steps(3);
        assert!(!harness.state().color_popover.is_open());
        assert_eq!(harness.state().app.selected_event_color(), Some(Some([0xf5, 0x9e, 0x0b])), "selected events must carry explicit Amber override");
        assert!(
            harness.state().lanes.rows.iter().any(|r| r.hit_colors.contains(&Some([0xf5, 0x9e, 0x0b]))),
            "timeline Row::hit_colors must carry the event override"
        );

        // Changing track color to Cyan must NOT overwrite overridden events.
        let strip_rect = harness.get_by_label(&strip_label).rect();
        alt_click_rect_center(&mut harness, strip_rect);
        harness.get_by_label("Cyan (#06b6d4)").click();
        harness.run_steps(3);
        assert_eq!(harness.state().lanes.rows[0].colour.as_deref(), Some("#06b6d4"));
        assert_eq!(harness.state().app.selected_event_color(), Some(Some([0xf5, 0x9e, 0x0b])), "overridden events must ignore subsequent track color changes");

        // Ctrl+Z undoes track color back to Emerald; second Ctrl+Z undoes event color; Ctrl+Y restores event color.
        harness.key_press_modifiers(CTRL, egui::Key::Z);
        harness.run_steps(3);
        assert_eq!(harness.state().lanes.rows[0].colour.as_deref(), Some("#10b981"));
        assert_eq!(harness.state().app.selected_event_color(), Some(Some([0xf5, 0x9e, 0x0b])));

        harness.key_press_modifiers(CTRL, egui::Key::Z);
        harness.run_steps(3);
        assert_eq!(harness.state().app.selected_event_color(), Some(None));

        harness.key_press_modifiers(CTRL, egui::Key::Y);
        harness.run_steps(3);
        assert_eq!(harness.state().app.selected_event_color(), Some(Some([0xf5, 0x9e, 0x0b])));

        // Reset to Default via Event Color popover clears event override.
        harness.get_by_label("Event Color").click();
        harness.run_steps(2);
        harness.get_by_label("Reset to Default").click();
        harness.run_steps(3);
        assert_eq!(harness.state().app.selected_event_color(), Some(None));

        first_row.colour_key
    };

    // Reopen without Ctrl+S -> persisted track color (#10b981) reloads automatically.
    let mut reopened = build_harness(&scratch);
    open_copied_map(&mut reopened, map_path);
    assert_eq!(
        reopened.state().lanes.rows.iter().find(|r| r.colour_key == lane_key).and_then(|r| r.colour.as_deref()),
        Some("#10b981"),
        "track color must persist across reopen without Ctrl+S"
    );
}

#[test]
fn keysounds_track_alt_click_and_note_color_toolbar_roundtrip() {
    let scratch = Scratch::new("kittest-keysounds-colors");
    let map_path = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - KS Color (Tests) [Test].osu");

    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map_path);

    // Enter Keysounds mode, add a track, and add a selected note.
    super::keysounds_wave_c_export::keysounds_with_a_new_track(&mut harness);
    {
        let native = harness.state_mut();
        native.roll.run(&mut native.app, crate::roll::Ask::Add { start: 1000.0, length: 400.0, pitch: 60 });
    }
    harness.run_steps(3);

    // Alt-click the Keysounds track color strip -> pick Emerald.
    let strip_rect = harness.get_by_label("Track color strip Keysound Track").rect();
    alt_click_rect_center(&mut harness, strip_rect);
    assert!(harness.query_by_label("Choose Track Color").is_some());
    harness.get_by_label("Emerald (#10b981)").click();
    harness.run_steps(3);
    assert_eq!(harness.state().roll.summary.as_ref().unwrap().tracks[0].color.as_deref(), Some("#10b981"));

    // Click toolbar Event Color -> pick Amber for the selected note.
    harness.get_by_label("Event Color").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("Choose Event Color").is_some());
    harness.get_by_label("Amber (#f59e0b)").click();
    harness.run_steps(3);
    let track = &harness.state().roll.summary.as_ref().unwrap().tracks[0];
    assert_eq!(track.color.as_deref(), Some("#10b981"));
    assert_eq!(track.notes[0].color.as_deref(), Some("#f59e0b"));

    // Duplicate (Ctrl+D) preserves the explicit note color override.
    harness.key_press_modifiers(CTRL, egui::Key::D);
    harness.run_steps(3);
    let track = &harness.state().roll.summary.as_ref().unwrap().tracks[0];
    assert_eq!(track.notes.len(), 2);
    assert_eq!(track.notes[1].color.as_deref(), Some("#f59e0b"), "duplicated note must preserve color override");
}

#[test]
fn color_popover_fits_cramped_viewport_and_escape_preserves_selection() {
    let scratch = Scratch::new("kittest-color-popover-cramped");
    let map_path = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Cramped Color (Tests) [Test].osu");

    let mut harness = build_harness_with_size(&scratch, CRAMPED_SIZE);
    open_copied_map(&mut harness, map_path);

    harness.key_press_modifiers(CTRL, egui::Key::A);
    harness.run_steps(2);
    let sel_before = selection_count(harness.state());
    assert!(sel_before > 0);

    // Open Track Color popover via Alt-click on lane 1 strip at cramped 1024x640 size.
    let active_name = harness.state().lanes.rows[0].name.clone();
    let strip = harness.get_by_label(&format!("Track color strip 1 {active_name}")).rect();
    alt_click_rect_center(&mut harness, strip);
    assert!(harness.state().color_popover.is_open());
    assert_label_in_viewport(&harness, "Choose Track Color", "Track Color popover @ 1024x640");
    assert_label_in_viewport(&harness, "Reset to Default", "Track Color popover @ 1024x640");

    // Escape closes popover without clearing beatmap selection.
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    assert!(!harness.state().color_popover.is_open());
    assert_eq!(selection_count(harness.state()), sel_before, "Escape on color popover must keep selection");

    // The compact toolbar keeps Event Color in the overflow menu at this width.
    harness.get_by_label(crate::ribbon::MORE_TOOLBAR).click();
    harness.run_steps(3);
    assert_label_in_viewport(&harness, "Event Color", "Event Color in the compact toolbar menu");
    // Also verify the popover fits inside the viewport and toggles closed on re-click.
    harness.get_by_label("Event Color").click();
    harness.run_steps(2);
    assert!(harness.state().color_popover.is_open());
    assert_label_in_viewport(&harness, "Choose Event Color", "Event Color popover @ 1024x640");
    assert_label_in_viewport(&harness, "Reset to Default", "Event Color popover @ 1024x640");
    harness.get_by_label("Event Color").click();
    harness.run_steps(2);
    assert!(!harness.state().color_popover.is_open(), "clicking Event Color button while open must toggle popover closed");

    // Mode switch from Hitsounds to Keysounds auto-dismisses an open Hitsounds color popover.
    harness.get_by_label("Event Color").click();
    harness.run_steps(2);
    assert!(harness.state().color_popover.is_open());
    harness.get_by_label("Keysounds").click();
    harness.run_steps(2);
    assert!(!harness.state().color_popover.is_open(), "switching modes must close stale color popover");
    harness.get_by_label("Hitsounds").click();
    harness.run_steps(2);
    assert_eq!(selection_count(harness.state()), sel_before);
}

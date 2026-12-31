use super::*;

#[test]
fn cubase_palette_has_16_unique_valid_hex_swatches() {
    let mut seen = std::collections::HashSet::new();
    assert_eq!(CUBASE_SWATCHES.len(), 16);
    for (name, hex, color) in CUBASE_SWATCHES {
        assert!(!name.is_empty());
        assert!(seen.insert(hex), "duplicate swatch {hex}");
        assert_eq!(parse_hex_color32(hex), Some(color), "RGB mismatch for {name} {hex}");
    }
}

/// R-DRUM-VIEW-IGNORE-OSU-COLOR: an osu! lane color set in the Hitsounds view does not show on
/// a Drums view lane (instrument color, else the standard color); the color popover there names
/// the instrument color, and Reset to Default gives the standard color back.
#[test]
fn a_drums_view_lane_ignores_the_osu_lane_color() {
    use crate::smoke_tests::{build_harness, copy_fixture_map, open_copied_map, settle_jobs};
    use egui_kittest::kittest::Queryable;
    let scratch = dawsu_test_support::Scratch::new("kittest-drum-view-ignores-osu-color");
    let map_path = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Drum Ignore Osu Color (Tests) [Test].osu");
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map_path);
    settle_jobs(&mut harness, "after opening the map");
    let ctx = harness.ctx.clone();
    let open = |harness: &mut egui_kittest::Harness<'_, crate::Native>, lane: &crate::timeline::Row| {
        let target = ColorTarget::HitsoundTracks { keys: lane.member_colour_keys.clone(), label: lane.name.clone(), current: lane.colour.clone() };
        harness.state_mut().color_popover.open_at(&ctx, egui::pos2(300.0, 200.0), target);
        harness.run_steps(2);
    };

    // Hitsounds view: the popover sets the osu! lane color and says so.
    let lane = harness.state().lanes.rows.first().expect("a Hitsounds view lane").clone();
    open(&mut harness, &lane);
    assert!(harness.query_by_label_contains("Propagates to non-overridden notes").is_some(), "the osu! lane hint in the Hitsounds view");
    assert!(harness.query_by_label_contains(INSTRUMENT_COLOR_HINT).is_none());
    harness.get_by_label("Coral Red (#ef4444)").click();
    harness.run_steps(3);
    assert!(harness.state().app.error().is_none(), "{:?}", harness.state().app.error());
    // Color every osu! lane, so the drum lane checked below has one whatever lanes it merges.
    let all_keys: Vec<String> = harness.state().scene.as_ref().unwrap().lanes.iter().map(|l| l.colour_key.clone()).collect();
    harness.state_mut().app.set_lanes_color(&all_keys, Some("#ef4444")).unwrap();
    harness.run_steps(2);

    harness.get_by_label("Drums").click();
    harness.run_steps(3);
    settle_jobs(&mut harness, "after entering the Drums view");
    assert!(harness.state().drum_view.as_ref().is_some_and(|v| v.enabled), "the Drums view is on");
    let row = harness
        .state()
        .drum_view
        .as_ref()
        .unwrap()
        .rows
        .iter()
        .find(|r| r.assigned && r.color.is_none())
        .expect("an assigned drum row with no own color")
        .clone();
    let drum_lane = |native: &crate::Native| native.lanes.rows.iter().find(|l| l.name == row.name).expect("the drum's Drums view lane").clone();
    let lane = drum_lane(harness.state());
    assert_eq!(lane.colour.as_deref(), Some(row.standard_color.as_str()), "the osu! lane color does not show on the drum lane");

    // The popover on the drum lane: the instrument color hint, not the osu! lane hint.
    open(&mut harness, &lane);
    assert!(harness.query_by_label_contains(INSTRUMENT_COLOR_HINT).is_some(), "the instrument color hint on a drum lane");
    assert!(harness.query_by_label_contains("Propagates to non-overridden notes").is_none(), "no osu! lane hint on a drum lane");
    harness.get_by_label("Tangerine (#f97316)").click();
    harness.run_steps(3);
    assert!(harness.state().app.error().is_none(), "{:?}", harness.state().app.error());
    assert_eq!(drum_lane(harness.state()).colour.as_deref(), Some("#f97316"), "the instrument color shows");

    // Reset to Default: the standard color, not the osu! lane color.
    let lane = drum_lane(harness.state());
    open(&mut harness, &lane);
    harness.get_by_label("Reset to Default").click();
    harness.run_steps(3);
    assert!(harness.state().app.error().is_none(), "{:?}", harness.state().app.error());
    assert_eq!(drum_lane(harness.state()).colour.as_deref(), Some(row.standard_color.as_str()), "Reset gives the standard color");
}

#[test]
fn color_popover_toggles_note_colors_between_volume_and_lane() {
    use crate::event_color::{NoteColors, note_colors, read_note_colors};
    use crate::smoke_tests::{build_harness, copy_fixture_map, open_copied_map, settle_jobs};
    use egui_kittest::kittest::Queryable;

    let scratch = dawsu_test_support::Scratch::new("kittest-color-popover-note-mode");
    let map_path = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Note Color Toggle (Tests) [Test].osu");
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map_path);
    settle_jobs(&mut harness, "after opening the map");

    // Select hits and open the toolbar Color pill popover.
    harness.key_press_modifiers(egui::Modifiers::CTRL, egui::Key::A);
    harness.run_steps(2);
    harness.get_by_label("Event Color").click();
    harness.run_steps(2);
    assert!(harness.state().color_popover.is_open(), "Event Color popover opens");
    assert!(harness.query_by_label("Note colors").is_some(), "Note colors row renders inside popover");
    assert_eq!(note_colors(), NoteColors::Volume, "Volume is the default");

    // Switch to Lane inside the popover: updates live, persists, and keeps popover open.
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Lane").click();
    harness.run_steps(2);
    assert_eq!(note_colors(), NoteColors::Lane);
    assert_eq!(read_note_colors(harness.state().app.data_root()), NoteColors::Lane);
    assert!(harness.state().color_popover.is_open(), "toggling note color mode keeps popover open");

    // Switch back to Volume inside the popover.
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Volume").click();
    harness.run_steps(2);
    assert_eq!(note_colors(), NoteColors::Volume);
    assert_eq!(read_note_colors(harness.state().app.data_root()), NoteColors::Volume);
}

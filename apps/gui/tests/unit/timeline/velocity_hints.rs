use super::*;

#[test]
fn three_lines_then_one_then_none_as_the_panel_shrinks() {
    let below = 100.0;
    // The full panel (160 px, the control's bottom 42 px down) has room for all three.
    assert_eq!(lines_that_fit(below, below + 118.0), 3);
    // The third line's bottom edge is the limit for three.
    assert_eq!(lines_that_fit(below, below + 55.0), 3);
    assert_eq!(lines_that_fit(below, below + 54.9), 1);
    // Never two: the first line alone until it no longer fits whole.
    assert_eq!(lines_that_fit(below, below + 40.0), 1);
    assert_eq!(lines_that_fit(below, below + 25.0), 1);
    assert_eq!(lines_that_fit(below, below + 24.9), 0);
    // The control itself sticks out of a squeezed panel.
    assert_eq!(lines_that_fit(below, below - 10.0), 0);
}

/// Kittest: in Keysounds, on a cramped window, the Velocity tab's tooltip holds every hint.
#[test]
fn kittest_velocity_tab_tooltip_holds_every_hint() {
    use crate::smoke_tests::{CRAMPED_SIZE, build_harness_with_size, copy_synthetic_multi_diff, open_copied_map};
    use egui_kittest::kittest::Queryable;
    let scratch = dawsu_test_support::Scratch::new("velocity-hints-tooltip");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness_with_size(&scratch, CRAMPED_SIZE);
    open_copied_map(&mut harness, source);
    harness.get_by_role_and_label(eframe::egui::accesskit::Role::Button, "Keysounds").click();
    harness.run_steps(3);
    assert!(harness.state().keys_mode);
    assert!(harness.query_by_label(TOOLTIP).is_none(), "no tooltip before hovering");
    let at = harness.get_by_role_and_label(eframe::egui::accesskit::Role::Tab, "Velocity").rect().center();
    harness.input_mut().events.push(eframe::egui::Event::PointerMoved(at));
    harness.run_steps(40);
    assert!(harness.query_by_label(TOOLTIP).is_some(), "the Velocity tab's tooltip says every hint");
}

/// The painter draws exactly the lines that fit: three, then one, then none, never a cut line.
#[test]
fn paint_draws_three_then_one_then_no_line() {
    let ctx = eframe::egui::Context::default();
    let seg = Rect::from_min_size(Pos2::new(0.0, 100.0), eframe::egui::vec2(120.0, 30.0));
    for (room, expected) in [(118.0, &LINES[..]), (40.0, &LINES[..1]), (10.0, &[][..])] {
        let mut out = ctx.run_ui(eframe::egui::RawInput::default(), |ui| paint(ui.painter(), seg, seg.bottom() + room, Color32::WHITE));
        out.textures_delta.clear();
        let drawn: Vec<String> = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                eframe::egui::Shape::Text(t) => Some(t.galley.text().to_string()),
                _ => None,
            })
            .collect();
        assert_eq!(drawn, expected.iter().map(|l| l.to_string()).collect::<Vec<_>>(), "room {room}");
    }
}

#[test]
fn the_tooltip_says_every_hint() {
    for word in ["Shift+drag", "+Alt", "+Ctrl", "wheel"] {
        assert!(TOOLTIP.contains(word), "{word}");
    }
}

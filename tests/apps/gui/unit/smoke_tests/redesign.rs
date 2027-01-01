//! App redesign (2026-12-12): resizable side panels, driven through real pointer input.

use super::{build_harness, copy_synthetic_multi_diff, drag, open_copied_map, press};
use crate::panel_sizes::{INSPECTOR, PanelSizes, SIDE};
use dawsu_test_support::Scratch;
use eframe::egui;

#[test]
fn side_panel_widths_are_clamped_and_saved() {
    let scratch = Scratch::new("redesign-side-widths");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, source);
    h.state_mut().app.update_preferences(|p| p.show_browser = true);
    h.run_steps(3);
    let left = h.state().zones.left_inspector.expect("Left Inspector shown");
    let right = h.state().zones.right_zone.expect("Side Panel shown");
    // Far past both limits: the Inspector stops at its maximum, the Side Panel at its minimum.
    let from = left.right_center() - egui::vec2(3.0, 0.0);
    drag(&mut h, egui::PointerButton::Primary, from, from + egui::vec2(600.0, 0.0));
    let from = right.left_center() + egui::vec2(3.0, 0.0);
    drag(&mut h, egui::PointerButton::Primary, from, from + egui::vec2(600.0, 0.0));
    h.run_steps(2);
    let n = h.state();
    assert!((n.zones.left_inspector.unwrap().width() - INSPECTOR.1).abs() < 2.0, "Inspector clamps to {} px", INSPECTOR.1);
    assert!((n.zones.right_zone.unwrap().width() - SIDE.0).abs() < 2.0, "Side Panel clamps to {} px", SIDE.0);
    let saved = PanelSizes::read(n.app.data_root());
    assert_eq!((saved.inspector, saved.side), (INSPECTOR.1, SIDE.0), "the release saves the clamped widths");
    assert!(!n.app.is_dirty(), "a panel size is not a map edit");
    // A double-click on the edge gives the default width back.
    let edge = n.zones.left_inspector.unwrap().right_center() - egui::vec2(3.0, 0.0);
    h.input_mut().events.push(egui::Event::PointerMoved(edge));
    h.step();
    for _ in 0..2 {
        press(&mut h, edge, true);
        press(&mut h, edge, false);
    }
    h.run_steps(2);
    assert!((h.state().zones.left_inspector.unwrap().width() - INSPECTOR.2).abs() < 2.0, "double-click resets to {} px", INSPECTOR.2);
}

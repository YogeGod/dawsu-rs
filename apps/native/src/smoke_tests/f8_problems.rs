//! P3-01 S5: F8 / Shift+F8 and the status bar's Next problem step through Save's problems.

use super::{build_harness, click_menu_item, copy_synthetic_multi_diff, open_copied_map};
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::kittest::Queryable;

fn position(harness: &egui_kittest::Harness<'_, crate::Native>) -> f64 {
    harness.state().app.position_ms()
}

#[test]
fn f8_and_shift_f8_step_forward_and_back_through_two_problems() {
    let scratch = Scratch::new("kittest-f8-problems");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    harness.state_mut().app.set_output_problems_for_test(&[1000.0, 2000.0]);
    harness.run_steps(2);

    harness.key_press(egui::Key::F8);
    harness.run_steps(2);
    assert_eq!(position(&harness), 1000.0);
    harness.key_press(egui::Key::F8);
    harness.run_steps(2);
    assert_eq!(position(&harness), 2000.0);
    harness.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::F8);
    harness.run_steps(2);
    assert_eq!(position(&harness), 1000.0);

    // The status bar's button runs the same command, so it continues from the same place.
    harness.get_by_label("Next problem").click();
    harness.run_steps(2);
    assert_eq!(position(&harness), 2000.0);
}

#[test]
fn f8_does_nothing_while_export_is_open() {
    let scratch = Scratch::new("kittest-f8-modal");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    harness.state_mut().app.set_output_problems_for_test(&[1000.0, 2000.0]);
    harness.run_steps(2);
    click_menu_item(&mut harness, "File", "Export…");
    harness.run_steps(2);
    assert!(harness.state().export.open);
    harness.state_mut().app.set_output_problems_for_test(&[1000.0, 2000.0]);
    harness.run_steps(2);
    assert_eq!(harness.state().app.output_problems().len(), 2, "the problems are still listed");
    let before = position(&harness);
    assert_ne!(before, 1000.0);

    harness.key_press(egui::Key::F8);
    harness.run_steps(2);
    assert_eq!(position(&harness), before, "F8 is ignored while a modal is open");

    // Once Export closes, F8 steps again.
    harness.state_mut().export.open = false;
    harness.run_steps(2);
    harness.key_press(egui::Key::F8);
    harness.run_steps(2);
    assert_eq!(position(&harness), 1000.0);
}

//! P3-01 S3: an open row of the Export window shows every hit of that difficulty, and a click on
//! one, or Enter on the button of a hit that does not fit, moves the playhead there while Export
//! stays open.

use super::{build_harness, copy_synthetic_multi_diff, open_copied_map};
use crate::export::smoke::{crowd, open_export};
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::kittest::Queryable;
use std::fs;

pub(super) fn position(harness: &egui_kittest::Harness<'_, crate::Native>) -> f64 {
    harness.state().app.position_ms()
}

fn open_row(harness: &mut egui_kittest::Harness<'_, crate::Native>) {
    open_export(harness);
    harness.get_by_label("Details of Hard").click();
    harness.run_steps(3);
}

#[test]
fn a_hit_without_an_object_is_in_the_small_timeline_and_a_click_goes_there() {
    let scratch = Scratch::new("kittest-export-review-list");
    let (source, target) = copy_synthetic_multi_diff(&scratch);
    // Move one target hit 6 ms later: the hit at 1500 ms is more than 5 ms away from it.
    let shifted = fs::read_to_string(&target).unwrap().replace(",1500,1,0,", ",1506,1,0,");
    fs::write(&target, shifted).unwrap();

    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    open_row(&mut harness);
    assert_eq!(position(&harness), 0.0);
    for text in ["✓ 3 hits · 1 has no object here", "copied", "no object here"] {
        assert!(harness.query_by_label(text).is_some(), "the row shows {text:?}");
    }
    assert!(harness.query_by_label("keeps the sound the map has now").is_none(), "the legend has only the marks there are");

    let hard = harness.state().app.export_targets()[0].clone();
    let mark = harness.state().export.mark_for_test(&hard, 1500.0, harness.get_by_label("Hits in Hard").rect());
    harness.hover_at(mark);
    harness.run_steps(40);
    assert!(harness.query_by_label_contains("No object here. The nearest is 6 ms away.").is_some(), "the pointer over the mark says why");
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton { pos: mark, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
        harness.run_steps(1);
    }
    harness.run_steps(3);
    assert_eq!(position(&harness), 1500.0);
    assert!(harness.state().export.open, "a jump keeps Export open");
    let after = harness.state().export.mark_for_test(&hard, 1500.0, harness.get_by_label("Hits in Hard").rect());
    assert_eq!(after, mark, "the mark stays under the pointer");
}

#[test]
fn a_hit_that_does_not_fit_has_a_button_to_its_time() {
    let scratch = Scratch::new("kittest-export-does-not-fit");
    let (source, target) = copy_synthetic_multi_diff(&scratch);
    crowd(&target);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    open_row(&mut harness);
    for text in ["3 of 4 hits", "1 hit doesn't fit: another green line or hit is too close.", "keeps the sound the map has now"] {
        assert!(harness.query_by_label(text).is_some(), "the row shows {text:?}");
    }
    const TIME: &str = "Go to 00:01.500";
    harness.get_by_label(TIME).click();
    harness.run_steps(3);
    assert_eq!(position(&harness), 1500.0);

    // Keyboard: focus the button and press Enter.
    harness.state_mut().app.seek(0.0);
    harness.run_steps(2);
    harness.get_by_label(TIME).focus();
    harness.run_steps(2);
    assert!(harness.get_by_label(TIME).is_focused(), "the button takes keyboard focus");
    harness.key_press(egui::Key::Enter);
    harness.run_steps(3);
    assert_eq!(position(&harness), 1500.0);
    assert!(harness.state().export.open, "Enter keeps Export open");
    assert!(harness.state().app.export_status().write_id.is_none(), "and never starts a write");
}

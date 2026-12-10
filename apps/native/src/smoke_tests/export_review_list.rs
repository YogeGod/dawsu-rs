//! P3-01 S3: Export's per-moment review list names each unmatched moment, and a click or Enter on
//! a row moves the playhead to that moment while Export stays open.

use super::{build_harness, click_menu_item, copy_synthetic_multi_diff, open_copied_map, step_until};
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::kittest::Queryable;
use std::fs;
use std::time::Duration;

const ROW: &str = "Outside Match within · 6 ms";

fn position(harness: &egui_kittest::Harness<'_, crate::Native>) -> f64 {
    harness.state().app.position_ms()
}

#[test]
fn review_list_names_the_unmatched_moment_and_jumps_to_it() {
    let scratch = Scratch::new("kittest-export-review-list");
    let (source, target) = copy_synthetic_multi_diff(&scratch);
    // Move one target hit 6 ms later: the source moment at 1500 ms misses Match within 5.
    let shifted = fs::read_to_string(&target).unwrap().replace(",1500,1,0,", ",1506,1,0,");
    fs::write(&target, shifted).unwrap();

    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    click_menu_item(&mut harness, "File", "Export…");
    step_until(&mut harness, Duration::from_secs(10), |n| {
        let st = n.app.export_status();
        !st.running && !st.waiting && st.preview.is_some()
    });
    harness.run_steps(3);
    assert_eq!(position(&harness), 0.0);

    // The Unmatched group is open and its first row names the reason and the distance.
    assert!(harness.query_by_label("Unmatched (1)").is_some());
    assert!(harness.query_by_label("Matched (3)").is_some());
    harness.get_by_label(ROW).scroll_to_me();
    harness.run_steps(3);

    // Clicking the row moves the playhead to the source moment; Export stays open.
    harness.get_by_label(ROW).click();
    harness.run_steps(3);
    assert_eq!(position(&harness), 1500.0);
    assert!(harness.state().export.open, "a jump keeps Export open");

    // Keyboard: focus the row and press Enter.
    harness.state_mut().app.seek(0.0);
    harness.run_steps(2);
    assert_eq!(position(&harness), 0.0);
    harness.get_by_label(ROW).focus();
    harness.run_steps(2);
    assert!(harness.get_by_label(ROW).is_focused(), "the row takes keyboard focus");
    harness.key_press(egui::Key::Enter);
    harness.run_steps(3);
    assert_eq!(position(&harness), 1500.0);
    assert!(harness.state().export.open, "Enter on a row keeps Export open");
    assert!(harness.state().app.export_status().write_id.is_none(), "Enter on a row never starts a write");
}

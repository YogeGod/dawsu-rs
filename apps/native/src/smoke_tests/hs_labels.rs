//! P3-01 S4: Export, Copy hitsounds and Shared Base name the same options the same way
//! (`hs_labels`), and no window shows a retired label.

use super::{build_harness, click_menu_item, copy_synthetic_multi_diff, open_copied_map};
use crate::hs_labels::*;
use dawsu_test_support::Scratch;
use egui_kittest::kittest::Queryable;

fn assert_labels(harness: &egui_kittest::Harness<'_, crate::Native>, window: &str, shown: &[&str]) {
    for label in shown {
        assert!(harness.query_by_label(label).is_some(), "{window} shows {label:?}");
    }
    for label in RETIRED {
        assert!(harness.query_by_label(label).is_none(), "{window} no longer shows {label:?}");
    }
}

#[test]
fn export_copy_and_shared_base_use_the_shared_labels() {
    let scratch = Scratch::new("kittest-hs-labels");
    let (source, _target) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);

    click_menu_item(&mut harness, "File", "Export…");
    harness.run_steps(3);
    assert!(harness.state().export.open);
    harness.get_by_label("Settings").click();
    harness.run_steps(3);
    assert_labels(&harness, "Export", &[MATCH_WITHIN, TWO_HITS, COPY_VOLUMES, EXPORT_MUTE_UNMATCHED]);
    harness.key_press(eframe::egui::Key::Escape);
    harness.run_steps(3);
    assert!(!harness.state().export.open);

    click_menu_item(&mut harness, "Map", "Copy hitsounds…");
    harness.run_steps(3);
    assert!(harness.state().copy.open);
    harness.get_by_label("Advanced options").click();
    harness.run_steps(8);
    assert_labels(&harness, "Copy hitsounds", &[MATCH_WITHIN, TWO_HITS, COPY_VOLUMES, COPY_MUTE_BY_DIVISOR, COPY_TICK_SAMPLES, COPY_SLIDE_SAMPLES]);
    harness.key_press(eframe::egui::Key::Escape);
    harness.run_steps(3);
    assert!(!harness.state().copy.open);

    click_menu_item(&mut harness, "Map", "Shared Base layer…");
    harness.run_steps(3);
    assert_labels(&harness, "Shared Base", &[MATCH_WITHIN]);
}

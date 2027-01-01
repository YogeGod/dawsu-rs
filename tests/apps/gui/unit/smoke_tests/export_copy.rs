//! Copy's switches in Export: a wrong value, Esc, the write, and the `1024x640` cramped layout. Search
//! for the old window finds Export. Export's own journeys are in `export/smoke.rs`.

use super::{
    CRAMPED_SIZE, CTRL, assert_label_in_viewport, build_harness, build_harness_with_size, copy_synthetic_multi_diff, open_copied_map, replace_focused_text,
};
use crate::Native;
use dawsu_test_support::Scratch;
use eframe::egui::{self, accesskit::Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use std::fs;
use std::time::Instant;

/// Opens More options at the end of Export's settings and scrolls to `label`.
pub(super) fn open_more_options(harness: &mut Harness<'_, Native>, label: &str) {
    harness.get_by_label("Settings").click();
    harness.run_steps(8);
    harness.get_by_label("More options").scroll_to_me();
    harness.run_steps(20);
    harness.get_by_label("More options").click();
    harness.run_steps(10);
    harness.get_by_label(label).scroll_to_me();
    harness.run_steps(20);
}

/// The journey that the Copy window had: a wrong value writes nothing, Escape leaves the difficulty
/// alone, and the next try with a good value writes.
#[test]
fn copy_hitsounds_validation_cancel_hygiene_and_review_write_flow() {
    let t0 = Instant::now();
    let scratch = Scratch::new("kittest-copy-journey");
    let (source, target) = copy_synthetic_multi_diff(&scratch);
    let original_target_bytes = fs::read(&target).expect("read original target .osu");
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    crate::export::smoke::open_export(&mut harness);

    open_more_options(&mut harness, crate::hs_labels::COPY_MUTE_BY_DIVISOR);
    harness.get_by_role_and_label(Role::CheckBox, crate::hs_labels::COPY_MUTE_BY_DIVISOR).click();
    harness.run_steps(3);
    harness.get_by_role_and_label(Role::TextInput, "Beat divisors").scroll_to_me();
    harness.run_steps(20);
    harness.get_by_role_and_label(Role::TextInput, "Beat divisors").click();
    harness.run_steps(2);
    super::replace_focused_text(&mut harness, "0");
    harness.run_steps(3);
    assert_eq!(harness.get_by_role_and_label(Role::TextInput, "Beat divisors").value().as_deref(), Some("0"));
    assert!(harness.get_by_label(crate::export::smoke::ONE).accesskit_node().is_disabled(), "no export with a list that is none");

    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    assert!(!harness.state().export.open);
    assert_eq!(fs::read(&target).expect("read target after Esc"), original_target_bytes, "Esc leaves the target .osu untouched");

    // The window still has the wrong list, as it keeps its other settings.
    super::click_menu_item(&mut harness, "File", "Export…");
    harness.run_steps(10);
    harness.get_by_role_and_label(Role::SpinButton, "Muted sample number").scroll_to_me();
    harness.run_steps(20);
    harness.get_by_role_and_label(Role::SpinButton, "Muted sample number").click();
    harness.run_steps(2);
    super::replace_focused_text(&mut harness, "abc");
    harness.key_press(egui::Key::Enter);
    harness.run_steps(3);
    let muted = harness.get_by_role_and_label(Role::SpinButton, "Muted sample number").accesskit_node().numeric_value();
    assert_eq!(muted, Some(-1.0), "Keep stays when the text is no number");
    harness.get_by_role_and_label(Role::TextInput, "Beat divisors").scroll_to_me();
    harness.run_steps(20);
    harness.get_by_role_and_label(Role::TextInput, "Beat divisors").click();
    harness.run_steps(2);
    super::replace_focused_text(&mut harness, "1, 4");
    harness.run_steps(3);
    super::project_file::shoot(&mut harness, "more-options-mute");
    crate::export::smoke::ready(&mut harness, crate::export::smoke::ONE);
    harness.get_by_label("Include Hard").click();
    harness.run_steps(3);
    assert!(harness.query_by_label("Switch on a difficulty first").is_some());
    assert!(harness.get_by_role_and_label(Role::Button, "Export").accesskit_node().is_disabled());
    assert_eq!(fs::read(&target).unwrap(), original_target_bytes);
    harness.get_by_label("Include Hard").click();
    crate::export::smoke::ready(&mut harness, crate::export::smoke::ONE);
    crate::export::smoke::export(&mut harness, crate::export::smoke::ONE);
    assert!(harness.state().app.error().is_none());
    let written_bytes = fs::read(&target).expect("read exported target .osu");
    assert_ne!(written_bytes, original_target_bytes);
    assert!(String::from_utf8(written_bytes).expect("target .osu must be valid UTF-8").contains("[HitObjects]"));
    eprintln!("[timing] copy_hitsounds_journey: {} ms", t0.elapsed().as_millis());
}

#[test]
fn export_and_copy_primary_controls_fit_inside_cramped_viewport() {
    let t0 = Instant::now();
    let scratch = Scratch::new("kittest-export-copy-cramped");
    let (source, _target) = copy_synthetic_multi_diff(&scratch);

    let mut harness = build_harness_with_size(&scratch, CRAMPED_SIZE);
    open_copied_map(&mut harness, source);

    // 1. Export at 1024x640: Export, Settings and Close must fit inside viewport.
    crate::export::smoke::open_export(&mut harness);
    assert_label_in_viewport(&harness, crate::export::smoke::ONE, "Export 1024x640 primary action");
    assert_label_in_viewport(&harness, "Settings", "Export 1024x640");
    let close_buttons: Vec<_> = harness.query_all_by_label("Close").collect();
    assert!(!close_buttons.is_empty(), "Export 1024x640 must have Close button");
    for btn in close_buttons {
        super::assert_rect_in_viewport(btn.rect(), harness.ctx.content_rect(), "Export 1024x640 -> Close");
    }

    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    assert!(!harness.state().export.open);

    // 2. Copy's switches in Export at 1024x640: the button and Close still fit with them open.
    crate::export::smoke::open_export(&mut harness);
    open_more_options(&mut harness, crate::hs_labels::COPY_MUTE_BY_DIVISOR);
    assert_label_in_viewport(&harness, crate::hs_labels::COPY_MUTE_BY_DIVISOR, "More options 1024x640");
    assert_label_in_viewport(&harness, crate::export::smoke::ONE, "More options 1024x640 primary action");
    let close_buttons: Vec<_> = harness.query_all_by_label("Close").collect();
    assert!(!close_buttons.is_empty(), "More options 1024x640 must have Close button");
    for btn in close_buttons {
        super::assert_rect_in_viewport(btn.rect(), harness.ctx.content_rect(), "More options 1024x640 -> Close");
    }
    super::project_file::shoot(&mut harness, "more-options-cramped");

    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    assert!(!harness.state().export.open);
    eprintln!("[timing] export_and_copy_cramped: {} ms", t0.elapsed().as_millis());
}

#[test]
fn a_search_for_copy_hitsounds_opens_export() {
    let scratch = Scratch::new("kittest-search-copy");
    let (source, _target) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    harness.key_press_modifiers(CTRL, egui::Key::K);
    harness.run_steps(3);
    replace_focused_text(&mut harness, "copy hitsounds");
    harness.run_steps(2);
    harness.key_press(egui::Key::Enter);
    harness.run_steps(3);
    assert!(harness.state().export.open);
}

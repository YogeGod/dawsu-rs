//! Phase 1 user-journey tests: Copy hitsounds (`copy_dialog.rs`) and Output review (`prompts.rs`),
//! including Cancel/Esc hygiene, and Export beside them in the `1024x640` cramped layout. Export's
//! own journeys are in `export/smoke.rs`.

use super::{
    CRAMPED_SIZE, assert_label_in_viewport, build_harness, build_harness_with_size, click_menu_item, copy_synthetic_multi_diff, open_copied_map, step_until,
};
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::kittest::{NodeT, Queryable};
use std::fs;
use std::time::{Duration, Instant};

#[test]
fn copy_hitsounds_validation_cancel_hygiene_and_review_write_flow() {
    let t0 = Instant::now();
    let scratch = Scratch::new("kittest-copy-journey");
    let (source, target) = copy_synthetic_multi_diff(&scratch);
    let original_target_bytes = fs::read(&target).expect("read original target .osu");

    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    assert!(harness.state().app.error().is_none());

    // 1. Open Map -> Copy hitsounds… via real menu.
    click_menu_item(&mut harness, "Map", "Copy hitsounds…");
    assert!(harness.state().copy.open, "Map -> Copy hitsounds… must open Copy dialog");
    assert!(harness.query_all_by_label("Copy hitsounds").count() >= 1, "Copy hitsounds modal heading should render");

    // 2. No target selected -> clicking Review output must show clear error and NOT mutate state.
    let review_btn = harness.get_by_label("Review output");
    let review_rect = review_btn.rect();
    review_btn.click();
    harness.run_steps(3);
    assert!(
        harness.query_by_label("Select at least one target difficulty.").is_some(),
        "Missing target must show clear validation feedback (copy.open={}, review_rect={review_rect:?}, busy={}, output_review={})",
        harness.state().copy.open,
        harness.state().app.is_busy(),
        harness.state().app.output_review().is_some(),
    );
    assert!(harness.state().app.output_review().is_none());
    assert!(harness.state().copy.open);

    // 3. Select target 'Hard', open Advanced options, scroll down to slider-end mute fields,
    //    enable muting, and enter invalid divisors.
    harness.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Hard").click();
    harness.run_steps(2);
    assert_eq!(
        harness.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Hard").accesskit_node().toggled(),
        Some(egui::accesskit::Toggled::True),
        "Clicking 'Hard' switch must check the target difficulty"
    );
    harness.get_by_label("Advanced options").click();
    // CollapsingHeader expands over ~83 ms (5 frames at 60 Hz); let it settle before scrolling.
    harness.run_steps(8);
    let adv_pos = harness.get_by_label("Advanced options").rect().center();
    super::scroll_at(&mut harness, adv_pos, -450.0);
    harness.run_steps(4);
    harness.get_by_role_and_label(egui::accesskit::Role::CheckBox, crate::hs_labels::COPY_MUTE_BY_DIVISOR).click();
    harness.run_steps(3);

    // Focus the Beat divisors input via its accessible label, replace with invalid "0".
    let div_input = harness
        .query_by_role_and_label(egui::accesskit::Role::TextInput, "Beat divisors (highest priority first)")
        .expect("Beat divisors text input should be accessible by role and label");
    assert!(!div_input.accesskit_node().is_disabled(), "Beat divisors input must enable once Mute slider ends by beat divisor is checked");
    div_input.click();
    harness.run_steps(2);
    super::replace_focused_text(&mut harness, "0");
    let div_val = harness.get_by_role_and_label(egui::accesskit::Role::TextInput, "Beat divisors (highest priority first)").accesskit_node().value();

    harness.get_by_label("Review output").click();
    harness.run_steps(3);
    assert!(
        harness.query_by_label("Use positive whole numbers for beat divisors.").is_some(),
        "Invalid divisor must show clear feedback without mutating state (div_val={div_val:?}, hard_checked={:?}, stale_err={}, copy.open={}, busy={}, output_review={})",
        harness.query_by_role_and_label(egui::accesskit::Role::CheckBox, "Hard").and_then(|n| n.accesskit_node().toggled()),
        harness.query_by_label("Select at least one target difficulty.").is_some(),
        harness.state().copy.open,
        harness.state().app.is_busy(),
        harness.state().app.output_review().is_some(),
    );
    assert!(harness.state().app.output_review().is_none());

    // Fix divisors, enter invalid muted sample index "abc".
    harness.get_by_role_and_label(egui::accesskit::Role::TextInput, "Beat divisors (highest priority first)").click();
    harness.run_steps(2);
    super::replace_focused_text(&mut harness, "1, 4");

    harness.get_by_role_and_label(egui::accesskit::Role::TextInput, "Muted sample index").click();
    harness.run_steps(2);
    super::replace_focused_text(&mut harness, "abc");

    harness.get_by_label("Review output").click();
    harness.run_steps(3);
    assert!(
        harness.query_by_label("Enter a valid custom sample index, or leave it blank to keep the existing index.").is_some(),
        "Invalid muted sample index must show clear feedback"
    );
    assert!(harness.state().app.output_review().is_none());

    // 4. Press Escape -> closes cleanly with zero partial state and disk untouched.
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    assert!(!harness.state().copy.open, "Esc must close Copy dialog");
    assert!(harness.state().app.output_review().is_none());
    assert_eq!(fs::read(&target).expect("read target after copy Esc"), original_target_bytes, "Esc from Copy dialog must leave target .osu untouched");

    // 5. Re-open Copy dialog -> must have clean defaults (no stale error message), run valid flow!
    click_menu_item(&mut harness, "Map", "Copy hitsounds…");
    assert!(harness.state().copy.open);
    assert!(
        harness.query_by_label("Enter a valid custom sample index, or leave it blank to keep the existing index.").is_none(),
        "Re-opened Copy dialog must have zero stale error state"
    );
    harness.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Hard").click();
    harness.run_steps(2);
    harness.get_by_label("Review output").click();
    step_until(&mut harness, Duration::from_secs(10), |n| !n.app.is_busy() && n.app.output_review().is_some());
    harness.run_steps(2);

    assert!(!harness.state().copy.open, "Copy dialog should close once Review output submits");
    assert!(harness.query_by_label("Files this action will write").is_some(), "Output review modal should render files summary");
    harness.get_by_label("Write files").click();
    step_until(&mut harness, Duration::from_secs(10), |n| !n.app.is_busy() && n.app.output_review().is_none());
    harness.run_steps(2);

    assert!(harness.state().app.error().is_none(), "Copy hitsounds must succeed with zero errors");
    let written_bytes = fs::read(&target).expect("read copied target .osu");
    assert_ne!(written_bytes, original_target_bytes, "Copy hitsounds must write updated target .osu");
    let written_text = String::from_utf8(written_bytes).expect("target .osu must be valid UTF-8");
    assert!(written_text.contains("[HitObjects]"));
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

    // 2. Copy hitsounds at 1024x640 (including expanded Advanced options): Review output + Cancel fit.
    click_menu_item(&mut harness, "Map", "Copy hitsounds…");
    assert!(harness.state().copy.open);
    assert_label_in_viewport(&harness, "Review output", "Copy hitsounds 1024x640");
    assert_label_in_viewport(&harness, "Cancel", "Copy hitsounds 1024x640");

    harness.get_by_label("Advanced options").click();
    harness.run_steps(2);
    assert_label_in_viewport(&harness, "Review output", "Copy hitsounds expanded 1024x640");
    assert_label_in_viewport(&harness, "Cancel", "Copy hitsounds expanded 1024x640");

    harness.get_by_label("Cancel").click();
    harness.run_steps(2);
    assert!(!harness.state().copy.open);
    eprintln!("[timing] export_and_copy_cramped: {} ms", t0.elapsed().as_millis());
}

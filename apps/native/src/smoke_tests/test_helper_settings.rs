//! Public beta helper (plan `2026-12-12-public-beta-helper`, task 2): the first-start question,
//! the Preferences switches and the Help menu rows. Off means no mascot and no worker thread.

use super::test_helper::{build_helper_harness_with, with_helper};
#[cfg(feature = "test-helper")]
use crate::debug_drawer::test_helper::DEVELOPER_LABEL;
use crate::debug_drawer::test_helper::{
    self as helper, MASCOT_LABEL, MENU_OPEN, MENU_TOGGLE, SHOW_LABEL, WELCOME_LATER, WELCOME_NO, WELCOME_TITLE, WELCOME_YES,
};
use crate::theme;
use dawsu_application::{Application, HelperPreferences};
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
#[cfg(feature = "test-helper")]
use std::sync::atomic::Ordering;
#[cfg(feature = "test-helper")]
use std::time::{Duration, Instant};

const SIZE: egui::Vec2 = egui::vec2(1280.0, 800.0);

fn first_start(scratch: &Scratch) -> Harness<'static, crate::Native> {
    let (mut harness, _) = build_helper_harness_with(scratch, SIZE, 1.0, HelperPreferences::default());
    for _ in 0..3 {
        harness.step();
    }
    harness
}

#[test]
fn first_start_asks_once_and_no_keeps_the_helper_away() {
    let scratch = Scratch::new("helper-welcome-no");
    let mut harness = first_start(&scratch);
    assert!(harness.query_by_label(WELCOME_TITLE).is_some(), "the first start asks");
    assert!(harness.query_by_label(WELCOME_LATER).is_some(), "the question says it can be changed later");
    assert!(harness.query_by_label(MASCOT_LABEL).is_none(), "no mascot before the answer");
    #[cfg(feature = "test-helper")]
    assert!(!with_helper(&harness, |h| h.has_worker()), "no helper thread before the answer");

    harness.get_by_label(WELCOME_NO).click();
    for _ in 0..3 {
        harness.step();
    }
    assert_eq!(harness.state().app.preferences().helper, HelperPreferences { asked: true, ..HelperPreferences::default() });
    assert!(harness.query_by_label(WELCOME_TITLE).is_none(), "the question is gone");
    assert!(harness.query_by_label(MASCOT_LABEL).is_none(), "No: no mascot");
    #[cfg(feature = "test-helper")]
    assert!(!with_helper(&harness, |h| h.has_worker()), "No: no helper thread");
    drop(harness);

    // The next start reads the answer and never asks again.
    let mut again = first_start(&scratch);
    again.step();
    assert!(again.query_by_label(WELCOME_TITLE).is_none(), "the question is never asked again");
    assert!(again.query_by_label(MASCOT_LABEL).is_none());
}

#[test]
fn yes_shows_the_helper_and_opens_it() {
    let scratch = Scratch::new("helper-welcome-yes");
    let mut harness = first_start(&scratch);
    harness.get_by_label(WELCOME_YES).click();
    for _ in 0..3 {
        harness.step();
    }
    let prefs = harness.state().app.preferences().helper;
    assert!(prefs.asked && prefs.enabled, "Yes turns the helper on: {prefs:?}");
    // The developer tools (Claude chat, checklist) come on by themselves in test builds only.
    assert_eq!(prefs.developer, cfg!(feature = "test-helper"));
    #[cfg(feature = "test-helper")]
    assert_eq!(with_helper(&harness, |h| h.has_worker()), cfg!(feature = "test-helper"), "the helper thread runs only with the developer tools");
    assert!(harness.query_by_label(MASCOT_LABEL).is_some(), "Yes: the mascot shows");
    assert!(with_helper(&harness, |h| h.panel.open), "Yes opens the panel once, to explain itself");
}

#[test]
#[cfg(feature = "test-helper")]
fn turning_the_helper_off_removes_the_mascot_and_stops_the_thread() {
    let scratch = Scratch::new("helper-turn-off");
    let (mut harness, _) = build_helper_harness_with(&scratch, SIZE, 1.0, helper::ALL_ON);
    harness.step();
    assert!(harness.query_by_label(MASCOT_LABEL).is_some());
    #[cfg(feature = "test-helper")]
    let alive = with_helper(&harness, |h| h.worker_alive());
    harness.state_mut().app.update_preferences(|p| p.helper.enabled = false);
    harness.step();
    harness.step();
    assert!(harness.query_by_label(MASCOT_LABEL).is_none(), "off: no mascot");
    #[cfg(feature = "test-helper")]
    assert!(!with_helper(&harness, |h| h.has_worker()), "off: the worker is let go");
    let deadline = Instant::now() + Duration::from_secs(60);
    while alive.load(Ordering::SeqCst) {
        assert!(Instant::now() < deadline, "the helper thread never ended");
        std::thread::sleep(Duration::from_millis(10));
    }
    // On again: the mascot and the thread come back.
    harness.state_mut().app.update_preferences(|p| p.helper.enabled = true);
    harness.step();
    harness.step();
    assert!(harness.query_by_label(MASCOT_LABEL).is_some(), "on again: the mascot is back");
    #[cfg(feature = "test-helper")]
    assert!(with_helper(&harness, |h| h.has_worker()), "on again: the worker runs");
}

/// A harness that draws only `draw` over a scratch application.
fn panel_harness(scratch: &Scratch, draw: fn(&mut egui::Ui, &mut Application)) -> Harness<'static, Application> {
    let app = Application::headless_persistent(scratch.path("data"));
    Harness::builder().with_size(egui::vec2(480.0, 400.0)).allow_missing_glyphs().build_ui_state(
        move |ui, app: &mut Application| {
            theme::apply(ui.ctx());
            draw(ui, app);
        },
        app,
    )
}

#[test]
fn the_preferences_switches_turn_the_helper_and_its_developer_tools_on_and_off() {
    let scratch = Scratch::new("helper-prefs-section");
    let mut harness = panel_harness(&scratch, helper::settings::section);
    harness.run();
    harness.get_by_label(SHOW_LABEL).click();
    harness.run();
    let prefs = harness.state().preferences().helper;
    assert!(prefs.enabled && prefs.asked && !prefs.developer, "the switch turns it on and answers the first-start question: {prefs:?}");
    #[cfg(feature = "test-helper")]
    {
        harness.get_by_label(DEVELOPER_LABEL).click();
        harness.run();
        assert!(harness.state().preferences().helper.developer);
    }
    #[cfg(not(feature = "test-helper"))]
    assert!(harness.query_by_label("Developer tools").is_none());
    harness.get_by_label(SHOW_LABEL).click();
    harness.run();
    assert!(!harness.state().preferences().helper.enabled);
    let saved = Application::headless_persistent(scratch.path("data"));
    assert_eq!(saved.preferences().helper, harness.state().preferences().helper, "the switches are saved");
}

#[test]
fn the_help_menu_turns_the_helper_on_and_opens_it() {
    let scratch = Scratch::new("helper-help-menu");
    let mut harness = panel_harness(&scratch, |ui, app| {
        helper::settings::help_menu(ui, app);
    });
    harness.run();
    assert!(harness.query_by_label(MENU_TOGGLE).is_some(), "the Help menu has the on/off row");
    harness.get_by_label(MENU_OPEN).click();
    harness.run();
    let prefs = harness.state().preferences().helper;
    assert!(prefs.enabled && prefs.asked, "opening the helper from Help turns it on: {prefs:?}");
    harness.get_by_label(MENU_TOGGLE).click();
    harness.run();
    assert!(!harness.state().preferences().helper.enabled, "the Help row turns it off again");
}

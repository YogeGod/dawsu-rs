//! What the Inspector, the Mixer, Preferences and other windows say about the state they are in.

use super::{CTRL, build_harness, click_now, copy_synthetic_multi_diff, drag_via, open_copied_map, settle_jobs};
use crate::Native;
use dawsu_application::ExportOptions;
use dawsu_foundation::{Hitsound, SampleSet};
use dawsu_hitsounding::copy::{CopyOptions, FallbackSound};
use dawsu_test_support::Scratch;
use eframe::egui;
use eframe::egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use std::time::{Duration, Instant};

fn opened(scratch: &Scratch) -> Harness<'static, Native> {
    let (source, _) = copy_synthetic_multi_diff(scratch);
    let mut h = build_harness(scratch);
    open_copied_map(&mut h, source);
    h.state_mut().app.reset_fresh_open_for_tests();
    h.run_steps(2);
    h
}

#[test]
fn a_section_floats_where_it_is_dropped_the_second_time_too() {
    let scratch = Scratch::new("inspector-float-twice");
    let mut h = opened(&scratch);
    let float_at = |h: &mut Harness<'_, Native>, to: egui::Pos2| {
        let header = h.get_by_role_and_label(Role::Button, "Sample & Routing").rect().center();
        drag_via(h, header, to, to);
        h.run_steps(5);
        h.get_by_label("Dock").rect().min
    };
    let first = float_at(&mut h, egui::pos2(700.0, 200.0));
    h.get_by_label("Dock").click();
    h.run_steps(3);
    assert!(h.query_by_label("Dock").is_none(), "the section is back in the Inspector");
    let second = float_at(&mut h, egui::pos2(1000.0, 350.0));
    assert!((second - first - egui::vec2(300.0, 150.0)).length() < 2.0, "dropped 300 px right and 150 px down, but it went from {first:?} to {second:?}");
}

#[test]
fn n_stays_where_it_is_when_coverage_says_all_clear() {
    let scratch = Scratch::new("coverage-n-all-clear");
    let mut h = opened(&scratch);
    h.key_press_modifiers(CTRL, egui::Key::A);
    h.run_steps(2);
    h.key_press(egui::Key::Delete);
    h.run_steps(2);
    h.state_mut().app.seek(0.0);
    h.key_press(egui::Key::N);
    h.run_steps(2);
    assert_eq!(h.state().app.position_ms(), 1000.0, "without a fallback sound N goes to the first empty object");

    let sound = FallbackSound { set: SampleSet::Soft, sound: Hitsound::Normal, volume: 80 };
    let copy = CopyOptions { fallback_sound: Some(sound), ..Default::default() };
    let app = &mut h.state_mut().app;
    app.request_export_preview(ExportOptions { copy, ..Default::default() }).unwrap();
    app.gains_changed();
    app.seek(0.0);
    h.run_steps(2);
    let scene = h.state().scene.as_ref().unwrap();
    let listed = crate::coverage::normalize(&scene.coverage, &crate::coverage::moments(scene)).issues;
    assert_eq!(crate::coverage::badge_text(listed.len()), "All clear");
    h.key_press(egui::Key::N);
    h.run_steps(2);
    assert_eq!(h.state().app.position_ms(), 0.0, "N went to an object that Coverage does not list");
}

#[test]
fn the_grey_trash_button_says_why_it_is_grey() {
    let scratch = Scratch::new("drum-setup-grey-trash");
    let mut h = opened(&scratch);
    h.state_mut().drum_ui.setup = true;
    h.run_steps(3);
    settle_jobs(&mut h, "after opening Drum Map Setup");
    assert!(h.get_by_label("Remove drum map").accesskit_node().is_disabled(), "a built-in drum map is active");
    h.get_by_label("Remove drum map").hover();
    h.run_steps(60);
    assert!(h.query_by_label("Built-in and pack presets cannot be removed").is_some(), "the grey button gives no reason");
}

#[test]
fn a_vst3_file_that_was_read_after_drum_map_setup_closed_still_answers() {
    let scratch = Scratch::new("drum-setup-late-vst3");
    let mut h = opened(&scratch);
    let file = scratch.path("Broken.vst3");
    std::fs::write(&file, "no plug-in").unwrap();
    let app = &mut h.state_mut().app;
    app.set_vst3_manager_for_test(
        dawsu_application::vst3::Vst3Manager::with_search_dirs(Vec::new())
            .with_host_executable(scratch.path("missing-host.exe"))
            .with_blacklist_path(scratch.path("data").join("vst3-blacklist.json")),
    );
    app.spawn_vst3_pick(&file, dawsu_application::vst3::Vst3PickFor::DrumKit).unwrap();
    let start = Instant::now();
    while h.state().app.error().is_none() && start.elapsed() < Duration::from_secs(3) {
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!h.state().drum_ui.setup, "the window stays closed");
    let error = h.state().app.error().unwrap_or_default();
    assert!(error.starts_with("Load VST3 Broken: "), "the file cannot be loaded, but the message is {error:?}");
}

#[test]
fn the_drums_tab_says_what_a_click_does_from_keysounds() {
    let scratch = Scratch::new("drums-tab-tip-from-keysounds");
    let mut h = opened(&scratch);
    for tab in ["Drums", "Keysounds"] {
        let at = h.get_by_role_and_label(Role::Button, tab).rect().center();
        click_now(&mut h, at, egui::Modifiers::NONE);
        h.run_steps(3);
    }
    assert!(h.state().keys_mode && h.state().drum_view.as_ref().is_some_and(|v| v.enabled), "Keysounds was opened from Drums");
    h.get_by_role_and_label(Role::Button, "Drums").hover();
    h.run_steps(60);
    // The small tab writes "Drums: show the lanes as drum rows".
    assert!(h.query_by_label_contains("how the lanes as drum rows").is_some(), "the tip promises something else than the click does");
}

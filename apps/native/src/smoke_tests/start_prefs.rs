//! KS-COV-T3: headless journeys through every Preferences tab and the start screen, on scratch
//! data only. No file picker, folder window, network check or VST3 scan is started.

use super::{build_harness, copy_synthetic_multi_diff, open_copied_map};
use crate::Native;
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

fn click_first(harness: &mut Harness<'_, Native>, label: &str) {
    harness.query_all_by_label(label).next().unwrap_or_else(|| panic!("missing {label:?}")).click();
    harness.run_steps(3);
}

fn has(harness: &Harness<'_, Native>, label: &str) -> bool {
    harness.query_by_label(label).is_some()
}

#[test]
fn preferences_every_tab_toggles_and_resets_on_scratch_data() {
    let _palette = super::palette_lock();
    let scratch = Scratch::new("kittest-prefs-tabs");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);

    // General: scale buttons, the controls preset, Save & Export switches, recovery interval.
    harness.state_mut().prefs.show_tab("general");
    harness.run_steps(3);
    click_first(&mut harness, "Reset scale to 100%");
    click_first(&mut harness, "DAW-like keys");
    assert_eq!(harness.state().app.preferences().key_preset, "DAW");
    click_first(&mut harness, "osu! editor controls");
    assert_eq!(harness.state().app.preferences().key_preset, "osu!");
    let clean = harness.state().app.preferences().clean_redundant_greenlines;
    click_first(&mut harness, "Clean redundant greenlines on Save & Export");
    assert_ne!(harness.state().app.preferences().clean_redundant_greenlines, clean);
    let reload = harness.state().app.preferences().reload_osu_after_save;
    click_first(&mut harness, "Reload osu! editor after Save");
    assert_ne!(harness.state().app.preferences().reload_osu_after_save, reload);
    let on_top = harness.state().app.preferences().vst3_always_on_top;
    harness.get_by_label("Keep plugin windows always on top").scroll_to_me();
    harness.run_steps(3);
    click_first(&mut harness, "Keep plugin windows always on top");
    assert_ne!(harness.state().app.preferences().vst3_always_on_top, on_top);

    // Folders with a map open shows the mapset rows; Editor view flips every panel switch twice.
    harness.state_mut().prefs.show_tab("folders");
    harness.run_steps(3);
    assert!(has(&harness, "Current mapset"));
    harness.state_mut().prefs.show_tab("view");
    harness.run_steps(3);
    for label in [
        "Show lane names",
        "Show beat step-sequencer pads on lane rows",
        "Reduce motion (keep Return-to-Playback anchor steady)",
        "Show Side Panel",
        "Show Left Inspector panel",
        "Show Volume and Mixer panel",
    ] {
        click_first(&mut harness, label);
        click_first(&mut harness, label);
    }

    // Shortcuts: preset buttons, the search filter, capture a key, clear one, reset all.
    harness.state_mut().prefs.show_tab("shortcuts");
    harness.run_steps(3);
    click_first(&mut harness, "DAW-like");
    click_first(&mut harness, "osu!");
    let id = harness.state().app.shortcuts().first().map(|(id, _, _)| id.to_string()).expect("a shortcut");
    harness.state_mut().prefs.capturing = Some(id);
    harness.run_steps(2);
    harness.key_press(egui::Key::F7);
    harness.run_steps(3);
    assert!(harness.state().prefs.capturing.is_none(), "a key press ends the capture");
    click_first(&mut harness, "Clear");
    click_first(&mut harness, "Reset all");
    click_first(&mut harness, "Reset all shortcuts");

    // MIDI & VST3 renders its port list and sampler rows without scanning; Updates without checking.
    harness.state_mut().prefs.show_tab("midi");
    harness.run_steps(3);
    assert!(has(&harness, "Scan VST3 plug-ins"));
    click_first(&mut harness, "Refresh");
    harness.state_mut().prefs.show_tab("updates");
    harness.run_steps(3);
    assert!(has(&harness, "Check for updates"));
    let auto = harness.state().app.preferences().auto_check_updates;
    click_first(&mut harness, "Check for updates automatically");
    assert_ne!(harness.state().app.preferences().auto_check_updates, auto);

    // Colors: its Defaults footer button.
    harness.state_mut().prefs.show_tab("colours");
    harness.run_steps(3);
    click_first(&mut harness, "Defaults");

    // This map: the scope tab, the hitsounding-mode switch.
    click_first(&mut harness, "This map");
    assert!(has(&harness, "Song offset (ms)"));
    click_first(&mut harness, "Hitsounding mode (show drawn hits as live circles)");
    click_first(&mut harness, "Hitsounding mode (show drawn hits as live circles)");
    click_first(&mut harness, "App");
    assert!(harness.state().prefs.open);
    assert!(harness.state().app.error().is_none(), "{:?}", harness.state().app.error());
}

#[test]
fn start_screen_songs_index_cache_lives_in_the_app_data_root() {
    let scratch = Scratch::new("kittest-start-songs-cache");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let songs = source.parent().and_then(|mapset| mapset.parent()).expect("scratch root").to_path_buf();
    let mut harness = build_harness(&scratch);
    harness.state_mut().app.update_preferences(|p| p.songs_folder = songs);
    let cache = harness.state().app.data_root().join("songs-index");
    for _ in 0..100 {
        harness.run_steps(2);
        if cache.is_dir() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(cache.is_dir(), "the Songs index cache must be written under the app's data root, not the real LOCALAPPDATA");
}

#[test]
fn always_on_top_switch_survives_a_restart() {
    // Persistent app (writes preferences.json in the scratch data root), driven through the real switch.
    let scratch = Scratch::new("kittest-prefs-on-top-restart");
    let data = scratch.path("data");
    let app = dawsu_application::Application::headless_persistent(data.clone());
    let state = Native::new(app, std::sync::Arc::new(crate::updater::StagedUpdate::default()), 1.0);
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1600.0, 900.0))
        .with_step_dt(1.0 / 60.0)
        .allow_missing_glyphs()
        .with_context_setup(|ctx| {
            crate::theme::apply(ctx);
            ctx.options_mut(|o| o.quit_shortcuts.clear());
        })
        .build_ui_state(|ui, native: &mut Native| native.draw_ui(ui), state);
    let on_top = harness.state().app.preferences().vst3_always_on_top;
    harness.state_mut().prefs.show_tab("general");
    harness.run_steps(3);
    harness.get_by_label("Keep plugin windows always on top").scroll_to_me();
    harness.run_steps(3);
    click_first(&mut harness, "Keep plugin windows always on top");
    let restarted = dawsu_application::Application::headless_persistent(data);
    assert_ne!(restarted.preferences().vst3_always_on_top, on_top, "the always-on-top switch must be saved and survive a restart");
}

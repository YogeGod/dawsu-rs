//! Headless `egui_kittest` smoke harness for `dawsu-native` (replaces retired Tauri
//! `everyday-check.mjs` for automated UI regression testing on copied fixture maps).

use crate::{Native, theme, updater};
use dawsu_application::Application;
use dawsu_test_support::{Scratch, save_pack_bytes};
use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Builds a headless `egui_kittest` harness running the real `Native::draw_ui` loop in an
/// isolated scratch data directory (no audio device, no `%LOCALAPPDATA%` writes).
pub(crate) fn build_harness(scratch: &Scratch) -> Harness<'static, Native> {
    let app = Application::headless_with_projects(scratch.path("data"));
    let state = Native::new(app, Arc::new(updater::StagedUpdate::default()), 1.0);
    Harness::builder()
        .with_size(egui::vec2(1600.0, 900.0))
        .allow_missing_glyphs()
        .with_context_setup(|ctx| {
            theme::apply(ctx);
            ctx.options_mut(|o| o.quit_shortcuts.clear());
        })
        .build_ui_state(
            |ui, native: &mut Native| {
                native.draw_ui(ui);
            },
            state,
        )
}

/// Copies a save-pack fixture into `scratch/mapset/` and returns the copied `.osu` path.
pub(crate) fn copy_fixture_map(scratch: &Scratch, rel_fixture: &str, file_name: &str) -> PathBuf {
    let mapset = scratch.path("mapset");
    fs::create_dir_all(&mapset).expect("create temp mapset dir");
    let dst = mapset.join(file_name);
    fs::write(&dst, save_pack_bytes(rel_fixture)).expect("write copied fixture .osu");
    dst
}

/// Steps `harness` frames until `ready(native)` becomes true or `timeout` elapses.
pub(crate) fn step_until(
    harness: &mut Harness<'_, Native>,
    timeout: Duration,
    mut ready: impl FnMut(&Native) -> bool,
) {
    let deadline = Instant::now() + timeout;
    loop {
        harness.step();
        if ready(harness.state()) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for Native state (busy={}, error={:?})",
            harness.state().app.is_busy(),
            harness.state().app.error(),
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Opens a copied fixture map through `Native` and steps until the document & scene settle.
pub(crate) fn open_copied_map(harness: &mut Harness<'_, Native>, path: PathBuf) {
    harness.state_mut().app.request_open(path);
    step_until(harness, Duration::from_secs(10), |n| {
        n.app.document().is_some() && !n.app.is_busy() && n.scene.is_some()
    });
    harness.run_steps(2);
}

const CTRL: egui::Modifiers = egui::Modifiers::CTRL.plus(egui::Modifiers::COMMAND);

#[test]
fn start_screen_renders_cleanly_without_document() {
    let scratch = Scratch::new("kittest-start");
    let mut harness = build_harness(&scratch);
    harness.run_steps(3);

    assert!(harness.state().app.document().is_none());
    assert!(harness.state().app.error().is_none());
    assert!(
        harness.query_by_label("Open a map to start hitsounding").is_some(),
        "Start screen should render its primary heading"
    );
}

#[test]
fn open_copied_fixture_edit_undo_redo_and_save_on_disk() {
    let scratch = Scratch::new("kittest-edit-save");
    let map_path = copy_fixture_map(
        &scratch,
        "synthetic/custom-samples-and-edges.osu",
        "dawsu! - Save Pack (dawsu! tests) [Test].osu",
    );
    let original_bytes = fs::read(&map_path).expect("read original fixture copy");

    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map_path.clone());
    assert!(harness.state().app.error().is_none());
    assert!(!harness.state().app.is_dirty());

    let before_hits: usize = harness
        .state()
        .scene
        .as_ref()
        .expect("scene built")
        .lanes
        .iter()
        .map(|l| l.hit_count)
        .sum();
    assert!(before_hits > 0, "fixture should load existing hits");

    // Place a new hit on an existing hit-object timestamp (0 ms) so Save writes into the `.osu`.
    harness.state_mut().app.reset_fresh_open_for_tests();
    harness.run_steps(1);
    let lane_count = harness.state().scene.as_ref().unwrap().lanes.len();
    assert!(
        (0..lane_count).any(|row| harness.state_mut().app.toggle_step_hit(row, 0.0)),
        "at least one lane should accept a new hit at 0 ms"
    );
    harness.run_steps(2);
    assert!(harness.state().app.is_dirty());
    let after_add: usize = harness
        .state()
        .scene
        .as_ref()
        .unwrap()
        .lanes
        .iter()
        .map(|l| l.hit_count)
        .sum();
    assert_eq!(after_add, before_hits + 1);

    // Undo via real Ctrl+Z key event through egui_kittest.
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(2);
    let after_undo: usize = harness
        .state()
        .scene
        .as_ref()
        .unwrap()
        .lanes
        .iter()
        .map(|l| l.hit_count)
        .sum();
    assert_eq!(after_undo, before_hits, "Ctrl+Z should undo the added hit");

    // Redo via real Ctrl+Y key event through egui_kittest.
    harness.key_press_modifiers(CTRL, egui::Key::Y);
    harness.run_steps(2);
    let after_redo: usize = harness
        .state()
        .scene
        .as_ref()
        .unwrap()
        .lanes
        .iter()
        .map(|l| l.hit_count)
        .sum();
    assert_eq!(after_redo, before_hits + 1, "Ctrl+Y should redo the added hit");

    // Save via real Ctrl+S key event and confirm the copied .osu updates cleanly on disk.
    harness.key_press_modifiers(CTRL, egui::Key::S);
    step_until(&mut harness, Duration::from_secs(10), |n| {
        !n.app.is_busy() && !n.app.is_dirty()
    });
    assert!(harness.state().app.error().is_none());

    let saved_bytes = fs::read(&map_path).expect("read saved .osu");
    assert_ne!(saved_bytes, original_bytes, "Save should write the added hit to disk");
    let saved_text = String::from_utf8(saved_bytes).expect("saved .osu is valid UTF-8");
    assert!(saved_text.contains("[HitObjects]"));
    assert!(saved_text.contains("Title:Save Pack"));
}

#[test]
fn panels_command_palette_and_modes_render_without_error() {
    let scratch = Scratch::new("kittest-panels");
    let map_path = copy_fixture_map(
        &scratch,
        "synthetic/custom-samples-and-edges.osu",
        "dawsu! - Save Pack (dawsu! tests) [Test].osu",
    );

    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map_path);

    // Open and close Command Palette with real Ctrl+K and Escape.
    harness.key_press_modifiers(CTRL, egui::Key::K);
    harness.run_steps(2);
    assert!(harness.state().palette.is_open(), "Ctrl+K should open the Command Palette");
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    assert!(!harness.state().palette.is_open(), "Escape should close the Command Palette");

    // Open and step Export, Preferences, Mixer, and Keysounds mode, verifying each renders.
    harness.state_mut().export.open = true;
    harness.run_steps(2);
    assert!(
        harness.query_by_label_contains("Export ·").is_some(),
        "Export modal should render its title"
    );
    harness.state_mut().export.open = false;
    harness.run_steps(1);

    harness.state_mut().prefs.open = true;
    harness.run_steps(2);
    assert!(
        harness.query_by_label("Preferences").is_some(),
        "Preferences modal should render its title"
    );
    harness.state_mut().prefs.open = false;
    harness.run_steps(1);

    harness.state_mut().mixer.open();
    harness.run_steps(2);
    assert!(
        harness.state().mixer_rect.is_some(),
        "Mixer panel should render when mixer.open() is called"
    );
    harness.state_mut().mixer.open = false;
    harness.run_steps(2);
    assert!(
        harness.state().mixer_rect.is_none(),
        "Mixer panel should clear its rect once closed"
    );

    harness.state_mut().keys_mode = true;
    harness.run_steps(2);
    assert!(
        harness.state().roll_for.is_some() && harness.state().roll.summary.is_some(),
        "Keysounds mode should refresh and render the piano roll summary"
    );
    harness.state_mut().keys_mode = false;
    harness.run_steps(2);

    assert!(harness.state().app.error().is_none());
}

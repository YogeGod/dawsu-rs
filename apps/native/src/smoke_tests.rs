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

#[test]
fn wave2_shortcuts_and_palette_requests_work_on_start_and_editor() {
    let scratch = Scratch::new("kittest-wave2-shortcuts");
    let map_path = copy_fixture_map(
        &scratch,
        "synthetic/custom-samples-and-edges.osu",
        "dawsu! - Save Pack (dawsu! tests) [Test].osu",
    );

    let mut harness = build_harness(&scratch);
    harness.run_steps(2);

    // On Start screen: F1 opens Preferences -> Shortcuts, Ctrl+O triggers open-map dialog request.
    harness.key_press(egui::Key::F1);
    harness.run_steps(2);
    assert!(harness.state().prefs.open, "F1 on Start should open Preferences");
    assert_eq!(harness.state().prefs.tab, "shortcuts");
    harness.state_mut().prefs.open = false;
    harness.run_steps(1);

    harness.key_press_modifiers(CTRL, egui::Key::O);
    harness.run_steps(2);
    assert_eq!(harness.state().open_map_dialog_requests, 1, "Ctrl+O on Start should drain shortcut open request");
    assert!(!harness.state_mut().app.take_shortcut_open_request());

    // In Editor: reviewOutput, importOsz, and openFolder must dispatch before edit_dialog cancels them.
    open_copied_map(&mut harness, map_path);
    harness.state_mut().app.command("reviewOutput");
    harness.run_steps(2);
    assert!(harness.state().export.open, "reviewOutput command should open Export window");
    harness.state_mut().export.open = false;
    harness.run_steps(1);

    harness.state_mut().app.command("importOsz");
    harness.run_steps(2);
    assert_eq!(harness.state().import_osz_dialog_requests, 1, "importOsz command should open .osz picker");

    harness.state_mut().app.command("openFolder");
    harness.run_steps(2);
    assert!(harness.state().app.requested_edit().is_none(), "openFolder should be consumed");
    assert!(harness.state().app.error().is_none(), "openFolder on open map should succeed");

    // Returning to Start screen with a map still open: global F1 works, but editing shortcuts
    // (Ctrl+A / Delete) must NOT mutate the hidden open beatmap.
    harness.state_mut().start.home = true;
    harness.run_steps(2);
    let hits_before: usize = harness.state().scene.as_ref().unwrap().lanes.iter().map(|l| l.hit_count).sum();
    harness.key_press_modifiers(CTRL, egui::Key::A);
    harness.key_press(egui::Key::Delete);
    harness.run_steps(2);
    let hits_after: usize = harness.state().scene.as_ref().unwrap().lanes.iter().map(|l| l.hit_count).sum();
    assert_eq!(hits_before, hits_after, "Start screen must block beatmap editing shortcuts when start.home is true");
    assert!(!harness.state().app.is_dirty(), "hidden open map must stay clean after Start screen keys");
    harness.key_press(egui::Key::F1);
    harness.run_steps(2);
    assert!(harness.state().prefs.open, "F1 must still work on Start screen with an open map");
}

#[test]
fn wave2_closing_cancel_disarms_update_and_save_finishes_closing() {
    let scratch = Scratch::new("kittest-wave2-closing");
    let map_path = copy_fixture_map(
        &scratch,
        "synthetic/custom-samples-and-edges.osu",
        "dawsu! - Save Pack (dawsu! tests) [Test].osu",
    );

    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map_path.clone());
    harness.state_mut().app.reset_fresh_open_for_tests();
    harness.run_steps(1);
    let lane_count = harness.state().scene.as_ref().unwrap().lanes.len();
    assert!((0..lane_count).any(|row| harness.state_mut().app.toggle_step_hit(row, 0.0)));
    harness.run_steps(2);
    assert!(harness.state().app.is_dirty());

    // Arm a staged update inside the isolated scratch data folder (never touch %LOCALAPPDATA%).
    let data_dir = scratch.path("data");
    let updates_dir = data_dir.join("updates");
    fs::create_dir_all(&updates_dir).expect("create updates dir");
    let staged_exe = updates_dir.join(format!("dawsu-setup-test-{}.exe", std::process::id()));
    fs::write(&staged_exe, b"test-installer-bytes").expect("write staged exe");
    let sha = dawsu_foundation::digest::sha256_hex(b"test-installer-bytes");
    harness.state().update_state.record_download(updater::VerifiedDownload {
        version: "9.9.9".into(),
        path: staged_exe.clone(),
        expected_sha256: sha,
        kind: updater::UpdatePackageKind::Installer,
    });
    harness
        .state()
        .update_state
        .arm_verified_download(&data_dir)
        .expect("arm verified download");
    harness.state_mut().prefs.update_armed = true;

    // Request window close while dirty -> modal appears; clicking Cancel disarms the staged update.
    harness.input_mut().events.push(egui::Event::WindowFocused(true));
    harness.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
    harness.run_steps(2);
    assert!(harness.state().closing.asking, "closing dirty map must show quit modal");

    harness.get_by_label("Cancel").click();
    harness.run_steps(2);
    assert!(!harness.state().closing.asking);
    assert!(!harness.state().prefs.update_armed, "Cancel must clear prefs.update_armed");
    assert!(harness.state().update_state.take_armed().is_none(), "Cancel must disarm StagedUpdate");

    // Re-request close and click Save -> must save cleanly and finish closing (`closing.allowed`).
    harness.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
    harness.run_steps(2);
    assert!(harness.state().closing.asking);
    harness.get_by_label("Save").click();
    step_until(&mut harness, Duration::from_secs(10), |n| n.closing.allowed);
    assert!(!harness.state().closing.pending_close_after_save);
    assert!(!harness.state().app.is_dirty());
    let _ = fs::remove_file(&staged_exe);
}

#[test]
fn wave2_dropped_folder_resolves_hitsounds_first_and_tool_picker_switches_tool() {
    let scratch = Scratch::new("kittest-wave2-drop-picker");
    let dir = scratch.path("dropped-mapset");
    fs::create_dir_all(&dir).unwrap();
    let normal = dir.join("Artist - Song [Normal].osu");
    let hs = dir.join("Artist - Song [Hitsounds].osu");
    fs::write(&normal, save_pack_bytes("synthetic/custom-samples-and-edges.osu")).unwrap();
    assert_eq!(crate::resolve_dropped_path(std::slice::from_ref(&dir)), Some(normal.clone()));
    fs::write(&hs, save_pack_bytes("synthetic/custom-samples-and-edges.osu")).unwrap();
    assert_eq!(crate::resolve_dropped_path(std::slice::from_ref(&dir)), Some(hs));

    // Verify tool picker popup opens when requested, Escape closes it without clearing hit selection,
    // and clicking a tool (including Mute) switches the active tool.
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, normal);
    harness.state_mut().app.command("selectAll");
    harness.run_steps(2);
    let selected_before = harness.state().scene.as_ref().and_then(|s| s.selection.as_ref()).map_or(0, |s| s.count);
    assert!(selected_before > 0);
    harness.state_mut().app.set_tool(dawsu_editor::tools::ToolKind::Select);
    harness.state_mut().tool_picker = Some(egui::pos2(300.0, 300.0));
    harness.run_steps(2);
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    assert!(harness.state().tool_picker.is_none(), "Escape should close tool picker");
    let selected_after = harness.state().scene.as_ref().and_then(|s| s.selection.as_ref()).map_or(0, |s| s.count);
    assert_eq!(selected_before, selected_after, "Escape on tool picker must not clear beatmap selection");

    harness.state_mut().tool_picker = Some(egui::pos2(300.0, 300.0));
    harness.run_steps(2);
    harness.get_by_label("Mute").click();
    harness.run_steps(2);
    assert_eq!(harness.state().app.tool(), dawsu_editor::tools::ToolKind::Mute);
    assert!(harness.state().tool_picker.is_none());
}

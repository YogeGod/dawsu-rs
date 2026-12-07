//! Retakes the README and wiki screenshots (`docs/screenshots/*.png`) headless (STUDIO-SHOTS-1).
//!
//! Off by default: every test returns at once unless `DAWSU_SHOTS=1`. Retake all five PNGs:
//! `DAWSU_SHOTS=1 cargo test -p dawsu-native --lib zz_screenshot_capture`
//!
//! Each test renders the real `Native::draw_ui` with `egui_kittest`'s `wgpu` feature
//! (`Harness::render`), on the bundled practice mapset, and crops the 8 px outer margin of the
//! kittest UI harness so the PNG is exactly 1600x900. The headless app has no audio device and no
//! VST3 scan, so the status bar says "Audio unavailable"; that is the real headless state.
//!
//! This writes docs PNGs and compares nothing: it is not a pixel snapshot test. Pixel snapshots
//! (`max_failed_pixels <= 10`) belong to plan PL-P5-03, which can reuse the `wgpu` feature this
//! enables. Use `cargo test`, as above: the tests share one data folder and serialize on
//! `warp_snapshot_guard`, an in-process lock. Under nextest the `render_` names put them in the
//! serialized `gpu` test group (`.config/nextest.toml`).

use super::{click_menu_item, settle_jobs, step_until, warp_snapshot_guard};
use crate::{Native, theme, updater};
use dawsu_application::Application;
use eframe::egui;
use egui_kittest::Harness;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// The kittest UI harness wraps the app in an 8 px outer margin; render 16 px larger and crop it.
const MARGIN: u32 = 8;
const W: f32 = 1600.0;
const H: f32 = 900.0;
/// Written into the data folder by this harness; a folder without it is never deleted.
const MARKER: &str = ".dawsu-shots-harness";

fn enabled() -> bool {
    std::env::var("DAWSU_SHOTS").is_ok_and(|v| v == "1")
}

fn out(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/screenshots").join(name)
}

/// A neutral data folder, so no real user name shows in a rendered path (Export's Backups line).
/// On Windows it has the shape of the real `%LOCALAPPDATA%\dawsu-rs`, under the shared Public
/// profile.
fn data_root_path() -> PathBuf {
    if cfg!(windows) { PathBuf::from(r"C:\Users\Public\AppData\Local\dawsu-rs") } else { std::env::temp_dir().join("dawsu-shots").join("dawsu-rs") }
}

/// Owns the neutral data folder for one shot and deletes it on drop. A folder that exists without
/// this harness's marker file is someone's real data: the shot stops instead of deleting it.
struct DataRoot(PathBuf);

impl DataRoot {
    fn create() -> DataRoot {
        let root = data_root_path();
        if root.exists() {
            assert!(
                root.join(MARKER).is_file(),
                "{} exists and was not made by the screenshot harness; move it away before retaking the shots",
                root.display()
            );
            std::fs::remove_dir_all(&root).expect("remove the previous shots data folder");
        }
        std::fs::create_dir_all(&root).expect("create the shots data folder");
        std::fs::write(root.join(MARKER), b"dawsu! screenshot harness data folder; safe to delete\n").expect("write the harness marker");
        DataRoot(root)
    }
}

impl Drop for DataRoot {
    fn drop(&mut self) {
        if self.0.join(MARKER).is_file() {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

fn harness(root: &DataRoot) -> Harness<'static, Native> {
    let app = Application::headless_with_projects(root.0.clone());
    let state = Native::new(app, Arc::new(updater::StagedUpdate::default()), 1.0);
    Harness::builder()
        .with_size(egui::vec2(W + 2.0 * MARGIN as f32, H + 2.0 * MARGIN as f32))
        .with_step_dt(1.0 / 60.0)
        .allow_missing_glyphs()
        .with_context_setup(|ctx| {
            theme::apply(ctx);
            ctx.options_mut(|o| o.quit_shortcuts.clear());
        })
        .build_ui_state(|ui, native: &mut Native| native.draw_ui(ui), state)
}

fn save(harness: &mut Harness<'_, Native>, name: &str) {
    harness.event(egui::Event::PointerGone);
    harness.run_steps(10);
    let img = harness.render().expect("wgpu render");
    let cropped = image::imageops::crop_imm(&img, MARGIN, MARGIN, img.width() - 2 * MARGIN, img.height() - 2 * MARGIN).to_image();
    cropped.save(out(name)).expect("save png");
    eprintln!("saved {name} {}x{}", cropped.width(), cropped.height());
}

fn open_practice(harness: &mut Harness<'_, Native>) {
    harness.state_mut().app.request_open_practice_mapset();
    harness.state_mut().start.home = false;
    step_until(harness, Duration::from_secs(20), |n| n.app.document().is_some() && !n.app.is_busy() && n.scene.is_some());
    settle_jobs(harness, "practice open");
}

fn to_editor(harness: &mut Harness<'_, Native>) {
    harness.state_mut().overview.screen = crate::overview_screen::Screen::Editor;
    harness.run_steps(5);
}

#[test]
fn render_start_screen() {
    if !enabled() {
        return;
    }
    let _guard = warp_snapshot_guard();
    let root = DataRoot::create();
    let mut h = harness(&root);
    settle_jobs(&mut h, "start");
    save(&mut h, "start-screen.png");
}

#[test]
fn render_timeline_editor() {
    if !enabled() {
        return;
    }
    let _guard = warp_snapshot_guard();
    let root = DataRoot::create();
    let mut h = harness(&root);
    open_practice(&mut h);
    to_editor(&mut h);
    save(&mut h, "timeline-editor.png");
}

#[test]
fn render_export_review() {
    if !enabled() {
        return;
    }
    let _guard = warp_snapshot_guard();
    let root = DataRoot::create();
    let mut h = harness(&root);
    open_practice(&mut h);
    to_editor(&mut h);
    click_menu_item(&mut h, "File", "Export…");
    step_until(&mut h, Duration::from_secs(20), |n| {
        let st = n.app.export_status();
        !st.running && !st.waiting && st.preview.is_some()
    });
    save(&mut h, "export-review.png");
}

#[test]
fn render_shared_base() {
    if !enabled() {
        return;
    }
    let _guard = warp_snapshot_guard();
    let root = DataRoot::create();
    let mut h = harness(&root);
    open_practice(&mut h);
    to_editor(&mut h);
    h.state_mut().shared_base.show_window();
    h.run_steps(5);
    save(&mut h, "shared-base.png");
}

#[test]
fn render_keysounds() {
    if !enabled() {
        return;
    }
    let _guard = warp_snapshot_guard();
    let root = DataRoot::create();
    let mut h = harness(&root);
    open_practice(&mut h);
    to_editor(&mut h);
    h.state_mut().open_keysounds_mode();
    h.run_steps(5);
    {
        let s = h.state_mut();
        s.roll.send(&mut s.app, serde_json::json!({ "kind": "add_track", "name": "Melody" }));
        let tid = s.roll.summary.as_ref().expect("roll summary after add_track").tracks[0].id;
        s.roll.send(&mut s.app, serde_json::json!({ "kind": "select_track", "trackId": tid }));
        for (i, pitch) in [60, 64, 67, 72, 67, 64, 65, 69, 72].into_iter().enumerate() {
            let t = 1000.0 + 500.0 * i as f64;
            s.roll.send(
                &mut s.app,
                serde_json::json!({ "kind": "add_note", "trackId": tid, "startMs": t, "endMs": t + 400.0, "pitch": pitch, "velocity": 70 + 6 * i }),
            );
        }
    }
    h.run_steps(5);
    settle_jobs(&mut h, "keysounds");
    save(&mut h, "keysounds.png");
}

//! Shared headless render pieces for the mockup gallery and the docs screenshots
//! (`smoke_tests::zz_screenshot_capture`): the neutral data folder, the harness at a given size,
//! render + crop + save, opening the practice map and getting to the editor.

use super::Overlay;
use crate::Native;
use crate::smoke_tests::{build_harness_with_overlay, settle_jobs, step_until};
use eframe::egui;
use egui_kittest::Harness;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The kittest UI harness wraps the app in an 8 px outer margin; render 16 px larger and crop it.
pub(crate) const MARGIN: u32 = 8;
/// Written into the data folder by this harness; a folder without it is never deleted.
const MARKER: &str = ".dawsu-shots-harness";

/// A neutral data folder, so no real user name shows in a rendered path (Export's Backups line).
/// On Windows it has the shape of the real `%LOCALAPPDATA%\dawsu-rs`, under the shared Public
/// profile.
pub(crate) fn data_root_path() -> PathBuf {
    if cfg!(windows) { PathBuf::from(r"C:\Users\Public\AppData\Local\dawsu-rs") } else { std::env::temp_dir().join("dawsu-shots").join("dawsu-rs") }
}

/// Owns the neutral data folder for one shot and deletes it on drop. A folder that exists without
/// this harness's marker file is someone's real data: the shot stops instead of deleting it.
pub(crate) struct DataRoot(pub(crate) PathBuf);

impl DataRoot {
    pub(crate) fn create() -> DataRoot {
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

/// The real `Native::draw_ui` at `size` (the PNG size; the margin is added here), with `overlay`
/// drawn on top of it every frame.
pub(crate) fn build(root: &DataRoot, size: egui::Vec2, overlay: Option<Overlay>) -> Harness<'static, Native> {
    let with_margin = egui::vec2(size.x + 2.0 * MARGIN as f32, size.y + 2.0 * MARGIN as f32);
    build_harness_with_overlay(root.0.clone(), with_margin, overlay.unwrap_or(|_, _| {}))
}

/// Renders the harness with `wgpu`, crops the margin and saves the PNG to `path`.
pub(crate) fn render_png(harness: &mut Harness<'_, Native>, path: &Path) {
    harness.event(egui::Event::PointerGone);
    harness.run_steps(10);
    let img = harness.render().expect("wgpu render");
    let cropped = image::imageops::crop_imm(&img, MARGIN, MARGIN, img.width() - 2 * MARGIN, img.height() - 2 * MARGIN).to_image();
    cropped.save(path).expect("save png");
    eprintln!("saved {} {}x{}", path.display(), cropped.width(), cropped.height());
}

/// Opens the bundled practice mapset; ends on the screen it lands on (the Overview).
pub(crate) fn open_practice(harness: &mut Harness<'_, Native>) {
    harness.state_mut().app.request_open_practice_mapset();
    harness.state_mut().start.home = false;
    step_until(harness, Duration::from_secs(20), |n| n.app.document().is_some() && !n.app.is_busy() && n.scene.is_some());
    settle_jobs(harness, "practice open");
}

pub(crate) fn to_editor(harness: &mut Harness<'_, Native>) {
    harness.state_mut().overview.screen = crate::overview_screen::Screen::Editor;
    harness.run_steps(5);
}

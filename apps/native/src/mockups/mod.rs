//! Mockup gallery (R-MOCK-1): renders the real `Native::draw_ui` with fake data, plus not-yet-built
//! UI drawn on top with the real palette, into PNGs for plans and picture rounds (`docs/MOCKUPS.md`).
//!
//! Test-only (`#[cfg(test)] mod mockups;` in `lib.rs`), so no release build contains it. Off by
//! default: every render returns at once unless `DAWSU_MOCKUP` names the mockup or is `all`:
//! `DAWSU_MOCKUP=all cargo test -p dawsu-native --lib mockups`
//!
//! PNGs land in `target/mockups/<name>.png` (gitignored). Test names start `render_mockup_` (or
//! sit under `render_`), so nextest puts them in the serialized `gpu` group; under `cargo test`
//! they serialize on `warp_snapshot_guard`, because they share one data folder.

pub(crate) mod examples;
pub(crate) mod harness;

use crate::Native;
use crate::smoke_tests::warp_snapshot_guard;
use eframe::egui;
use egui_kittest::Harness;
use std::path::{Path, PathBuf};

/// Draws not-yet-built UI on top of the real app, every frame, with `crate::theme::palette()`.
pub(crate) type Overlay = fn(&mut egui::Ui, &Native);

/// One gallery image.
pub(crate) struct Mockup {
    /// File stem and `DAWSU_MOCKUP` value (`target/mockups/<name>.png`).
    pub name: &'static str,
    /// The PNG size in pixels.
    pub size: egui::Vec2,
    /// Drives the real app to the state to show (open a map, click menus, ...).
    pub setup: fn(&mut Harness<'static, Native>),
    /// The new UI under design, drawn over the real app; `None` shows the app as it is.
    pub overlay: Option<Overlay>,
}

/// The variable that picks which mockups render (`<name>` or `all`).
pub(crate) const ENV: &str = "DAWSU_MOCKUP";

/// The selector from the environment (`None` when unset).
pub(crate) fn selector() -> Option<String> {
    std::env::var(ENV).ok().filter(|v| !v.trim().is_empty())
}

/// Whether `selector` asks for the mockup `name`.
pub(crate) fn wanted(selector: Option<&str>, name: &str) -> bool {
    selector.is_some_and(|s| s.trim() == "all" || s.split(',').any(|n| n.trim() == name))
}

/// `<workspace>/target/mockups`.
pub(crate) fn gallery_dir() -> PathBuf {
    dawsu_foundation::path::plain_os_path(&dawsu_test_support::workspace_root()).join("target").join("mockups")
}

/// Renders `mockup` into `out_dir/<name>.png` when `selector` asks for it; returns the PNG path,
/// or `None` (no harness, no file) when it does not.
pub(crate) fn run(selector: Option<&str>, mockup: &Mockup, out_dir: &Path) -> Option<PathBuf> {
    if !wanted(selector, mockup.name) {
        return None;
    }
    let _guard = warp_snapshot_guard();
    let root = harness::DataRoot::create();
    let mut h = harness::build(&root, mockup.size, mockup.overlay);
    (mockup.setup)(&mut h);
    std::fs::create_dir_all(out_dir).expect("create the mockup output folder");
    let path = out_dir.join(format!("{}.png", mockup.name));
    harness::render_png(&mut h, &path);
    Some(path)
}

/// Renders one gallery mockup into `target/mockups/` when `DAWSU_MOCKUP` asks for it.
fn render_to_gallery(mockup: &Mockup) {
    let _ = run(selector().as_deref(), mockup, &gallery_dir());
}

#[test]
fn render_mockup_overview() {
    render_to_gallery(&examples::OVERVIEW);
}

#[test]
fn render_mockup_overview_integrity() {
    render_to_gallery(&examples::OVERVIEW_INTEGRITY);
}

#[test]
fn mockups_are_skipped_without_env() {
    let scratch = dawsu_test_support::Scratch::new("mockups-skip");
    let dir = scratch.path("out");
    for selector in [None, Some(""), Some("no-such-mockup")] {
        assert!(run(selector, &examples::OVERVIEW, &dir).is_none(), "{selector:?} must not render");
    }
    assert!(!dir.exists(), "a skipped mockup writes no folder and no file");
    assert!(wanted(Some("all"), "overview") && wanted(Some("x, overview"), "overview"));
    assert!(!wanted(None, "overview") && !wanted(Some("overview-integrity"), "overview"));
}

/// Named under `render_` so nextest keeps it in the serialized `gpu` group.
mod render_checks {
    use super::*;
    use crate::theme;

    const LABEL: &str = "Mockup overlay check";

    fn overlay(ui: &mut egui::Ui, _native: &Native) {
        examples::overlay_area(ui, "mockup-overlay-check", egui::Rect::from_min_size(egui::pos2(600.0, 400.0), egui::vec2(240.0, 40.0)), |ui| {
            ui.label(egui::RichText::new(LABEL).color(theme::palette().text));
        });
    }

    fn start_screen(_h: &mut Harness<'static, Native>) {}

    /// Renders only when `DAWSU_MOCKUP` is set (any value), like the gallery: no GPU work in a
    /// normal test run. Writes to a fresh folder, so a stale PNG can never pass it.
    #[test]
    fn mockup_writes_png_of_requested_size() {
        if selector().is_none() {
            return;
        }
        let check = Mockup { name: "size-check", size: egui::vec2(1600.0, 900.0), setup: start_screen, overlay: Some(overlay) };
        let scratch = dawsu_test_support::Scratch::new("mockups-size");
        let dir = scratch.path("out");
        // The overlay draws on top of the real app: its text is in the frame's shapes.
        {
            let _guard = warp_snapshot_guard();
            let root = harness::DataRoot::create();
            let mut h = harness::build(&root, check.size, check.overlay);
            h.run_steps(3);
            let drawn = h.output().shapes.iter().any(|c| matches!(&c.shape, egui::Shape::Text(t) if t.galley.text() == LABEL));
            assert!(drawn, "the overlay label must be drawn over the app");
        }
        let path = run(Some(check.name), &check, &dir).expect("the named mockup renders");
        assert!(path.is_file(), "{} must exist", path.display());
        assert_eq!(image::image_dimensions(&path).expect("read png size"), (1600, 900));
    }
}

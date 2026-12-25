//! Mockup gallery (R-MOCK-1): renders the real `Native::draw_ui` with fake data, plus not-yet-built
//! UI drawn on top with the real palette, into PNGs for plans and picture rounds (`docs/MOCKUPS.md`).
//!
//! Test-only (`#[cfg(test)] mod mockups;` in `lib.rs`), so no release build contains it. Off by
//! default (`#[ignore]`), and a render returns at once unless `DAWSU_MOCKUP` names the mockup or is `all`:
//! `DAWSU_MOCKUP=all cargo test -p dawsu-native --lib mockups -- --ignored`
//!
//! PNGs land in `target/mockups/<name>.png` (gitignored). Test names start `render_mockup_` (or
//! sit under `render_`), so nextest puts them in the serialized `gpu` group; under `cargo test`
//! they serialize on `warp_snapshot_guard`, because they share one data folder.

pub(crate) mod examples;
pub(crate) mod harness;
pub(crate) mod lanterns;
pub(crate) mod songs;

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

/// The names in `selector` (other than `all`) that match no mockup in `known`.
pub(crate) fn unknown_names(selector: Option<&str>, known: &[&Mockup]) -> Vec<String> {
    let Some(s) = selector else { return Vec::new() };
    s.split(',').map(str::trim).filter(|n| !n.is_empty() && *n != "all" && !known.iter().any(|m| m.name == *n)).map(str::to_string).collect()
}

/// Renders one gallery mockup into `target/mockups/` when `DAWSU_MOCKUP` asks for it. A name in
/// `DAWSU_MOCKUP` that matches no mockup (a typo) fails the test, so it never passes green with
/// no PNG.
fn render_to_gallery(mockup: &Mockup) {
    let selector = selector();
    let unknown = unknown_names(selector.as_deref(), examples::ALL);
    assert!(
        unknown.is_empty(),
        "{ENV} names no mockup: {}. Valid names: all, {}",
        unknown.join(", "),
        examples::ALL.iter().map(|m| m.name).collect::<Vec<_>>().join(", ")
    );
    let _ = run(selector.as_deref(), mockup, &gallery_dir());
}

#[test]
#[ignore = "makes a picture, checks nothing"]
fn render_mockup_overview() {
    render_to_gallery(&examples::OVERVIEW);
}

#[test]
#[ignore = "makes a picture, checks nothing"]
fn render_mockup_overview_integrity() {
    render_to_gallery(&examples::OVERVIEW_INTEGRITY);
}

#[test]
#[ignore = "makes a picture, checks nothing"]
fn render_mockup_overview_song() {
    render_to_gallery(&examples::OVERVIEW_SONG);
}

#[test]
#[ignore = "makes a picture, checks nothing"]
fn render_mockup_overview_differences() {
    render_to_gallery(&examples::OVERVIEW_DIFFERENCES);
}

#[test]
#[ignore = "makes a picture, checks nothing"]
fn render_mockup_overview_volume() {
    render_to_gallery(&examples::OVERVIEW_VOLUME);
}

#[test]
#[ignore = "makes a picture, checks nothing"]
fn render_mockup_overview_small() {
    render_to_gallery(&examples::OVERVIEW_SMALL);
}

#[test]
#[ignore = "makes a picture, checks nothing"]
fn render_mockup_songs() {
    render_to_gallery(&examples::SONGS);
}

#[test]
#[ignore = "makes a picture, checks nothing"]
fn render_mockup_songs_zoom() {
    render_to_gallery(&examples::SONGS_ZOOM);
}

#[test]
#[ignore = "makes a picture, checks nothing"]
fn render_mockup_editor_zoom() {
    render_to_gallery(&examples::EDITOR_ZOOM);
}

#[test]
#[ignore = "makes a picture, checks nothing"]
fn render_mockup_songs_starters() {
    render_to_gallery(&examples::SONGS_STARTERS);
}

#[test]
#[ignore = "makes a picture, checks nothing"]
fn render_mockup_songs_small() {
    render_to_gallery(&examples::SONGS_SMALL);
}

#[test]
#[ignore = "makes a picture, checks nothing"]
fn render_mockup_songs_empty() {
    render_to_gallery(&examples::SONGS_EMPTY);
}

#[test]
#[ignore = "makes a picture, checks nothing"]
fn render_mockup_drum_pieces() {
    render_to_gallery(&examples::DRUM_PIECES);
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

#[test]
fn mockup_selector_typo_is_reported() {
    let known = examples::ALL;
    assert!(unknown_names(None, known).is_empty());
    assert!(unknown_names(Some("all"), known).is_empty());
    assert!(unknown_names(Some("overview, overview-integrity"), known).is_empty());
    assert_eq!(unknown_names(Some("overview_integrity"), known), vec!["overview_integrity".to_string()]);
    assert_eq!(unknown_names(Some("all,my_thing"), known), vec!["my_thing".to_string()]);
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

    /// Renders only when `DAWSU_MOCKUP` is set (any value), like the gallery: no GPU work in a
    /// normal test run. Writes to a fresh folder, so a stale PNG can never pass it.
    #[test]
    #[ignore = "makes a picture; run it after a change to the mockup tool"]
    fn mockup_writes_png_of_requested_size() {
        if selector().is_none() {
            return;
        }
        let scratch = dawsu_test_support::Scratch::new("mockups-size");
        let dir = scratch.path("out");
        // The overlay draws on top of the real app: its text is in the frame's shapes.
        {
            let _guard = warp_snapshot_guard();
            let root = harness::DataRoot::create();
            let mut h = harness::build(&root, egui::vec2(1600.0, 900.0), Some(overlay));
            h.run_steps(3);
            let drawn = h.output().shapes.iter().any(|c| matches!(&c.shape, egui::Shape::Text(t) if t.galley.text() == LABEL));
            assert!(drawn, "the overlay label must be drawn over the app");
        }
        let mockup = &examples::OVERVIEW;
        let path = run(Some(mockup.name), mockup, &dir).expect("the named mockup renders");
        assert!(path.is_file(), "{} must exist", path.display());
        assert_eq!(image::image_dimensions(&path).expect("read png size"), (1600, 900));
    }
}

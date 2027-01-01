//! Retakes the README and wiki screenshots (`docs/screenshots/*.png`) headless (STUDIO-SHOTS-1).
//!
//! Off by default (`#[ignore]`), and every test returns at once unless `DAWSU_SHOTS=1`. Retake all:
//! `DAWSU_SHOTS=1 cargo test -p dawsu-native --lib zz_screenshot_capture -- --ignored`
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

use super::{settle_jobs, step_until, warp_snapshot_guard};
use crate::Native;
use crate::mockups::examples;
use crate::mockups::harness::{self as shared, DataRoot, open_practice, to_editor};
use eframe::egui;
use egui_kittest::Harness;
use std::path::PathBuf;
use std::sync::MutexGuard;
use std::time::Duration;

const W: f32 = 1600.0;
const H: f32 = 900.0;

fn enabled() -> bool {
    std::env::var("DAWSU_SHOTS").is_ok_and(|v| v == "1")
}

fn out(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/screenshots").join(name)
}

// The data folder, harness, render + crop + save, practice open and editor switch are shared with
// the mockup gallery (`crate::mockups::harness`, R-MOCK-1).
/// The app to take a picture of, or nothing without `DAWSU_SHOTS=1`. Keep all three until the last picture.
fn shots() -> Option<(MutexGuard<'static, ()>, DataRoot, Harness<'static, Native>)> {
    if !enabled() {
        return None;
    }
    let guard = warp_snapshot_guard();
    let root = DataRoot::create();
    let harness = shared::build(&root, egui::vec2(W, H), None);
    Some((guard, root, harness))
}

fn save(harness: &mut Harness<'_, Native>, name: &str) {
    shared::render_png(harness, &out(name));
}

#[test]
#[ignore = "makes a picture, checks nothing"]
fn render_start_screen() {
    let Some((_guard, _root, mut h)) = shots() else { return };
    settle_jobs(&mut h, "start");
    save(&mut h, "start-screen.png");
}

/// The README's song list: the ranked mapsets of a real Songs folder, which is only read. Set
/// `DAWSU_SHOTS_SONGS` to that folder; without it the picture stays as it is.
#[test]
#[ignore = "makes a picture, checks nothing"]
fn render_readme_song_list() {
    let Ok(songs) = std::env::var("DAWSU_SHOTS_SONGS") else { return };
    let Some((_guard, _root, mut h)) = shots() else { return };
    // A map with a difficulty of every color.
    let map = PathBuf::from(&songs).join("1608572 Ando Hirokazu - Gourmet Race [no video]");
    assert!(map.is_dir(), "pick another ranked map: {} is gone", map.display());
    h.state_mut().app.update_preferences(|p| p.songs_folder = songs.into());
    h.state_mut().start.show_ranked();
    h.run_steps(3);
    let quiet = |n: &Native| n.start.is_quiet(&n.app);
    step_until(&mut h, Duration::from_secs(120), quiet);
    let ctx = h.ctx.clone();
    h.state_mut().start.show_mapset(&ctx, &map);
    for _ in 0..3 {
        h.run_steps(30);
        // Near the top, under a part of the song before it.
        h.state_mut().start.put_open_song(32.0);
        h.run_steps(5);
        step_until(&mut h, Duration::from_secs(120), quiet);
        // The small pictures come from a worker of their own.
        std::thread::sleep(Duration::from_millis(700));
    }
    let start = &h.state().start;
    let (open, list) = (start.open_rect().expect("the song is on screen"), start.list_view().unwrap());
    assert!((open.top() - list.top() - 32.0).abs() < 1.0, "the song is near the top, not at {}", open.top());
    h.run_steps(30);
    save(&mut h, "readme/start-screen.png");
}

/// The README's Overview, with a made-up song of the gallery.
#[test]
#[ignore = "makes a picture, checks nothing"]
fn render_readme_overview() {
    let Some((_guard, _root, mut h)) = shots() else { return };
    (examples::OVERVIEW_SONG.setup)(&mut h);
    save(&mut h, "readme/overview.png");
}

#[test]
#[ignore = "makes a picture, checks nothing"]
fn render_timeline_editor() {
    let Some((_guard, _root, mut h)) = shots() else { return };
    open_practice(&mut h);
    to_editor(&mut h);
    save(&mut h, "timeline-editor.png");
}

#[test]
#[ignore = "makes a picture, checks nothing"]
fn render_export_review() {
    let Some((_guard, _root, mut h)) = shots() else { return };
    open_practice(&mut h);
    to_editor(&mut h);
    crate::export::smoke::open_export(&mut h);
    crate::export::smoke::open_first_row(&mut h);
    save(&mut h, "export-review.png");
}

#[test]
#[ignore = "makes a picture, checks nothing"]
fn render_shared_base() {
    let Some((_guard, _root, mut h)) = shots() else { return };
    open_practice(&mut h);
    to_editor(&mut h);
    h.state_mut().shared_base.show_window();
    h.run_steps(5);
    save(&mut h, "shared-base.png");
}

#[test]
#[ignore = "makes a picture, checks nothing"]
fn render_keysounds() {
    let Some((_guard, _root, mut h)) = shots() else { return };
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

/// The tour steps that show the Difficulty tab or the Keysounds view, in the size of the other tour pictures.
#[test]
#[ignore = "makes a picture, checks nothing"]
fn render_tour_steps() {
    use crate::tour_catalog::TourKind;
    if !enabled() {
        return;
    }
    let _guard = warp_snapshot_guard();
    let steps = [
        (TourKind::Extended, 23, "../tour-extended/step-23-ext-23-difficulty-tab.png"),
        (TourKind::Extended, 29, "../tour-extended/step-29-ext-29-keysounds-instrument.png"),
        (TourKind::Extended, 30, "../tour-extended/step-30-ext-30-keysounds-tools.png"),
        (TourKind::Extended, 31, "../tour-extended/step-31-ext-31-keysounds-ghosts-typing.png"),
        (TourKind::Extended, 32, "../tour-extended/step-32-ext-32-keysounds-roll-export.png"),
        (TourKind::Guided, 23, "../tour/step-23-keysounds-toolbar.png"),
        (TourKind::Guided, 24, "../tour/step-24-keysounds-piano-roll.png"),
    ];
    for (kind, step, name) in steps {
        let root = DataRoot::create();
        let mut h = shared::build(&root, egui::vec2(1440.0, 810.0), None);
        open_practice(&mut h);
        to_editor(&mut h);
        h.state_mut().quick.jump_for_test(kind, step, false);
        h.run_steps(40);
        settle_jobs(&mut h, name);
        save(&mut h, name);
    }
}

#[test]
#[ignore = "makes a picture, checks nothing"]
fn render_sample_editor() {
    let Some((_guard, _root, mut h)) = shots() else { return };
    open_practice(&mut h);
    to_editor(&mut h);
    h.state_mut().open_mixer();
    h.run_steps(4);
    let row = h.state().lanes.rows.iter().find(|r| !r.hits_ms.is_empty() && r.can_replace).map(|r| r.scene_row).unwrap_or(0);
    h.state_mut().app.open_sample_editor_for_lane(row).expect("open sample editor");
    let mut recipe = dawsu_application::sample_editor::SampleEditRecipe {
        comp_enabled: true,
        comp_threshold_db: -18.0,
        comp_ratio: 4.0,
        transient_attack: 0.35,
        ..Default::default()
    };
    recipe.eq_bands[0].gain_db = 3.5;
    recipe.eq_bands[2].gain_db = 4.0;
    recipe.eq_bands[2].q = 1.4;
    h.state_mut().app.sample_editor_set_recipe(recipe, false);
    settle_jobs(&mut h, "sample-editor");
    h.run_steps(4);
    save(&mut h, "sample-editor.png");

    h.state_mut().sample_editor_ui.tab = crate::sample_editor::SampleEditorTab::Equalizer;
    h.run_steps(4);
    save(&mut h, "sample-editor-eq.png");
}

#[test]
#[ignore = "makes a picture, checks nothing"]
fn render_readme_shots() {
    let Some((_guard, _root, mut h)) = shots() else { return };
    use egui_kittest::kittest::Queryable;
    open_practice(&mut h);
    to_editor(&mut h);
    h.state_mut().open_mixer();
    h.run_steps(4);
    shared::render_png(&mut h, &out("readme/drums-mixer.png"));

    h.state_mut().drum_ui.setup = true;
    settle_jobs(&mut h, "readme-drum-setup");
    h.run_steps(4);
    shared::render_png(&mut h, &out("readme/drum-map-setup.png"));

    h.get_by_label("Drum sound defaults…").click_accesskit();
    h.run_steps(4);
    shared::render_png(&mut h, &out("readme/drum-sound-defaults.png"));
}

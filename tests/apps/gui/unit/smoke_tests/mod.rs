//! Headless `egui_kittest` user-journey UI/UX suite for `dawsu-native`.
//!
//! Organized into modular `#[cfg(test)]` submodules under `tests/apps/gui/unit/smoke_tests/`.
//! Shared harness helpers live here so every journey drives the real `Native::draw_ui` loop
//! via AccessKit queries, real keyboard shortcuts, and real pointer gestures.

mod attack;
mod color_schemes;
pub(crate) mod corpus_sampler;
mod corpus_sweep;
mod cut_off_card;
mod cycle_ruler;
mod default_mode_and_sliders;
mod delete_difficulty;
mod discovery;
mod drum_defaults;
mod drum_guides;
mod drum_kits;
mod drum_map_setup;
mod drum_pieces;
mod drum_rebuild;
mod drum_setup_drag;
mod drum_setup_editing;
mod drum_sounds;
mod drum_typing;
mod drum_velocity;
mod drums_copy_paste;
mod drums_inspector_replace;
mod export_clarity;
mod export_cleanup;
mod export_copy;
mod export_osz;
mod export_review_list;
mod export_sample_notes;
mod f8_problems;
mod feedback;
mod fill_accents;
mod first_use;
mod fix04_follow_and_snap;
mod fix05_scroll_zoom;
mod fix06_drumstick_cursor;
mod fix09_transport_center;
mod folded_layers;
mod hit_tail;
mod hs_labels;
mod inspector_entry;
mod keep_edits_card;
mod keysounds_wave_a;
mod keysounds_wave_b;
mod keysounds_wave_c_export;
mod kiai;
mod lane_background;
mod lane_scroll_partial;
mod lane_select;
mod live_sync;
mod look_round;
mod look_round_screens;
mod mapper_performance;
mod mapset_volume_lane;
mod match_playback_rate;
mod media_browser;
mod mix_inspection;
mod mixer_volume_fx_menu;
mod mouse;
mod moved_card;
mod multi_select_and_drag;
mod names_and_counts;
mod one_look;
mod one_radius;
mod osu_saved;
mod overview_clicks;
mod overview_height;
mod overview_integrity;
mod overview_listen_sections;
mod overview_ruler_zoom;
mod overview_screen;
mod pack_maker;
mod palette_menus_prefs_modes;
mod panel_states;
mod perf_hit_edits;
mod perf_overview;
mod perf_timeline;
mod project_file;
mod project_offer;
mod redesign;
mod redesign_fixes;
mod repeat_dialog;
mod ruler_zoom;
mod sample_browser;
mod sample_editor_d1;
mod sample_editor_d2_d3;
mod sample_editor_steps;
mod sample_folders;
mod save_options;
mod selection_and_keys;
mod selection_strip;
pub(crate) mod shared_base_sound_sets;
mod slider_parts;
mod slider_samples_lanes;
mod snap_objects_mode;
mod song_object_wer;
mod start_prefs;
pub(crate) mod start_songs_height;
mod switch_difficulty;
#[cfg(feature = "beta-helper")]
pub(crate) mod test_helper;
#[cfg(feature = "test-helper")]
mod test_helper_checklist;
#[cfg(feature = "test-helper")]
mod test_helper_ideas;
#[cfg(feature = "test-helper")]
mod test_helper_pick;
#[cfg(feature = "test-helper")]
mod test_helper_record;
#[cfg(feature = "beta-helper")]
mod test_helper_report;
#[cfg(feature = "beta-helper")]
mod test_helper_send;
#[cfg(feature = "beta-helper")]
mod test_helper_settings;
mod timeline_inspector_edit;
mod to_osu;
mod toolbar_collapse;
mod track_event_colors;
mod ui_polish_palette_c;
mod unsaved_actions;
mod unused_sounds;
mod ux_wave1;
mod ux_wave2;
mod ux_wave3;
mod volume_handles;
mod volume_line_toggle;
mod wave1_bugs;
mod wave2_layout;
mod zoom_sliders;
mod zz_screenshot_capture;

use crate::{Native, theme, updater};
use dawsu_application::Application;
use dawsu_test_support::{Scratch, save_pack_bytes};
pub(crate) use drum_map_setup::{build_silent_kit, harness_with_a_drum_vst_kit, seed_smoke_preset};
use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
pub(crate) use mouse::{click_at, click_now, drag, drag_via, mouse_button, press, right_click, wheel};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(crate) const CTRL: egui::Modifiers = egui::Modifiers::CTRL.plus(egui::Modifiers::COMMAND);
pub(crate) const DEFAULT_SIZE: egui::Vec2 = egui::vec2(1600.0, 900.0);
pub(crate) const CRAMPED_SIZE: egui::Vec2 = egui::vec2(1024.0, 640.0);
/// The old in-editor Mapset overview's height (Song row + 4 difficulty rows). The panel was
/// deleted (R-OVX-DEL-OLDPANEL); tests whose timeline geometry was tuned with that room still get
/// this much more height, so their layout assertions stay valid.
pub(crate) const OVERVIEW_H: f32 = 124.0;
pub(crate) const DEFAULT_WITH_OVERVIEW: egui::Vec2 = egui::vec2(1600.0, 900.0 + OVERVIEW_H);

/// A drum plug-in that is loaded and plays nothing.
pub(crate) struct SilentDrumProcessor;
impl dawsu_application::drum_vst::DrumBlockProcessor for SilentDrumProcessor {
    fn process_block(&mut self, _sample_rate: f64, _events: &[dawsu_application::drum_vst::ShmEvent], left: &mut [f32], right: &mut [f32]) -> bool {
        left.fill(0.0);
        right.fill(0.0);
        true
    }
}

/// Serializes Windows 11 WARP `wgpu` snapshot runs to avoid parallel adapter races
/// (`emilk/egui#8918`). Callers running `egui_kittest` snapshot tests hold this guard.
#[allow(dead_code)]
pub(crate) fn warp_snapshot_guard() -> std::sync::MutexGuard<'static, ()> {
    static WARP_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    WARP_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// Serializes tests that set or assert the process-global `theme::palette()` (PL-FINDING-13):
/// `cargo test` runs tests on threads of one process, so a test that switches the colour scheme
/// would otherwise change the palette under another test's feet. Hold the guard for the whole
/// test body, taken before any guard that restores the palette on drop.
pub(crate) fn palette_lock() -> std::sync::MutexGuard<'static, ()> {
    static PALETTE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    PALETTE_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// Steps the harness until no job holds the application's busy guard for two frames in a row
/// (PL-FINDING-12). Drum Map Setup lists the sample presets on the worker when it opens, and
/// every drum map action is refused while that job runs (`is_busy()`); two idle frames also
/// cover a Refresh that only starts on the frame after an earlier job ended. Panics with `what`
/// after `MAX_STEPS` frames.
pub(crate) fn settle_jobs(harness: &mut Harness<'_, Native>, what: &str) {
    const MAX_STEPS: u32 = 600;
    let mut idle = 0;
    for _ in 0..MAX_STEPS {
        harness.step();
        if harness.state().app.is_busy() {
            idle = 0;
            std::thread::sleep(Duration::from_millis(10));
        } else {
            idle += 1;
            if idle >= 2 {
                assert_eq!(id_clashes(harness), [""; 0], "{what}: two widgets share an id");
                return;
            }
        }
    }
    panic!("{what}: the app stayed busy for {MAX_STEPS} frames (sample preset job running: {})", harness.state().app.sample_preset_job_running());
}

#[test]
fn f12_toggles_debug_drawer_under_warp_guard() {
    let _guard = warp_snapshot_guard();
    let scratch = Scratch::new("f12-debug-drawer");
    let mut harness = build_harness(&scratch);
    harness.step();
    assert!(!harness.state().debug_drawer.open);
    harness.key_press(egui::Key::F12);
    harness.step();
    assert!(harness.state().debug_drawer.open);
    harness.key_press(egui::Key::F12);
    harness.step();
    assert!(!harness.state().debug_drawer.open);
}

#[test]
fn fix03_hitsound_mode_draws_on_initial_open_and_survives_zero_size_and_mode_switch() {
    let scratch = Scratch::new("fix03-initial-draw");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    harness.state_mut().app.request_open(source.clone());
    harness.state_mut().start.home = false;
    // Wait until async open completes; song & lanes must populate immediately on that frame.
    step_until(&mut harness, Duration::from_secs(5), |n| n.app.document().is_some());
    assert!(!harness.state().lanes.rows.is_empty(), "hitsound lanes must populate on initial map open");
    assert!(!harness.state().song.objects.is_empty(), "song objects must populate on initial map open");
    // Mode switch Keysounds -> Hitsounds invalidates token and rebuilds lanes cleanly.
    harness.state_mut().open_keysounds_mode();
    harness.step();
    harness.state_mut().keys_mode = false;
    harness.step();
    harness.step();
    assert!(!harness.state().lanes.rows.is_empty(), "hitsound lanes must rebuild after switching back from Keysounds mode");
    // Mode switch Hitsounds -> Drums -> Hitsounds rebuilds cleanly without losing lanes.
    {
        let native = harness.state_mut();
        let map = native.app.document().expect("open doc").path.clone();
        native.drums.open_or_toggle_and_sync(&mut native.app, &map, None, true).expect("enable drums view");
    }
    harness.step();
    assert!(harness.state().drum_view.as_ref().is_some_and(|v| v.enabled));
    {
        let native = harness.state_mut();
        let map = native.app.document().expect("open doc").path.clone();
        native.drums.open_or_toggle_and_sync(&mut native.app, &map, None, false).expect("disable drums view");
    }
    harness.step();
    assert!(!harness.state().drum_view.as_ref().is_some_and(|v| v.enabled));
    assert!(!harness.state().lanes.rows.is_empty(), "hitsound lanes must rebuild after switching back from Drums mode");
    // Zero-size initial viewport guard exercises timeline::show without panicking or spin-looping.
    harness.state_mut().overview.screen = crate::overview_screen::Screen::Editor;
    harness.set_size(egui::vec2(100.0, 200.0));
    harness.step();
    assert!(harness.state().view.zero_rect_retried);
    harness.set_size(egui::vec2(960.0, 932.0));
    harness.run_steps(3);
    assert!(!harness.state().view.zero_rect_retried);

    let mut zero = build_harness_with_size(&scratch, egui::vec2(0.0, 0.0));
    zero.state_mut().app.request_open(source);
    zero.state_mut().start.home = false;
    step_until(&mut zero, Duration::from_secs(5), |n| n.app.document().is_some());
    // The editor screen draws the timeline (a new mapset lands on the Overview, P3-02b).
    zero.state_mut().overview.screen = crate::overview_screen::Screen::Editor;
    zero.step();
    assert!(zero.state().view.zero_rect_retried, "zero-size timeline viewport must latch retry guard to prevent CPU spin");
}

/// The red "First use of widget ID" notes egui paints when two widgets share an id.
pub(crate) fn id_clashes(harness: &Harness<'_, Native>) -> Vec<String> {
    let texts = harness.output().shapes.iter().filter_map(|clipped| if let egui::Shape::Text(t) = &clipped.shape { Some(t.galley.text()) } else { None });
    texts.filter(|text| text.contains(" use of ") && text.contains(" ID ")).map(str::to_owned).collect()
}

/// Builds a headless `egui_kittest` harness at an explicit viewport size in an isolated scratch
/// data directory (no audio device, no `%LOCALAPPDATA%` writes).
pub(crate) fn build_harness_with_size(scratch: &Scratch, size: egui::Vec2) -> Harness<'static, Native> {
    build_harness_with_overlay(scratch.path("data"), size, |_, _| {})
}

/// The same in the data folder `data`, with `overlay` drawn on top of the window every frame.
pub(crate) fn build_harness_with_overlay(data: PathBuf, size: egui::Vec2, overlay: fn(&mut egui::Ui, &Native)) -> Harness<'static, Native> {
    build_harness_drawing(Application::headless_with_projects(data), size, move |ui, native| {
        native.draw_ui(ui);
        overlay(ui, native);
    })
}

/// The same around an `app` that the test made itself.
pub(crate) fn build_harness_for(app: Application, size: egui::Vec2) -> Harness<'static, Native> {
    build_harness_drawing(app, size, |ui, native| native.draw_ui(ui))
}

/// The same with `draw` in place of `Native::draw_ui`.
pub(crate) fn build_harness_drawing(app: Application, size: egui::Vec2, draw: impl FnMut(&mut egui::Ui, &mut Native) + 'static) -> Harness<'static, Native> {
    let state = Native::new(app, Arc::new(updater::StagedUpdate::default()), 1.0);
    Harness::builder()
        .with_size(size)
        .with_step_dt(1.0 / 60.0)
        .allow_missing_glyphs()
        .with_context_setup(|ctx| {
            theme::apply(ctx);
            ctx.options_mut(|o| o.quit_shortcuts.clear());
        })
        .build_ui_state(draw, state)
}

/// Opens `map` in an app without a window and waits until it is read.
pub(crate) fn open_without_window(app: &mut Application, map: PathBuf) {
    app.request_open(map);
    settle_without_window(app);
}

/// Polls an app without a window until no job runs any more.
pub(crate) fn settle_without_window(app: &mut Application) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.is_busy() {
        app.poll();
        assert!(Instant::now() < deadline, "the job finishes");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Builds a headless `egui_kittest` harness at the default `1600x900` desktop size.
pub(crate) fn build_harness(scratch: &Scratch) -> Harness<'static, Native> {
    build_harness_with_size(scratch, DEFAULT_SIZE)
}

/// Copies a save-pack fixture into `scratch/mapset/` and returns the copied `.osu` path.
pub(crate) fn copy_fixture_map(scratch: &Scratch, rel_fixture: &str, file_name: &str) -> PathBuf {
    let mapset = scratch.path("mapset");
    fs::create_dir_all(&mapset).expect("create temp mapset dir");
    let dst = mapset.join(file_name);
    fs::write(&dst, save_pack_bytes(rel_fixture)).expect("write copied fixture .osu");
    dst
}

/// Copies a clean synthetic multi-diff mapset (`Source` + `Target`) into `scratch/mapset/`
/// with matching timing & hit-object timestamps for fast Export and Copy Hitsounds journeys.
pub(crate) fn copy_synthetic_multi_diff(scratch: &Scratch) -> (PathBuf, PathBuf) {
    let mapset = scratch.path("mapset");
    fs::create_dir_all(&mapset).expect("create temp mapset dir");
    let source = mapset.join("dawsu! - Journey (Tests) [Hitsounds].osu");
    let target = mapset.join("dawsu! - Journey (Tests) [Hard].osu");
    let source_osu = "\
osu file format v14

[General]
AudioFilename: audio.mp3
AudioLeadIn: 0
PreviewTime: -1
SampleSet: Soft
Mode: 0

[Metadata]
Title:Journey
Artist:dawsu!
Creator:Tests
Version:Hitsounds
BeatmapID:0
BeatmapSetID:-1

[Difficulty]
HPDrainRate:5
CircleSize:4
OverallDifficulty:5
ApproachRate:9
SliderMultiplier:1.4
SliderTickRate:1

[TimingPoints]
0,500,4,2,0,70,1,0
2000,-100,4,2,1,80,0,0

[HitObjects]
256,192,1000,1,8,2:2:0:70:
256,192,1500,1,2,2:2:0:75:
256,192,2000,1,4,2:3:0:80:
256,192,2500,1,8,2:2:0:85:
";
    let target_osu = "\
osu file format v14

[General]
AudioFilename: audio.mp3
AudioLeadIn: 0
PreviewTime: -1
SampleSet: Normal
Mode: 0

[Metadata]
Title:Journey
Artist:dawsu!
Creator:Tests
Version:Hard
BeatmapID:0
BeatmapSetID:-1

[Difficulty]
HPDrainRate:5
CircleSize:4
OverallDifficulty:5
ApproachRate:9
SliderMultiplier:1.4
SliderTickRate:1

[TimingPoints]
0,500,4,1,0,100,1,0

[HitObjects]
128,192,1000,1,0,0:0:0:0:
256,192,1500,1,0,0:0:0:0:
384,192,2000,1,0,0:0:0:0:
256,256,2500,1,0,0:0:0:0:
";
    fs::write(&source, source_osu).expect("write source .osu");
    fs::write(&target, target_osu).expect("write target .osu");
    (source, target)
}

/// Steps `harness` frames until `ready(native)` becomes true or `timeout` elapses.
/// Spins with `yield_now()` before backing off to `1 ms` sleeps (zero fixed sleeps).
pub(crate) fn step_until(harness: &mut Harness<'_, Native>, timeout: Duration, mut ready: impl FnMut(&Native) -> bool) {
    // At least a minute: a busy build computer is slow, and a test that passes does not wait longer.
    let deadline = Instant::now() + timeout.max(Duration::from_secs(60));
    let mut spins = 0u32;
    loop {
        harness.step();
        if ready(harness.state()) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for Native state (busy={}, error={:?}, status={:?})",
            harness.state().app.is_busy(),
            harness.state().app.error(),
            harness.state().app.status(),
        );
        if spins < 32 {
            spins += 1;
            std::thread::yield_now();
        } else {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

/// Opens a copied fixture map through `Native` and steps until the document & scene settle.
/// Ends on the editor screen, as before the Overview screen (P3-02b § 8.2 M6).
pub(crate) fn open_copied_map(harness: &mut Harness<'_, Native>, path: PathBuf) {
    harness.state_mut().app.request_open(path);
    step_until(harness, Duration::from_secs(10), |n| n.app.document().is_some() && !n.app.is_busy() && !n.app.is_shared_base_scanning() && n.scene.is_some());
    harness.state_mut().overview.screen = crate::overview_screen::Screen::Editor;
    harness.run_steps(2);
}

/// Steps until the jobs that started with the open have ended: the song, the checks and the
/// Overview's volume curves. When one of them ends, the lanes are read again from the map, which
/// takes back what a test writes into `Native::scene` or `Native::lanes`.
pub(crate) fn finish_opening(harness: &mut Harness<'_, Native>) {
    step_until(harness, Duration::from_secs(10), |n| !n.app.has_active_background_jobs() && !n.app.mapset_overview_in_flight());
}

/// Opens a copied fixture map and stays on the screen it lands on (the Overview by default).
pub(crate) fn open_copied_map_to_overview(harness: &mut Harness<'_, Native>, path: PathBuf) {
    harness.state_mut().app.request_open(path);
    step_until(harness, Duration::from_secs(10), |n| n.app.document().is_some() && !n.app.is_busy() && !n.app.is_shared_base_scanning() && n.scene.is_some());
    harness.run_steps(2);
}

/// Total hits across all lanes in the active scene snapshot.
pub(crate) fn total_hits(native: &Native) -> usize {
    native.scene.as_ref().map_or(0, |s| s.lanes.iter().map(|l| l.hit_count).sum())
}

/// Selected hit count in the active scene snapshot.
pub(crate) fn selection_count(native: &Native) -> usize {
    native.scene.as_ref().and_then(|s| s.selection.as_ref()).map_or(0, |s| s.count)
}

/// Opens a top-level menu (`File`, `Edit`, `Map`, `View`, etc.). When the menus are folded into
/// the "Menus" button (narrow windows, P2-01b) it opens that first, then the menu's submenu.
/// Returns the menu's rect and whether it was folded.
pub(crate) fn open_menu(harness: &mut Harness<'_, Native>, menu: &str) -> (egui::Rect, bool) {
    let folded = harness.query_by_label(menu).is_none() && harness.query_by_label("Menus").is_some();
    if folded {
        harness.get_by_label("Menus").click();
        harness.run_steps(2);
        harness.get_by_label(menu).hover();
        harness.run_steps(2);
    }
    let menu_btn = harness.get_by_label(menu);
    let menu_rect = menu_btn.rect();
    menu_btn.click();
    harness.run_steps(2);
    (menu_rect, folded)
}

/// Opens a top-level menu (`File`, `Edit`, `Map`, `View`, etc.) and clicks an item by label.
pub(crate) fn click_menu_item(harness: &mut Harness<'_, Native>, menu: &str, item: &str) {
    queue_menu_item_click(harness, menu, item);
    // 2 steps complete pointer down+up; 3rd step lets newly opened centered Areas settle.
    harness.run_steps(3);
}

/// Opens a top-level menu and puts a click on an item into the next frame.
/// Matches either exact `item` or `"{item} <shortcut>"` (when egui appends shortcut text in AccessKit),
/// and picks the dropdown item horizontally aligned with the opened top-level menu below the bar.
/// When the menus are folded into the "Menus" button (narrow windows, P2-01b), it opens that first
/// and picks the item from the submenu that opens to the right of `menu`.
pub(crate) fn queue_menu_item_click(harness: &mut Harness<'_, Native>, menu: &str, item: &str) {
    let (menu_rect, folded) = open_menu(harness, menu);
    let matches: Vec<_> = harness
        .query_all_by_label_contains(item)
        .filter(|n| {
            n.accesskit_node().label().is_some_and(|lbl| {
                lbl == item || lbl.strip_prefix(item).is_some_and(|rest| rest.starts_with(' ') || rest.starts_with('\n') || rest.starts_with('\t'))
            })
        })
        .collect();
    assert!(!matches.is_empty(), "menu {menu:?} (rect={menu_rect:?}) -> {item:?}: no matching AccessKit item found");
    let rects: Vec<(String, egui::Rect)> = matches.iter().map(|n| (n.accesskit_node().label().unwrap_or_default().to_string(), n.rect())).collect();
    let dropdown: Vec<_> = matches
        .into_iter()
        .filter(|n| {
            if folded {
                // The submenu opens just right of its row (egui may shift it up to fit the window).
                (n.rect().left() - menu_rect.right()).abs() < 40.0
            } else {
                n.rect().top() >= menu_rect.bottom() - 2.0 && (n.rect().left() - menu_rect.left()).abs() < 120.0
            }
        })
        .collect();
    assert!(
        !dropdown.is_empty(),
        "menu {menu:?} (rect={menu_rect:?}) -> {item:?}: dropdown did not contain matching item (all matches={rects:?}, popup_open={})",
        egui::Popup::is_any_open(&harness.ctx),
    );
    let target = dropdown.into_iter().min_by(|a, b| a.rect().top().total_cmp(&b.rect().top())).unwrap();
    target.click();
}

/// Opens a top-level menu (`File`, `View`, etc.) and opens a nested submenu (`Import`,
/// `Export more`, `Backups & Revert`, `Lanes`, `Workspace`) inside it. Works both unfolded
/// (`1920x1080`) and folded into `"Menus"` (`1600x900`, `1280x720`, `1024x720`).
pub(crate) fn open_submenu(harness: &mut Harness<'_, Native>, menu: &str, submenu: &str) -> egui::Rect {
    let (menu_rect, folded) = open_menu(harness, menu);
    let find_sub_rect = |h: &Harness<'_, Native>| -> egui::Rect {
        let mut matches: Vec<_> = h
            .query_all_by_label_contains(submenu)
            .filter(|n| {
                n.accesskit_node().label().is_some_and(|lbl| {
                    lbl == submenu || lbl.strip_prefix(submenu).is_some_and(|rest| rest.starts_with(' ') || rest.starts_with('\n') || rest.starts_with('\t'))
                })
            })
            .filter(|n| {
                if folded {
                    (n.rect().left() - menu_rect.right()).abs() < 50.0
                } else {
                    n.rect().top() >= menu_rect.bottom() - 2.0 && (n.rect().left() - menu_rect.left()).abs() < 120.0
                }
            })
            .collect();
        matches.sort_by(|a, b| a.rect().top().total_cmp(&b.rect().top()));
        matches.first().unwrap_or_else(|| panic!("menu {menu:?} (rect={menu_rect:?}) -> submenu {submenu:?}: not found")).rect()
    };
    let sub_rect = find_sub_rect(harness);
    harness.input_mut().events.push(egui::Event::PointerMoved(sub_rect.center()));
    harness.run_steps(2);
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: sub_rect.center(),
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: sub_rect.center(),
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(2);
    sub_rect
}

/// Opens `menu -> submenu` and clicks a leaf `item` inside that submenu.
pub(crate) fn click_submenu_item(harness: &mut Harness<'_, Native>, menu: &str, submenu: &str, item: &str) {
    let sub_rect = open_submenu(harness, menu, submenu);
    let matches: Vec<_> = harness
        .query_all_by_label_contains(item)
        .filter(|n| {
            n.accesskit_node().label().is_some_and(|lbl| {
                lbl == item || lbl.strip_prefix(item).is_some_and(|rest| rest.starts_with(' ') || rest.starts_with('\n') || rest.starts_with('\t'))
            })
        })
        .collect();
    assert!(!matches.is_empty(), "menu {menu:?} -> {submenu:?} (rect={sub_rect:?}) -> {item:?}: no matching AccessKit item found");
    let rects: Vec<(String, egui::Rect)> = matches.iter().map(|n| (n.accesskit_node().label().unwrap_or_default().to_string(), n.rect())).collect();
    let dropdown: Vec<_> =
        matches.into_iter().filter(|n| (n.rect().left() - sub_rect.right()).abs() < 60.0 || (sub_rect.left() - n.rect().right()).abs() < 60.0).collect();
    assert!(
        !dropdown.is_empty(),
        "menu {menu:?} -> {submenu:?} (rect={sub_rect:?}) -> {item:?}: submenu popup did not contain item (all matches={rects:?}, popup_open={})",
        egui::Popup::is_any_open(&harness.ctx),
    );
    let target = dropdown.into_iter().min_by(|a, b| a.rect().top().total_cmp(&b.rect().top())).unwrap();
    target.click();
    harness.run_steps(3);
}

/// Sends a real mouse-wheel scroll at `pos` (`delta_y < 0` scrolls down to reveal lower content).
pub(crate) fn scroll_at(harness: &mut Harness<'_, Native>, pos: egui::Pos2, delta_y: f32) {
    wheel(harness, pos, egui::MouseWheelUnit::Point, egui::vec2(0.0, delta_y), egui::Modifiers::NONE);
}

/// Replaces the text in the currently focused `TextEdit` via real keyboard events.
pub(crate) fn replace_focused_text(harness: &mut Harness<'_, Native>, text: &str) {
    harness.key_press_modifiers(CTRL, egui::Key::A);
    harness.step();
    harness.key_press(egui::Key::Backspace);
    harness.step();
    if !text.is_empty() {
        harness.input_mut().events.push(egui::Event::Text(text.to_string()));
        harness.step();
    }
}

/// Asserts `rect` has positive area and lies inside `viewport` (1 px rounding tolerance).
pub(crate) fn assert_rect_in_viewport(rect: egui::Rect, viewport: egui::Rect, name: &str) {
    assert!(rect.width() > 0.0 && rect.height() > 0.0, "{name} has zero-sized rect: {rect:?}");
    assert!(
        rect.left() >= viewport.left() - 1.0
            && rect.top() >= viewport.top() - 1.0
            && rect.right() <= viewport.right() + 1.0
            && rect.bottom() <= viewport.bottom() + 1.0,
        "{name} rect {rect:?} is clipped outside viewport {viewport:?}"
    );
}

/// Asserts an AccessKit node matched by exact `label` exists and lies inside viewport bounds.
pub(crate) fn assert_label_in_viewport(harness: &Harness<'_, Native>, label: &str, context: &str) {
    let viewport = harness.ctx.content_rect();
    let node = harness.query_by_label(label).unwrap_or_else(|| panic!("{context}: missing AccessKit node with label {label:?}"));
    assert_rect_in_viewport(node.rect(), viewport, &format!("{context} -> {label:?}"));
}

#[test]
fn start_screen_renders_cleanly_without_document() {
    let scratch = Scratch::new("kittest-start");
    let mut harness = build_harness(&scratch);
    harness.run_steps(2);

    assert!(harness.state().app.document().is_none());
    assert!(harness.state().app.error().is_none());
    assert!(harness.query_by_label("Open a map to start hitsounding").is_some(), "Start screen should render its primary heading");
}

#[test]
fn open_copied_fixture_edit_undo_redo_and_save_on_disk() {
    let scratch = Scratch::new("kittest-edit-save");
    let map_path = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Save Pack (dawsu! tests) [Test].osu");
    let original_bytes = fs::read(&map_path).expect("read original fixture copy");

    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map_path.clone());
    assert!(harness.state().app.error().is_none());
    assert!(!harness.state().app.is_dirty());

    let before_hits = total_hits(harness.state());
    assert!(before_hits > 0, "fixture should load existing hits");

    // Place a new hit on an existing hit-object timestamp (0 ms) so Save writes into the `.osu`.
    harness.state_mut().app.reset_fresh_open_for_tests();
    harness.run_steps(1);
    let lane_count = harness.state().scene.as_ref().unwrap().lanes.len();
    assert!((0..lane_count).any(|row| harness.state_mut().app.toggle_step_hit(row, 0.0)), "at least one lane should accept a new hit at 0 ms");
    harness.run_steps(2);
    assert!(harness.state().app.is_dirty());
    assert_eq!(total_hits(harness.state()), before_hits + 1);

    // Undo via real Ctrl+Z key event through egui_kittest.
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(2);
    assert_eq!(total_hits(harness.state()), before_hits, "Ctrl+Z should undo the added hit");

    // Redo via real Ctrl+Y key event through egui_kittest.
    harness.key_press_modifiers(CTRL, egui::Key::Y);
    harness.run_steps(2);
    assert_eq!(total_hits(harness.state()), before_hits + 1, "Ctrl+Y should redo the added hit");

    // Save via real Ctrl+S key event and confirm the copied .osu updates cleanly on disk.
    harness.key_press_modifiers(CTRL, egui::Key::S);
    step_until(&mut harness, Duration::from_secs(10), |n| !n.app.is_busy() && !n.app.is_dirty());
    assert!(harness.state().app.error().is_none());

    let saved_bytes = fs::read(&map_path).expect("read saved .osu");
    assert_ne!(saved_bytes, original_bytes, "Save should write the added hit to disk");
    let saved_text = String::from_utf8(saved_bytes).expect("saved .osu is valid UTF-8");
    assert!(saved_text.contains("[HitObjects]"));
    assert!(saved_text.contains("Title:Save Pack"));
}

#[test]
fn wave2_shortcuts_and_palette_requests_work_on_start_and_editor() {
    let scratch = Scratch::new("kittest-wave2-shortcuts");
    let map_path = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Save Pack (dawsu! tests) [Test].osu");

    let mut harness = build_harness(&scratch);
    harness.run_steps(2);

    // On Start screen: F1 opens Preferences -> Shortcuts, Ctrl+O triggers open-map dialog request.
    harness.key_press(egui::Key::F1);
    harness.run_steps(2);
    assert!(harness.state().prefs.open, "F1 on Start should open Preferences");
    assert_eq!(harness.state().prefs.tab, "shortcuts");
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    assert!(!harness.state().prefs.open);

    harness.key_press_modifiers(CTRL, egui::Key::O);
    harness.run_steps(2);
    assert_eq!(harness.state().open_map_dialog_requests, 1, "Ctrl+O on Start should drain shortcut open request");
    assert!(!harness.state_mut().app.take_shortcut_open_request());

    // In Editor: reviewOutput, importOsz, and openFolder must dispatch before edit_dialog cancels them.
    open_copied_map(&mut harness, map_path);
    harness.state_mut().app.command("reviewOutput");
    harness.run_steps(2);
    assert!(harness.state().export.open, "reviewOutput command should open Export window");
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    assert!(!harness.state().export.open);

    harness.state_mut().app.command("importOsz");
    harness.run_steps(2);
    assert_eq!(harness.state().import_osz_dialog_requests, 1, "importOsz command should open .osz picker");

    harness.state_mut().app.command("openFolder");
    harness.run_steps(2);
    assert!(harness.state().app.requested_edit().is_none(), "openFolder should be consumed");
    assert!(harness.state().app.error().is_none(), "openFolder on open map should succeed");

    // Returning to Start screen with a map still open: global F1 still works while editing keys stay blocked.
    click_menu_item(&mut harness, "File", "Start screen");
    assert!(harness.state().start.home);
    let hits_before = total_hits(harness.state());
    harness.key_press_modifiers(CTRL, egui::Key::A);
    harness.key_press(egui::Key::Delete);
    harness.run_steps(2);
    assert_eq!(total_hits(harness.state()), hits_before, "Start screen must block beatmap editing shortcuts when start.home is true");
    assert!(!harness.state().app.is_dirty(), "hidden open map must stay clean after Start screen keys");
    harness.key_press(egui::Key::F1);
    harness.run_steps(2);
    assert!(harness.state().prefs.open, "F1 must still work on Start screen with an open map");
}

#[test]
fn wave2_closing_cancel_disarms_update_and_save_finishes_closing() {
    let scratch = Scratch::new("kittest-wave2-closing");
    let map_path = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Save Pack (dawsu! tests) [Test].osu");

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
    harness.state().update_state.arm_verified_download(&data_dir).expect("arm verified download");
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
fn closing_keysounds_only_can_save_despite_a_previous_error() {
    let scratch = Scratch::new("quit-keysounds-only");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, source);
    h.state_mut().app.reset_fresh_open_for_tests();
    let native = h.state_mut();
    native.start.home = false;
    native.keys_mode = true;
    native.roll.refresh(&mut native.app);
    native.roll.send(&mut native.app, serde_json::json!({"kind":"add_track","name":"Piano"}));
    assert!(native.app.has_dirty_keysounds() && !native.app.has_dirty_beatmap());
    h.run_steps(2);
    h.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
    h.run_steps(2);
    assert!(h.state().closing.asking);
    // Simulate an error arriving on the click frame, before the next error modal opens.
    h.get_by_label("Save").click();
    h.state_mut().app.set_error(Some("Earlier unrelated error".into()));
    step_until(&mut h, Duration::from_secs(10), |n| n.closing.allowed);
    assert!(!h.state().app.is_dirty());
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
    harness.key_press_modifiers(CTRL, egui::Key::A);
    harness.run_steps(2);
    let selected_before = selection_count(harness.state());
    assert!(selected_before > 0);
    harness.state_mut().tool_picker = Some(egui::pos2(300.0, 300.0));
    harness.run_steps(2);
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    assert!(harness.state().tool_picker.is_none(), "Escape should close tool picker");
    assert_eq!(selection_count(harness.state()), selected_before, "Escape on tool picker must not clear beatmap selection");

    harness.state_mut().tool_picker = Some(egui::pos2(300.0, 300.0));
    harness.run_steps(2);
    harness.get_by_label("Mute").click();
    harness.run_steps(2);
    assert_eq!(harness.state().app.tool(), dawsu_editor::tools::ToolKind::Mute);
    assert!(harness.state().tool_picker.is_none());
}

/// Waits until "Start at hit" staged every queued browser import on its worker and the map took it.
pub(crate) fn wait_imports(harness: &mut Harness<'_, Native>) {
    step_until(harness, Duration::from_secs(10), |n| n.browser.pending_imports.is_empty());
    harness.run_steps(2);
}
mod ranking_checks;

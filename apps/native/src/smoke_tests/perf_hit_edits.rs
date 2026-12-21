//! Frame cost while editing hits on a real, dense map (owner report 2026-12-13: "when placing hits
//! it's so laggy, I drop frames"). `perf_hit_edits_showcase` is an ignored benchmark: run it with
//!
//! `cargo test --release -p dawsu-native perf_hit_edits_showcase -- --ignored --nocapture`
//!
//! It copies the showcase map folder (`DAWSU_PERF_MAP_DIR`, default
//! `E:\dev-caches\showcase-maps\Periphery - Reptile`) into a scratch folder, opens the copy and
//! drives the real `Native::draw_ui` with pointer events: 200 Draw-tool placements, 50 drags with
//! the Select tool, 50 Erase-tool deletions, then scroll, zoom and (simulated) playback frames.
//! Each frame's cost is the `draw_ui` time (update + paint into shapes) plus the tessellation of
//! that frame's shapes, as the real window pays both before the GPU upload. It prints p50, p95 and
//! max per phase, and the share of frames over 16 ms. The test skips when the map is missing.

use super::open_copied_map;
use crate::{Native, theme, updater};
use dawsu_application::Application;
use dawsu_editor::tools::ToolKind;
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::Harness;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

type H = Harness<'static, Native>;

/// Nanoseconds the last `draw_ui` call took (one harness per test thread, so one writer).
static DRAW_NS: AtomicU64 = AtomicU64::new(0);

const DEFAULT_MAP_DIR: &str = r"E:\dev-caches\showcase-maps\Periphery - Reptile";

fn map_dir() -> PathBuf {
    std::env::var_os("DAWSU_PERF_MAP_DIR").map_or_else(|| PathBuf::from(DEFAULT_MAP_DIR), PathBuf::from)
}

/// Copies every file of `src` into `scratch/mapset` and returns the copied `.osu` (the first one).
fn copy_mapset(scratch: &Scratch, src: &Path) -> Option<PathBuf> {
    let dst = scratch.path("mapset");
    std::fs::create_dir_all(&dst).ok()?;
    let mut osu = None;
    for entry in std::fs::read_dir(src).ok()?.flatten() {
        if !entry.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        let to = dst.join(entry.file_name());
        std::fs::copy(entry.path(), &to).ok()?;
        if to.extension().is_some_and(|e| e.eq_ignore_ascii_case("osu")) && osu.is_none() {
            osu = Some(to);
        }
    }
    osu
}

fn build_timed_harness(scratch: &Scratch) -> H {
    let app = Application::headless_with_projects(scratch.path("data"));
    let state = Native::new(app, Arc::new(updater::StagedUpdate::default()), 1.0);
    Harness::builder()
        // Leave enough visible lanes and grid cells for the 200 placements to stay distinct.
        .with_size(egui::vec2(2560.0, 1440.0))
        .with_step_dt(1.0 / 60.0)
        .allow_missing_glyphs()
        .with_context_setup(|ctx| {
            theme::apply(ctx);
            ctx.options_mut(|o| o.quit_shortcuts.clear());
        })
        .build_ui_state(
            |ui, native: &mut Native| {
                let t = Instant::now();
                let span = crate::perf_probe::Span::new("draw_ui");
                native.draw_ui(ui);
                drop(span);
                DRAW_NS.store(t.elapsed().as_nanos() as u64, Ordering::Relaxed);
            },
            state,
        )
}

/// One frame's cost: `draw_ui` plus tessellating its shapes.
fn frame(h: &mut H) -> Duration {
    h.step();
    let draw = Duration::from_nanos(DRAW_NS.load(Ordering::Relaxed));
    let shapes = h.output().shapes.clone();
    let ppp = h.ctx.pixels_per_point();
    let t = Instant::now();
    let span = crate::perf_probe::Span::new("tessellate");
    let _ = h.ctx.tessellate(shapes, ppp);
    drop(span);
    draw + t.elapsed()
}

fn push(h: &mut H, e: egui::Event) {
    h.input_mut().events.push(e);
}

fn button(h: &mut H, pos: egui::Pos2, pressed: bool) {
    push(h, egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
}

/// Screen point of `ms` on the lane whose header rect is `row`.
fn at(h: &H, ms: f64, row: egui::Rect) -> egui::Pos2 {
    let s = h.state();
    egui::pos2(s.view.drop_geom.time_left + s.view.x_of(ms), row.center().y)
}

/// Header rects (with their `Lanes::rows` index) of lanes fully inside the lane area.
fn visible_rows(h: &H) -> Vec<(usize, egui::Rect)> {
    let s = h.state();
    let outer = s.view.drop_geom.outer;
    s.view.header_rects.iter().filter(|(_, r)| r.top() >= outer.top() && r.bottom() <= outer.bottom()).copied().collect()
}

/// The hit on lane row `idx` nearest `ms`.
fn nearest_on_row(h: &H, idx: usize, ms: f64) -> Option<f64> {
    h.state().lanes.rows.get(idx)?.hits_ms.iter().copied().min_by(|a, b| (a - ms).abs().total_cmp(&(b - ms).abs()))
}

fn total_hits(h: &H) -> usize {
    super::total_hits(h.state())
}

struct Stats(Vec<Duration>, Vec<(&'static str, Duration, Duration, u32)>);

impl Stats {
    /// Takes the probe spans gathered since the last phase with the phase's frame times.
    fn of(frames: Vec<Duration>) -> Self {
        Stats(frames, crate::perf_probe::take())
    }

    fn report(mut self, label: &str) {
        let frames = self.0.len().max(1) as f64;
        let mut spans = std::mem::take(&mut self.1);
        spans.sort_by_key(|s| std::cmp::Reverse(s.1));
        let v = &mut self.0;
        v.sort();
        let pct = |p: f64| v[((v.len() as f64 - 1.0) * p).round() as usize];
        let over = v.iter().filter(|d| **d > Duration::from_millis(16)).count();
        eprintln!(
            "perf_hit_edits [{label:>8}] frames={:>4} p50={:>6.2}ms p95={:>6.2}ms max={:>6.2}ms over16ms={over} ({:.1}%)",
            v.len(),
            pct(0.5).as_secs_f64() * 1e3,
            pct(0.95).as_secs_f64() * 1e3,
            v.last().unwrap().as_secs_f64() * 1e3,
            100.0 * over as f64 / frames,
        );
        let total_of = |n: &str| spans.iter().find(|s| s.0 == n).map_or(Duration::ZERO, |s| s.1);
        let top: Duration = [
            "app.poll",
            "other_jobs",
            "drums.sync",
            "scene.rebuild",
            "view_sync",
            "shortcuts",
            "menu_bar",
            "show_editor",
            "windows",
            "drum_windows",
            "overlays",
            "finish",
        ]
        .iter()
        .map(|n| total_of(n))
        .sum();
        let unaccounted = total_of("draw_ui").saturating_sub(top);
        eprintln!("    {:<26} avg/frame={:>6.3}ms", "(draw_ui unaccounted)", unaccounted.as_secs_f64() * 1e3 / frames);
        for (name, total, max, count) in spans.iter().take(26) {
            eprintln!("    {name:<26} avg/frame={:>6.3}ms max={:>6.2}ms calls={count}", total.as_secs_f64() * 1e3 / frames, max.as_secs_f64() * 1e3);
        }
    }
}

#[test]
#[ignore = "benchmark: run by hand in a release build before and after a perf change"]
fn perf_hit_edits_showcase() {
    measure_showcase(false);
}

#[test]
#[ignore = "dense local showcase with at least 57 lanes"]
fn perf_dense_panels() {
    measure_showcase(true);
}

fn measure_showcase(panels: bool) {
    let src = map_dir();
    if !panels && !src.is_dir() {
        eprintln!("perf_hit_edits: skipped, no map folder at {}", src.display());
        return;
    }
    let scratch = Scratch::new("perf-hit-edits");
    let map = copy_mapset(&scratch, &src).expect("copy the showcase mapset");
    let mut h = build_timed_harness(&scratch);
    open_copied_map(&mut h, map);
    h.state_mut().app.reset_fresh_open_for_tests();
    if panels {
        h.state_mut().open_mixer();
        h.state_mut().mixer.spectrum.open = true;
        h.state_mut().app.update_preferences(|p| {
            p.show_browser = true;
            p.right_zone_tab = "media".into();
        });
    }
    // Let the waveform and other background jobs land before measuring.
    for _ in 0..240 {
        h.step();
        if !h.state().app.is_busy() && h.state().song.peaks.len() == h.state().app.active_waveform().len() && !h.state().song.peaks.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    {
        let s = h.state_mut();
        s.view.start_ms = 60_000.0;
        s.view.ms_per_px = 4.0;
    }
    h.run_steps(4);
    let rows = visible_rows(&h);
    let lanes = h.state().lanes.rows.len();
    if panels {
        assert!(lanes >= 57 && h.state().mixer_rect.is_some() && h.state().mixer.spectrum.open && h.state().zones.right_zone.is_some());
        eprintln!("Dense showcase: Mixer, Browser and Spectrum open");
    }
    let hits0 = total_hits(&h);
    eprintln!("perf_hit_edits: lanes={lanes} visible={} hits={hits0} objects={}", rows.len(), h.state().song.points.len());
    assert!(rows.len() >= 2, "need visible lanes");
    let width = h.state().view.drop_geom.outer.right() - h.state().view.drop_geom.time_left;
    let view_ms = f64::from(width) * h.state().view.ms_per_px;

    // 1. Place: 200 Draw-tool clicks spread over the visible lanes and time.
    h.state_mut().app.set_tool(ToolKind::Draw);
    h.run_steps(2);
    crate::perf_probe::take();
    let mut place = Vec::new();
    let mut placed = Vec::new();
    for i in 0..200usize {
        let (idx, row) = rows[i % rows.len()];
        let ms = 60_000.0 + 200.0 + (i / rows.len()) as f64 * (view_ms - 400.0) / (200 / rows.len() + 1) as f64 + (i % 7) as f64 * 31.0;
        let pos = at(&h, ms, row);
        push(&mut h, egui::Event::PointerMoved(pos));
        place.push(frame(&mut h));
        button(&mut h, pos, true);
        place.push(frame(&mut h));
        button(&mut h, pos, false);
        place.push(frame(&mut h));
        placed.push((ms, idx, row));
    }
    let place = Stats::of(place);
    let hits1 = total_hits(&h);
    eprintln!("perf_hit_edits: placed {} hits", hits1 as i64 - hits0 as i64);
    assert!(hits1 >= hits0 + 150, "the Draw clicks must place hits ({hits0} -> {hits1})");

    // 2. Drag: press each of 50 placed hits with Select and move it 40 px over 10 frames.
    h.state_mut().app.set_tool(ToolKind::Select);
    h.run_steps(2);
    crate::perf_probe::take();
    let mut drag = Vec::new();
    let mut moved = 0;
    for &(ms, idx, row) in placed.iter().step_by(4).take(50) {
        let Some(hit) = nearest_on_row(&h, idx, ms) else { continue };
        let p = at(&h, hit, row);
        push(&mut h, egui::Event::PointerMoved(p));
        drag.push(frame(&mut h));
        button(&mut h, p, true);
        drag.push(frame(&mut h));
        for step in 1..=10 {
            push(&mut h, egui::Event::PointerMoved(p + egui::vec2(4.0 * step as f32, 0.0)));
            drag.push(frame(&mut h));
        }
        button(&mut h, p + egui::vec2(40.0, 0.0), false);
        drag.push(frame(&mut h));
        moved += usize::from(nearest_on_row(&h, idx, hit).is_none_or(|t| (t - hit).abs() > 1.0));
    }
    eprintln!("perf_hit_edits: drags that moved their hit: {moved}/50");
    assert!(moved >= 25, "the drags must move hits ({moved}/50)");

    let drag = Stats::of(drag);

    // 3. Delete: 50 Erase-tool clicks on hits in view.
    h.state_mut().app.set_tool(ToolKind::Erase);
    h.run_steps(2);
    crate::perf_probe::take();
    let mut erase = Vec::new();
    let before_erase = total_hits(&h);
    for &(ms, idx, row) in placed.iter().skip(1).step_by(4).take(50) {
        let p = at(&h, nearest_on_row(&h, idx, ms).unwrap_or(ms), row);
        push(&mut h, egui::Event::PointerMoved(p));
        erase.push(frame(&mut h));
        button(&mut h, p, true);
        erase.push(frame(&mut h));
        button(&mut h, p, false);
        erase.push(frame(&mut h));
    }
    let erase = Stats::of(erase);
    let after_erase = total_hits(&h);
    eprintln!("perf_hit_edits: erased {} hits", before_erase as i64 - after_erase as i64);
    assert!(after_erase + 25 <= before_erase, "the Erase clicks must delete hits ({before_erase} -> {after_erase})");
    h.state_mut().app.set_tool(ToolKind::Select);
    h.run_steps(2);
    crate::perf_probe::take();

    // 4. Scroll: pan 30 px per frame for 240 frames.
    let mut scroll = Vec::new();
    for _ in 0..240 {
        let s = h.state_mut();
        s.view.start_ms += 30.0 * s.view.ms_per_px;
        scroll.push(frame(&mut h));
    }

    let scroll = Stats::of(scroll);

    // 5. Zoom: out and back in, 120 frames.
    let mut zoom = Vec::new();
    for i in 0..120 {
        let s = h.state_mut();
        s.view.ms_per_px *= if i < 60 { 1.04 } else { 1.0 / 1.04 };
        zoom.push(frame(&mut h));
    }

    let zoom = Stats::of(zoom);

    // 6. Playback: simulated transport, 16.7 ms per frame for 300 frames.
    h.state_mut().view.start_ms = 60_000.0;
    h.state_mut().app.set_simulated_playing_for_tests(Some(true));
    h.run_steps(2);
    crate::perf_probe::take();
    let mut play = Vec::new();
    for _ in 0..300 {
        h.state_mut().app.advance_simulated_playback_for_tests(1000.0 / 60.0);
        play.push(frame(&mut h));
    }
    let play = Stats::of(play);
    h.state_mut().app.set_simulated_playing_for_tests(Some(false));

    place.report("place");
    drag.report("drag");
    erase.report("erase");
    scroll.report("scroll");
    zoom.report("zoom");
    play.report("playback");
}

/// DAWSU_TRIAL points to an isolated synthetic sample project and a map/ folder.
/// Bind its verified settings to the copied path, never open the source in place.
#[test]
#[ignore = "local HS Garstka Trial with generated samples"]
fn perf_drum_trial() {
    measure_trial(false, false, false);
}

#[test]
#[ignore = "isolated HS Garstka Trial, simulated transport and silent VST routing"]
fn perf_route_matrix() {
    for shared in [true, false] {
        for vst in [false, true] {
            for playing in [false, true] {
                measure_trial(shared, vst, playing);
            }
        }
    }
}

fn measure_trial(shared: bool, vst: bool, playing: bool) {
    let (_scratch, mut h, _) = trial_harness();
    // Song completion legitimately republishes the schedule. Keep it outside steady editing.
    super::step_until(&mut h, Duration::from_secs(30), |n| !n.app.is_song_loading());
    assert!(h.state().app.active_song_clip().is_some() && h.state().app.duration_ms() >= 41_000.);
    let generation = h.state().app.document_generation();
    if shared {
        let captured = h.state_mut().app.shared_base_capture_current().unwrap();
        assert!(captured.has_base && captured.base_moment_count > 0);
        super::settle_jobs(&mut h, "captured base");
    }
    let n = h.state_mut();
    if vst {
        super::ux_wave3::install_silent_drum_vst(&mut n.app, true);
        n.drums.sync_vst(&mut n.app);
    }
    n.app.set_simulated_playing_for_tests(Some(playing));
    h.run_steps(4);
    let native = h.state();
    let actual = |h: &H| {
        let mut hits: Vec<_> = h.state().lanes.rows.iter().flat_map(|r| r.hits_ms.iter().map(|t| (*t as i64, r.name.clone()))).collect();
        hits.sort();
        hits
    };
    let mut expected: Vec<_> = include_str!("../../../../crates/dawsu-application/src/tests/project_workflow/drum_clicks.csv")
        .lines()
        .skip(1)
        .map(|line| {
            let mut cols = line.split(',');
            (cols.next().unwrap().parse::<i64>().unwrap(), cols.next().unwrap().to_string())
        })
        .collect();
    expected.sort();
    assert_eq!(expected.len(), 65);
    assert_eq!(expected.iter().map(|p| p.0).collect::<std::collections::BTreeSet<_>>().len(), 55);
    assert_eq!(actual(&h), expected);
    let g = &native.view.drop_geom;
    let width = f64::from(g.timeline.right() - g.time_left);
    h.state_mut().view.ms_per_px = 16000. / width;
    h.state_mut().app.set_snap(false, 4);
    h.state_mut().app.set_tool(ToolKind::Draw);
    h.run_steps(4);
    let view = &h.state().view;
    assert!((view.start_ms - 25000.).abs() < 0.1, "start {}", view.start_ms);
    assert!((f64::from(view.drop_geom.timeline.right() - view.drop_geom.time_left) * view.ms_per_px - 16000.).abs() < 0.1);
    let (idx, row) = visible_rows(&h).into_iter().find(|(i, _)| h.state().lanes.rows[*i].name == "Kick R").unwrap();
    let check_session = |h: &H| {
        let n = h.state();
        assert_eq!(n.app.shared_base_enabled(), shared);
        assert_eq!(n.app.is_playing(), playing);
        let lane = &n.app.document().unwrap().composer.lanes[n.lanes.rows[idx].scene_row];
        if vst {
            assert_eq!(n.app.drum_vst().unwrap().routed_note_for(lane), Some(36));
        } else {
            assert!(n.app.drum_vst().is_none() && n.app.lane_clip(lane).is_some());
        }
    };
    check_session(&h);
    assert_eq!(actual(&h), expected);
    let route = if vst { "mock VST" } else { "samples" };
    let base = if shared { "on" } else { "off" };
    eprintln!(
        "HS Garstka Trial 65 hits, 55 times, 25-41 s, {route}, Shared Base {base}, CPU only, debug_assertions={}, simulated playing={playing}, ms/px={}",
        cfg!(debug_assertions),
        view.ms_per_px
    );
    let mut place = Vec::new();
    let mut release = Vec::new();
    crate::perf_probe::take();
    for i in 0..30 {
        let time = 25150. + i as f64 * 500.;
        let pos = at(&h, time, row);
        push(&mut h, egui::Event::PointerMoved(pos));
        place.push(frame(&mut h));
        button(&mut h, pos, true);
        place.push(frame(&mut h));
        button(&mut h, pos, false);
        release.push(frame(&mut h));
        place.push(*release.last().unwrap());
        place.push(frame(&mut h));
        let hit = nearest_on_row(&h, idx, time).unwrap();
        assert!((hit - time).abs() < 10., "{time} -> {hit}");
        expected.push((hit as i64, "Kick R".to_string()));
        expected.sort();
        assert_eq!(actual(&h), expected);
    }
    let places = Stats::of(place);
    places.report("trial-place");
    Stats::of(release).report("trial-release");

    h.state_mut().app.set_tool(ToolKind::Select);
    h.run_steps(10);
    crate::perf_probe::take();
    let mut drag = Vec::new();
    let mut max_lag: f64 = 0.;
    let mut releases = Vec::new();
    let mut previews = Vec::new();
    for i in 0..30 {
        let start = nearest_on_row(&h, idx, 25150. + i as f64 * 500.).unwrap();
        let pos = at(&h, start, row);
        push(&mut h, egui::Event::PointerMoved(pos));
        drag.push(frame(&mut h));
        button(&mut h, pos, true);
        drag.push(frame(&mut h));
        let revision = h.state().app.document().unwrap().composer.history.version();
        for step in 1..=10 {
            push(&mut h, egui::Event::PointerMoved(pos + egui::vec2(step as f32 * 2., 0.)));
            drag.push(frame(&mut h));
            assert_eq!(h.state().app.document().unwrap().composer.history.version(), revision);
            assert_eq!(h.state().app.document_generation(), generation);
            if step >= 3 {
                previews.push(*drag.last().unwrap());
                let (offset, vertical) = h.state().view.motion.drum_drag.expect("visible drum preview");
                assert_eq!(vertical, 0);
                assert!((offset / h.state().view.ms_per_px - (step - 1) as f64 * 2.).abs() < 1.1, "step {step} offset {offset}");
                assert_eq!(nearest_on_row(&h, idx, start), Some(start));
            }
            max_lag = max_lag.max(h.state().view.motion.follow_offset_ms().abs());
        }
        let target = start + 20. * h.state().view.ms_per_px;
        button(&mut h, pos + egui::vec2(20., 0.), false);
        releases.push(frame(&mut h));
        drag.push(*releases.last().unwrap());
        drag.push(frame(&mut h));
        max_lag = max_lag.max(h.state().view.motion.follow_offset_ms().abs());
        let end = nearest_on_row(&h, idx, target).unwrap();
        assert!((end - target).abs() < 10., "drag {i}: {start} -> {end}, wanted {target}");
        let at = expected.iter().position(|(t, n)| *t == start as i64 && n == "Kick R").unwrap();
        expected[at].0 = end as i64;
        expected.sort();
        assert_eq!(actual(&h), expected, "drag {i}");
    }
    check_session(&h);
    eprintln!("Verified 65 -> {} hits after 30 placements and 30 drags", expected.len());
    Stats::of(drag).report("trial-drag");
    Stats::of(releases).report("trial-up");
    Stats::of(previews).report("trial-preview");
    assert_eq!(max_lag, 0., "painted selection trailed the scene by {max_lag} song ms");
}

fn trial_harness() -> (Scratch, H, PathBuf) {
    use dawsu_foundation::digest::sha256_hex;
    let input = PathBuf::from(std::env::var_os("DAWSU_TRIAL").expect("set DAWSU_TRIAL"));
    let scratch = Scratch::new("perf-drum-trial");
    copy_mapset(&scratch, &input.join("map")).expect("copy trial mapset");
    let map = scratch.path("mapset/trial.osu").canonicalize().unwrap();
    let bytes = std::fs::read(&map).unwrap();
    assert!(String::from_utf8_lossy(&bytes).lines().any(|line| line == "Version:HS Garstka Trial"));
    let project = std::fs::read(input.join("trial.json")).unwrap();
    let settings: serde_json::Value = serde_json::from_slice(&project).unwrap();
    if !settings["settings"]["gain_recovery"].is_null() {
        assert_eq!(settings["settings"]["gain_recovery"]["current"]["map_digest"], sha256_hex(&bytes));
    } else {
        assert!(String::from_utf8_lossy(&bytes).split_once("[HitObjects]").unwrap().1.trim().is_empty());
    }
    assert!(settings["settings"]["drum_vst"].is_null());
    let key =
        if cfg!(windows) { sha256_hex(dawsu_foundation::display_path(&map).to_lowercase().as_bytes()) } else { sha256_hex(map.as_os_str().as_encoded_bytes()) };
    let projects = scratch.path("data/projects");
    std::fs::create_dir_all(&projects).unwrap();
    dawsu_foundation::safe_write::create(&projects.join(format!("{key}.json")), &project).unwrap();
    let mut h = build_timed_harness(&scratch);
    open_copied_map(&mut h, map.clone());
    super::settle_jobs(&mut h, "trial");
    let native = h.state();
    assert!(native.app.document().unwrap().hs_mode);
    assert!(native.drum_view.as_ref().is_some_and(|view| view.enabled));
    assert!(native.app.drum_vst_attached_id().is_none());
    assert!(!native.app.shared_base_enabled());
    (scratch, h, map)
}

#[test]
#[ignore = "local sample-based HS Garstka Trial on a disposable copy"]
fn mouse_drum_trial() {
    let (scratch, mut h, map) = trial_harness();
    let snapshot = |h: &H| {
        let scene = h.state().scene.as_ref().unwrap();
        let mut hits = Vec::new();
        for (time, volume, voices) in scene.moments.hits_by_time() {
            for voice in voices {
                hits.push((time.round() as i64, scene.lanes[voice.row].name.clone(), voice.gain.unwrap_or(volume)));
            }
        }
        hits.sort();
        hits
    };
    let mut expected = snapshot(&h);
    let blank = expected.is_empty();
    if blank {
        let saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(PathBuf::from(std::env::var_os("DAWSU_TRIAL").unwrap()).join("trial.json")).unwrap()).unwrap();
        let start = saved["settings"]["view_start"].as_f64().unwrap();
        assert!((h.state().view.start_ms - start).abs() < 0.01, "blank map opened at {} instead of {start}", h.state().view.start_ms);
    }
    super::step_until(&mut h, Duration::from_secs(30), |n| !n.app.is_song_loading());
    assert!(h.state().app.duration_ms() >= 41000.);
    if !blank {
        assert_eq!(expected.len(), 65);
    }
    let app = &mut h.state_mut().app;
    app.set_normal_protection(false);
    if !blank {
        app.command("selectAll");
        app.command("delete");
    }
    app.set_insert_volume_match(false);
    app.set_tool(ToolKind::Draw);
    app.set_snap(true, 12);
    h.run_steps(4);
    assert!(snapshot(&h).is_empty());
    let g = &h.state().view.drop_geom;
    let width = f64::from(g.timeline.right() - g.time_left);
    h.state_mut().app.set_viewport(24750., width / 16500., 25.);
    h.state_mut().view.ms_per_px = 16500. / width;
    h.state_mut().view.start_ms = 24750.;
    h.run_steps(4);
    for (i, line) in include_str!("../../../../crates/dawsu-application/src/tests/project_workflow/drum_clicks.csv").lines().skip(1).enumerate() {
        let mut cols = line.split(',');
        let time = cols.next().unwrap().parse::<f64>().unwrap();
        let name = cols.next().unwrap();
        let volume = cols.next().unwrap().parse().unwrap();
        h.state_mut().app.set_insert_volume(volume);
        h.step();
        let (idx, row) = visible_rows(&h).into_iter().find(|(j, _)| h.state().lanes.rows[*j].name == name).unwrap_or_else(|| panic!("missing {name}"));
        let pos = at(&h, time, row);
        push(&mut h, egui::Event::PointerMoved(pos));
        h.step();
        button(&mut h, pos, true);
        h.step();
        button(&mut h, pos, false);
        h.run_steps(3);
        assert_eq!(snapshot(&h).len(), i + 1, "{line} {pos:?}");
        if blank {
            let sound = match name {
                "Kick R" => "drum-hitnormal",
                "Ride Bow" => "normal-hitfinish",
                "Snare" => "soft-hitclap",
                _ => panic!("unexpected row {name}"),
            };
            expected.push((time as i64, sound.to_owned(), volume));
            expected.sort();
        }
        assert!((nearest_on_row(&h, idx, time).unwrap() - time).abs() < 0.51, "{line}");
    }
    assert_eq!(snapshot(&h), expected);
    h.state_mut().app.command("undo");
    h.run_steps(3);
    assert_eq!(snapshot(&h).len(), 64);
    h.state_mut().app.command("redo");
    h.run_steps(3);
    assert_eq!(snapshot(&h), expected);
    let kit = |h: &H| {
        let n = h.state();
        let rows: Vec<_> = n.drums.active_map(&n.app).unwrap().rows.iter().map(|r| (r.id.clone(), r.name.clone(), r.midi_note)).collect();
        let mut clips = std::collections::BTreeMap::new();
        for lane in n.scene.as_ref().unwrap().lanes.iter().filter(|l| l.hit_count > 0) {
            let sound = dawsu_application::presentation::lane_by_key(&n.app, &lane.key).unwrap();
            let clip = n.app.lane_clip(&sound).unwrap();
            assert!(clip.samples.iter().any(|v| v.abs() > 0.001));
            let pcm: Vec<_> = clip.samples.iter().flat_map(|x| x.to_le_bytes()).collect();
            clips.insert(lane.name.clone(), (clip.channels, clip.sample_rate, dawsu_foundation::digest::sha256_hex(&pcm)));
        }
        assert_eq!(clips.len(), 3);
        (rows, clips)
    };
    let before = kit(&h);
    let mut saved = None;
    for _ in 0..2 {
        h.state_mut().app.command("save");
        super::settle_jobs(&mut h, "save");
        assert!(h.state().app.error().is_none(), "{:?}", h.state().app.error());
        assert!(!h.state().app.has_dirty_beatmap());
        assert_eq!(snapshot(&h), expected);
        assert_eq!(kit(&h), before);
        let bytes = std::fs::read(&map).unwrap();
        assert_eq!(saved.get_or_insert_with(|| bytes.clone()), &bytes);
    }
    let input = PathBuf::from(std::env::var_os("DAWSU_TRIAL").unwrap());
    let sibling = map.with_file_name("Far From All.osu");
    if sibling.exists() {
        let switch = Scratch::new("hs-switch");
        let scarlet = copy_mapset(&switch, &input.join("switch")).unwrap();
        for _ in 0..3 {
            for other in [&sibling, &scarlet] {
                open_copied_map(&mut h, other.clone());
                super::settle_jobs(&mut h, "away");
                assert_ne!(snapshot(&h), expected);
                open_copied_map(&mut h, map.clone());
                super::settle_jobs(&mut h, "return");
                assert_eq!(snapshot(&h), expected);
                assert_eq!(kit(&h), before);
            }
        }
    }
    drop(h);
    let mut cold = build_timed_harness(&scratch);
    open_copied_map(&mut cold, map);
    super::settle_jobs(&mut cold, "cold");
    assert_eq!(snapshot(&cold), expected);
    assert_eq!(kit(&cold), before);
}

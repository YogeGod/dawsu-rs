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

use super::{DEFAULT_SIZE, open_copied_map};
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
        .with_size(DEFAULT_SIZE)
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
        let over = v.iter().filter(|d| d.as_secs_f64() > 1.0 / 60.0).count();
        eprintln!(
            "perf_hit_edits [{label:>8}] frames={:>4} p50={:>6.2}ms p95={:>6.2}ms max={:>6.2}ms over16ms={over}",
            v.len(),
            pct(0.5).as_secs_f64() * 1e3,
            pct(0.95).as_secs_f64() * 1e3,
            v.last().unwrap().as_secs_f64() * 1e3,
        );
        let total_of = |n: &str| spans.iter().find(|s| s.0 == n).map_or(Duration::ZERO, |s| s.1);
        let top: Duration = ["app.poll", "drums.sync", "scene.rebuild", "strip.matched", "show_editor"].iter().map(|n| total_of(n)).sum();
        let unaccounted = total_of("draw_ui").saturating_sub(top);
        eprintln!("    {:<26} avg/frame={:>6.3}ms", "(draw_ui unaccounted)", unaccounted.as_secs_f64() * 1e3 / frames);
        for (name, total, max, count) in spans.iter().take(26) {
            eprintln!(
                "    {name:<26} avg/frame={:>6.3}ms max={:>6.2}ms calls={count}",
                total.as_secs_f64() * 1e3 / frames,
                max.as_secs_f64() * 1e3
            );
        }
    }
}

#[test]
#[ignore = "benchmark: run by hand in a release build before and after a perf change"]
fn perf_hit_edits_showcase() {
    let src = map_dir();
    if !src.is_dir() {
        eprintln!("perf_hit_edits: skipped, no map folder at {}", src.display());
        return;
    }
    dawsu_application::perf_probe::ENABLED.store(true, Ordering::Relaxed);
    let scratch = Scratch::new("perf-hit-edits");
    let map = copy_mapset(&scratch, &src).expect("copy the showcase mapset");
    let mut h = build_timed_harness(&scratch);
    open_copied_map(&mut h, map);
    h.state_mut().app.reset_fresh_open_for_tests();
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

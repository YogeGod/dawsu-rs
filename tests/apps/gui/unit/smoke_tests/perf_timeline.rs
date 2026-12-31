//! Timeline paint cost (P2-05 S1, FIX-11). `perf_timeline_15_lanes_5min` is an ignored benchmark:
//! run it with `cargo test -p dawsu-native perf_timeline_15_lanes_5min -- --ignored --nocapture`
//! before and after a change and paste its lines in the PR (not gated, owner decision). The shape
//! guard below is the deterministic check every gate runs; each P2-05 slice lowers its bound.

use super::{build_harness, open_copied_map};
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::Harness;
use std::time::{Duration, Instant};

type H = Harness<'static, crate::Native>;

/// A map with circles every `step_ms` for `length_ms`, cycling sample sets, custom indices and
/// additions so the hits spread over about 15 lanes.
fn write_dense_map(scratch: &Scratch, length_ms: u32, step_ms: u32) -> std::path::PathBuf {
    let mapset = scratch.path("mapset");
    std::fs::create_dir_all(&mapset).unwrap();
    let map = mapset.join("dawsu! - Perf (Tests) [Dense].osu");
    let mut osu = String::from(
        "osu file format v14\n\n[General]\nAudioFilename: audio.mp3\nMode: 0\n\n[Metadata]\nTitle:Perf\nArtist:dawsu!\nCreator:Tests\nVersion:Dense\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,70,1,0\n\n[HitObjects]\n",
    );
    let additions = [0, 2, 4, 8, 2 | 8, 4 | 8];
    for (i, t) in (1000..length_ms).step_by(step_ms as usize).enumerate() {
        let set = 1 + (i / 7) % 3; // normal, soft, drum
        let index = (i / 21) % 2; // custom index 0 / 1
        let add = additions[i % additions.len()];
        osu.push_str(&format!("256,192,{t},1,{add},{set}:{set}:{index}:70:\n"));
    }
    std::fs::write(&map, osu).unwrap();
    map
}

fn setup(name: &str, length_ms: u32, step_ms: u32) -> (Scratch, H) {
    let scratch = Scratch::new(name);
    let map = write_dense_map(&scratch, length_ms, step_ms);
    let mut harness = build_harness(&scratch);
    // Measure the default circles. A saved skin can replace each one with several
    // sprites halfway through a frame when its background load finishes.
    harness.state_mut().preview.skin = crate::skin::Skin::argon_for_tests();
    open_copied_map(&mut harness, map);
    harness.state_mut().app.reset_fresh_open_for_tests();
    harness.run_steps(3);
    (scratch, harness)
}

/// Shapes and mesh vertices in the last frame's output.
fn shape_count(h: &H) -> (usize, usize) {
    let shapes = &h.output().shapes;
    let vertices = shapes
        .iter()
        .map(|c| match &c.shape {
            egui::Shape::Mesh(m) => m.vertices.len(),
            _ => 0,
        })
        .sum();
    (shapes.len(), vertices)
}

fn zoom_to(h: &mut H, ms_per_px: f64) {
    let native = h.state_mut();
    native.view.start_ms = 0.0;
    native.view.ms_per_px = ms_per_px;
    h.run_steps(2);
}

/// Upper bound on shapes per frame for the small fixture at fit zoom. P2-05 slices lower it.
const SHAPE_GUARD: usize = 1_850; // S1 baseline 2495; S3 (overview mesh) 1766

#[test]
fn timeline_shape_count_stays_under_the_guard() {
    // Small fixture: 20 s of circles every 50 ms, fitted to the view.
    let (_s, mut h) = setup("perf-shape-guard", 21_000, 50);
    let width = h.state().view.drop_geom.timeline.width().max(1.0);
    zoom_to(&mut h, 21_000.0 / f64::from(width));
    let (shapes, vertices) = shape_count(&h);
    eprintln!("shape guard: {shapes} shapes, {vertices} mesh vertices");
    assert!(shapes <= SHAPE_GUARD, "{shapes} shapes per frame passed the guard of {SHAPE_GUARD}");
}

#[test]
#[ignore = "benchmark: run by hand before and after a perf change (P2-05)"]
fn perf_timeline_15_lanes_5min() {
    let (_s, mut h) = setup("perf-15-lanes-5min", 300_000, 50);
    let lanes = h.state().lanes.rows.len();
    let width = f64::from(h.state().view.drop_geom.timeline.width().max(1.0));
    for (label, ms_per_px) in [("fit", 300_000.0 / width), ("4 ms/px", 4.0), ("0.5 ms/px", 0.5)] {
        zoom_to(&mut h, ms_per_px);
        let (mut steps, mut tess) = (Vec::new(), Vec::new());
        for _ in 0..120 {
            let t = Instant::now();
            h.step();
            steps.push(t.elapsed());
            let shapes = h.output().shapes.clone();
            let ppp = h.ctx.pixels_per_point();
            let t = Instant::now();
            let _ = h.ctx.tessellate(shapes, ppp);
            tess.push(t.elapsed());
        }
        let median = |v: &mut Vec<Duration>| {
            v.sort();
            v[v.len() / 2]
        };
        let (shapes, vertices) = shape_count(&h);
        eprintln!(
            "perf_timeline_15_lanes_5min [{label}] lanes={lanes} step={:.2?} tessellate={:.2?} shapes={shapes} vertices={vertices}",
            median(&mut steps),
            median(&mut tess)
        );
    }
}

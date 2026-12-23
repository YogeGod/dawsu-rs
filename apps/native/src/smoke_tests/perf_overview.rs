//! What the Mapset Overview and the zoom into it cost: 8 difficulties of 5 minutes, each with 10
//! lanes. The size limit runs in every gate. `perf_overview_8_difficulties_5min` is a benchmark to
//! run by hand, with optimization:
//! `cargo test -p dawsu-native --profile testbuild perf_overview_8 -- --ignored --nocapture`

use super::{build_harness_with_size, step_until};
use crate::Native;
use crate::overview_screen::view::View;
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::Harness;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::time::{Duration, Instant};

type H = Harness<'static, Native>;

const WAIT: Duration = Duration::from_secs(120);
const LENGTH_MS: u32 = 300_000;
/// Corners of all meshes in one frame. 170,880 corners took 1.5 ms to build on the owner's PC, so
/// this keeps the marks under 4 ms of a frame's 16.
const MESH_LIMIT: usize = 450_000;

/// The 8 difficulties, a hit every `step_ms` in all of them. Their sounds go round 10 lanes.
fn write_mapset(scratch: &Scratch, step_ms: usize) -> PathBuf {
    let mapset = scratch.path("mapset");
    std::fs::create_dir_all(&mapset).unwrap();
    let mut first = PathBuf::new();
    for name in ["Hitsounds", "Easy", "Normal", "Hard", "Hyper", "Insane", "Extra", "Extreme"] {
        let mut osu = format!(
            "osu file format v14\n\n[General]\nAudioFilename: audio.mp3\nMode: 0\n\n[Metadata]\nTitle:Perf\nArtist:dawsu!\nCreator:Tests\nVersion:{name}\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,70,1,0\n\n[HitObjects]\n"
        );
        // Three sample sets with whistle, finish and clap are 9 lanes, the hitnormal is the tenth.
        for (i, ms) in (1000..LENGTH_MS).step_by(step_ms).enumerate() {
            let (set, add) = (1 + (i / 3) % 3, [2, 4, 8][i % 3]);
            writeln!(osu, "256,192,{ms},1,{add},1:{set}:0:{}:", 40 + (i % 7) * 10).unwrap();
        }
        let path = mapset.join(format!("dawsu! - Perf (Tests) [{name}].osu"));
        std::fs::write(&path, osu).unwrap();
        if first.as_os_str().is_empty() {
            first = path;
        }
    }
    first
}

/// The song list with the mapset unfolded, and motion on.
fn list(scratch: &Scratch, size: egui::Vec2, step_ms: usize) -> (H, PathBuf) {
    let map = write_mapset(scratch, step_ms);
    let mut harness = build_harness_with_size(scratch, size);
    harness.ctx.all_styles_mut(|style| style.animation_time = 0.1);
    harness.state_mut().app.update_preferences(|p| p.recent = vec![map.clone()]);
    step_until(&mut harness, WAIT, |n| n.start.open_rect().is_some() && !n.app.mapset_peeks_in_flight() && !n.app.listed_song().loading);
    harness.run_steps(30);
    (harness, map)
}

/// Corners of all meshes in the last frame.
fn corners(h: &H) -> usize {
    fn of(shape: &egui::Shape) -> usize {
        match shape {
            egui::Shape::Mesh(mesh) => mesh.vertices.len(),
            egui::Shape::Vec(shapes) => shapes.iter().map(of).sum(),
            _ => 0,
        }
    }
    h.output().shapes.iter().map(|clipped| of(&clipped.shape)).sum()
}

fn settle(harness: &mut H) {
    step_until(harness, WAIT, |n| n.zoom.is_none() && n.app.mapset_overview().rows.len() == 8 && !n.app.mapset_overview_in_flight());
    harness.run_steps(3);
}

/// Shows this part of the song on the Overview.
fn show(harness: &mut H, start_ms: f64, span_ms: f64) {
    harness.state_mut().overview.view = View::around(start_ms, start_ms + span_ms, f64::from(LENGTH_MS));
}

fn open(harness: &mut H, map: &std::path::Path) {
    let ctx = harness.ctx.clone();
    harness.state_mut().open_from_list(&ctx, map.to_path_buf());
}

#[test]
fn meshes_stay_under_the_limit_on_a_large_screen() {
    let scratch = Scratch::new("overview-mesh-limit");
    let (mut h, map) = list(&scratch, egui::vec2(2560.0, 1440.0), 125);
    let in_list = corners(&h);
    open(&mut h, &map);
    let mut zooming = 0;
    let end = Instant::now() + WAIT;
    while (h.state().zoom.is_some() || h.state().app.document().is_none()) && Instant::now() < end {
        h.step();
        zooming = zooming.max(corners(&h));
        std::thread::sleep(Duration::from_millis(2));
    }
    settle(&mut h);
    h.run_steps(5);
    let whole = corners(&h);
    // Closer in there are fewer hits, but none of them share a diamond any more.
    let mut close = 0;
    for part in [2.0, 4.0, 10.0] {
        show(&mut h, 0.0, f64::from(LENGTH_MS) / part);
        h.run_steps(2);
        close = close.max(corners(&h));
    }
    eprintln!("mesh corners: list {in_list}, zoom {zooming}, whole song {whole}, closer {close}");
    assert!(whole > 20_000, "{whole}: the marks are not on the screen");
    let most = in_list.max(zooming).max(whole).max(close);
    assert!(most <= MESH_LIMIT, "{most} corners in one frame are more than {MESH_LIMIT}");
}

#[test]
#[ignore = "benchmark: run by hand with optimization before and after a change of the Overview's drawing"]
fn perf_overview_8_difficulties_5min() {
    let scratch = Scratch::new("perf-overview");
    let (mut h, map) = list(&scratch, egui::vec2(1920.0, 1080.0), 125);
    let measure = |h: &mut H, label: &str, frames: usize, each: &mut dyn FnMut(&mut H, usize) -> bool| {
        let mut times = Vec::new();
        for i in 0..frames {
            if !each(h, i) {
                break;
            }
            let t = Instant::now();
            h.step();
            let shapes = h.output().shapes.clone();
            let _ = h.ctx.tessellate(shapes, h.ctx.pixels_per_point());
            times.push((t.elapsed(), i));
        }
        times.sort();
        assert!(!times.is_empty(), "{label}: no frames");
        let slowest: Vec<String> = times.iter().rev().take(3).map(|(took, i)| format!("{took:.2?} (frame {i})")).collect();
        eprintln!(
            "perf_overview [{label}] frames={} middle={:.2?} slowest={} corners={}",
            times.len(),
            times[times.len() / 2].0,
            slowest.join(", "),
            corners(h)
        );
    };
    measure(&mut h, "list", 120, &mut |_, _| true);
    open(&mut h, &map);
    // Also while the map is read by the workers.
    measure(&mut h, "zoom in", 2000, &mut |h, _| h.state().zoom.is_some());
    settle(&mut h);
    measure(&mut h, "overview", 120, &mut |_, _| true);
    measure(&mut h, "overview, moving", 120, &mut |h, i| {
        show(h, i as f64 * 1000.0, 75_000.0);
        true
    });
    let ctx = h.ctx.clone();
    h.state_mut().go_to_songs(&ctx);
    measure(&mut h, "zoom out", 2000, &mut |h, _| h.state().zoom.is_some());
    open(&mut h, &map);
    step_until(&mut h, WAIT, |n| n.zoom.is_none() && n.app.document().is_some() && !n.app.is_busy());
    h.key_press(egui::Key::Enter);
    h.step();
    measure(&mut h, "into the editor", 2000, &mut |h, _| h.state().zoom.is_some());
}

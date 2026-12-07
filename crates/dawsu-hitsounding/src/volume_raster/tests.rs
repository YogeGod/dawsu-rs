use super::*;
use crate::volume_envelope::{CurveKind, VolumePoint};

const RED: &str = "0,500,4,2,0,80,1,0";
const SLIDER_AT_1000: &str = "256,192,1000,2,0,L|356:192,1,100";

fn map_v(version: u32, mode: i32, timing: &[&str], objects: &[&str]) -> OsuFile {
    let raw = format!(
        "osu file format v{version}\r\n\r\n[General]\r\nMode: {mode}\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[TimingPoints]\r\n{}\r\n\r\n[HitObjects]\r\n{}\r\n",
        timing.join("\r\n"),
        objects.join("\r\n")
    );
    OsuFile::read(raw.into_bytes()).file
}

fn map(timing: &[&str], objects: &[&str]) -> OsuFile {
    map_v(14, 0, timing, objects)
}

fn circle(t: f64) -> String {
    format!("256,192,{t},1,0,0:0:0:0:")
}

fn circles(times: &[f64]) -> Vec<String> {
    times.iter().map(|t| circle(*t)).collect()
}

fn refs(v: &[String]) -> Vec<&str> {
    v.iter().map(String::as_str).collect()
}

fn pt(time_ms: i64, volume: u32, curve: CurveKind) -> VolumePoint {
    VolumePoint { time_ms, volume, curve }
}

fn flat(from: i64, to: i64, volume: u32) -> VolumeEnvelope {
    VolumeEnvelope::new(vec![pt(from, volume, CurveKind::Step), pt(to, volume, CurveKind::Step)])
}

fn run(file: &OsuFile, curve: &VolumeEnvelope) -> Raster {
    rasterize(file, curve, &[]).unwrap_or_else(|e| panic!("{e}"))
}

fn objects(file: &OsuFile) -> Vec<ObjectAnswer> {
    match rules::answer(file, &[]) {
        Answer::Objects(o) => o,
        Answer::UnsupportedMode { .. } => panic!("unsupported"),
    }
}

/// (start time, played volume of the object's own samples).
fn played(file: &OsuFile) -> Vec<(f64, i32)> {
    objects(file).iter().map(|o| (o.start_time, o.samples[0].played_volume)).collect()
}

fn played_at(file: &OsuFile, t: f64) -> i32 {
    played(file).into_iter().find(|(s, _)| *s == t).map(|(_, v)| v).expect("object")
}

/// (raw time, volume) of every green line in file order.
fn greens(file: &OsuFile) -> Vec<(f64, i32)> {
    file.timing_points().iter().filter(|t| !t.uninherited()).map(|t| (t.time(), t.volume().unwrap_or(100))).collect()
}

fn added_greens(input: &OsuFile, out: &OsuFile) -> Vec<(f64, i32)> {
    let old: Vec<LineId> = input.timing_points().iter().map(|t| t.line()).collect();
    let mut v: Vec<(f64, i32)> = out.timing_points().iter().filter(|t| !old.contains(&t.line())).map(|t| (t.time(), t.volume().unwrap_or(100))).collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    v
}

fn assert_greens_alone_on_their_ms(file: &OsuFile) {
    let mut seen = std::collections::BTreeSet::new();
    for (t, _) in greens(file) {
        assert!(seen.insert(t.round() as i64), "two green lines on {t}");
    }
}

fn ramp_map() -> OsuFile {
    let times: Vec<f64> = (0..8).map(|k| 1000.0 + 100.0 * f64::from(k)).collect();
    map(&[RED, "1250,-100,4,2,0,80,0,0"], &refs(&circles(&times)))
}

fn ramp() -> VolumeEnvelope {
    VolumeEnvelope::new(vec![pt(1000, 100, CurveKind::Linear), pt(1700, 30, CurveKind::Step)])
}

fn steps() -> VolumeEnvelope {
    VolumeEnvelope::new(vec![pt(900, 40, CurveKind::Step), pt(1300, 90, CurveKind::Step), pt(1600, 20, CurveKind::Step), pt(1800, 20, CurveKind::Step)])
}

#[test]
fn flat_curve_over_one_green_line_edits_that_line_and_adds_none() {
    let file = map(&[RED, "1000,-100,4,2,0,70,0,0"], &refs(&circles(&[1000.0, 1250.0, 1500.0, 1750.0, 2000.0])));
    let r = run(&file, &flat(1000, 2000, 50));
    assert_eq!((r.added, r.edited_lines), (0, 1));
    assert_eq!(greens(&r.file), vec![(1000.0, 50)]);
    assert!(played(&r.file).iter().all(|(_, v)| *v == 50));
}

#[test]
fn rasterize_twice_gives_identical_bytes() {
    for (file, curve) in [(ramp_map(), ramp()), (ramp_map(), steps()), (map(&[RED], &[SLIDER_AT_1000, "256,192,1500,1,0,0:0:0:0:"]), steps())] {
        let once = run(&file, &curve);
        let twice = run(&once.file, &curve);
        assert_eq!(twice.file.to_bytes(), once.file.to_bytes());
        assert_eq!((twice.added, twice.edited_lines), (0, 0));
    }
}

#[test]
fn ramp_over_eight_circles_adds_one_line_per_volume_change_only() {
    let file = map(&[RED], &refs(&circles(&(0..8).map(|k| 1000.0 + 100.0 * f64::from(k)).collect::<Vec<_>>())));
    let r = run(&file, &ramp());
    // 100, 90, ..., 30: eight targets, eight changes against the red line's 80.
    assert_eq!(r.added, 8);
    for (k, (_, v)) in played(&r.file).into_iter().enumerate() {
        assert_eq!(v, 100 - 10 * k as i32);
    }
    // Every line sits on its circle's time.
    let times: Vec<f64> = added_greens(&file, &r.file).iter().map(|g| g.0).collect();
    assert_eq!(times, (0..8).map(|k| 1000.0 + 100.0 * f64::from(k)).collect::<Vec<_>>());
}

#[test]
fn plateau_adds_no_line() {
    let file = map(&[RED, "500,-100,4,2,0,40,0,0"], &refs(&circles(&[1000.0, 1200.0, 1400.0])));
    let r = run(&file, &flat(900, 2000, 40));
    assert_eq!((r.added, r.edited_lines), (0, 0));
    assert_eq!(r.file.to_bytes(), file.to_bytes());
    // A plateau over a red line adds one line, not one per circle.
    let red_only = map(&[RED], &refs(&circles(&[1000.0, 1200.0, 1400.0])));
    assert_eq!(run(&red_only, &flat(900, 2000, 40)).added, 1);
}

#[test]
fn red_line_is_never_written_and_a_green_line_is_added_at_the_first_sound() {
    let file = map(&[RED], &refs(&circles(&[1000.0, 1500.0])));
    let r = run(&file, &flat(0, 2000, 50));
    let red = |f: &OsuFile| f.timing_points().into_iter().find(|t| t.uninherited()).unwrap();
    assert_eq!(red(&r.file), red(&file));
    assert_eq!(added_greens(&file, &r.file), vec![(1000.0, 50)]);
    assert_eq!(played(&r.file), vec![(1000.0, 50), (1500.0, 50)]);
}

#[test]
fn red_line_between_object_time_and_lookup_gets_green_line_on_or_after_it() {
    let file = map(&[RED, "1003,500,4,2,0,80,1,0"], &refs(&circles(&[1000.0])));
    let r = run(&file, &flat(0, 2000, 50));
    assert_eq!(added_greens(&file, &r.file), vec![(1003.0, 50)]);
    assert_eq!(played_at(&r.file, 1000.0), 50);
}

#[test]
fn sounds_three_ms_apart_still_get_their_own_targets() {
    let file = map(&[RED], &refs(&circles(&[1000.0, 1003.0])));
    let curve = VolumeEnvelope::new(vec![pt(1000, 50, CurveKind::Step), pt(1003, 30, CurveKind::Step), pt(1004, 30, CurveKind::Step)]);
    let r = run(&file, &curve);
    // 1003 is not after the first lookup (1005); floor(1005) + 1 = 1006 is.
    assert_eq!(added_greens(&file, &r.file), vec![(1000.0, 50), (1006.0, 30)]);
    assert_eq!(played(&r.file), vec![(1000.0, 50), (1003.0, 30)]);
    assert!(r.too_close.is_empty());
}

#[test]
fn sounds_under_one_ms_apart_take_the_first_sound_s_target_and_report_the_rest() {
    let file = map(&[RED], &refs(&circles(&[500.0, 999.2, 999.9, 1500.0])));
    let curve = VolumeEnvelope::new(vec![pt(500, 50, CurveKind::Step), pt(999, 50, CurveKind::Linear), pt(1000, 10, CurveKind::Step)]);
    let r = run(&file, &curve);
    // 999.2 wants 42 and 999.9 wants 14, but no whole millisecond lies between their lookups:
    // the cluster plays the first sound's 42 (owner decision 2026-12-05, R-RV-PACK1 choice 2).
    assert_eq!(r.too_close, vec![999.9]);
    assert_eq!(played_at(&r.file, 500.0), 50);
    assert_eq!(played_at(&r.file, 999.2), 42);
    assert_eq!(played_at(&r.file, 999.9), 42);
    assert_eq!(played_at(&r.file, 1500.0), 80);
    assert_eq!(run(&r.file, &curve).file.to_bytes(), r.file.to_bytes());
}

#[test]
fn too_close_cluster_plays_the_first_sound_s_target_not_the_old_volume() {
    // The green line at 1005.4 holds millisecond 1005, the only one between the lookups 1004.2
    // and 1005, while the 1000 ms sound still reads the line before it: one cluster.
    let file = map(&[RED, "1005.4,-100,4,2,0,80,0,0"], &refs(&circles(&[999.2, 1000.0])));
    let curve = VolumeEnvelope::new(vec![pt(999, 50, CurveKind::Step), pt(1000, 100, CurveKind::Step), pt(1001, 100, CurveKind::Step)]);
    let r = run(&file, &curve);
    assert_eq!(played_at(&r.file, 999.2), 50);
    assert_eq!(played_at(&r.file, 1000.0), 50);
    assert_eq!(r.too_close, vec![1000.0], "the 1000 ms hit misses its own target");
    assert!(r.before_first_line.is_empty());
    assert_greens_alone_on_their_ms(&r.file);
    assert_eq!(run(&r.file, &curve).file.to_bytes(), r.file.to_bytes());
}

#[test]
fn never_two_green_lines_on_one_millisecond() {
    // A green line at 1000.3 holds millisecond 1000: the red line's own time is taken.
    let file = map(&["0,500,4,2,0,80,1,0", "1000,500,4,2,0,80,1,0", "1000.3,-100,4,2,0,70,0,0"], &refs(&circles(&[995.1, 1500.0])));
    let r = run(&file, &flat(0, 2000, 50));
    assert_greens_alone_on_their_ms(&r.file);
    assert_eq!(r.added, 0);
    assert_eq!(r.too_close, vec![995.1]);
    assert_eq!(played_at(&r.file, 995.1), 80);
    assert_eq!(played_at(&r.file, 1500.0), 50, "the green line is edited");
    for (file, curve) in [(ramp_map(), ramp()), (ramp_map(), steps())] {
        assert_greens_alone_on_their_ms(&run(&file, &curve).file);
    }
}

#[test]
fn fractional_and_pre_v5_times_compare_as_whole_ms() {
    // v4: lazer time is raw + 24. Circles at raw 1000 and 1003 are lazer 1024 and 1027.
    let file = map_v(4, 0, &[RED], &refs(&circles(&[1000.0, 1003.0])));
    let curve = VolumeEnvelope::new(vec![pt(1024, 50, CurveKind::Step), pt(1027, 30, CurveKind::Step), pt(1030, 30, CurveKind::Step)]);
    let r = run(&file, &curve);
    assert_eq!(added_greens(&file, &r.file), vec![(1000.0, 50), (1006.0, 30)]);
    assert_eq!(run(&r.file, &curve).file.to_bytes(), r.file.to_bytes());
    // A fractional object time writes a whole millisecond.
    let fractional = map(&[RED], &refs(&circles(&[1500.4])));
    let r = run(&fractional, &flat(1000, 2000, 50));
    assert_eq!(added_greens(&fractional, &r.file), vec![(1500.0, 50)]);
    assert!(String::from_utf8(r.file.to_bytes()).unwrap().contains("\r\n1500,-100,"));
}

#[test]
fn five_percent_slider_tail_mute_is_unchanged() {
    let file = map(&[RED, "1350,-100,4,2,0,5,0,0", "1400,-100,4,2,0,80,0,0"], &[SLIDER_AT_1000, "256,192,1500,1,0,0:0:0:0:"]);
    let r = run(&file, &flat(900, 2000, 50));
    assert_eq!(r.frozen, 1);
    assert!(greens(&r.file).contains(&(1350.0, 5)));
    let slider = objects(&r.file).into_iter().find(|o| o.kind == Kind::Slider).unwrap();
    assert_eq!(slider.slider.as_ref().unwrap().tail_samples[0].played_volume, 5);
    assert_eq!(slider.samples[0].played_volume, 50, "the body follows the curve");
    assert_eq!(played_at(&r.file, 1500.0), 50);
}

#[test]
fn three_percent_mapper_line_is_unchanged() {
    let file = map(&[RED, "1000,-100,4,2,0,3,0,0"], &refs(&circles(&[1000.0, 1200.0])));
    let r = run(&file, &flat(900, 2000, 50));
    assert_eq!((r.added, r.edited_lines, r.frozen), (0, 0, 2));
    assert_eq!(r.file.to_bytes(), file.to_bytes());
}

#[test]
fn curve_point_under_6_is_written_as_6() {
    let file = map(&[RED], &refs(&circles(&[1000.0, 1200.0])));
    let raw_two = VolumeEnvelope { points: vec![pt(900, 2, CurveKind::Step), pt(2000, 2, CurveKind::Step)] };
    for curve in [raw_two, flat(900, 2000, 5), flat(900, 2000, 0)] {
        let r = run(&file, &curve);
        assert_eq!(added_greens(&file, &r.file), vec![(1000.0, 6)]);
        assert!(played(&r.file).iter().all(|(_, v)| *v == 6));
    }
}

#[test]
fn curve_never_writes_a_line_at_or_below_the_frozen_threshold() {
    let times: Vec<f64> = (0..20).map(|k| 1000.0 + 50.0 * f64::from(k)).collect();
    let file = map(&[RED, "1400,-100,4,2,0,90,0,0"], &refs(&circles(&times)));
    let curve = VolumeEnvelope { points: vec![pt(1000, 12, CurveKind::Linear), pt(1500, 0, CurveKind::Linear), pt(2000, 9, CurveKind::Step)] };
    let r = run(&file, &curve);
    assert!(r.added > 0);
    assert!(greens(&r.file).iter().all(|(_, v)| *v >= 6), "{:?}", greens(&r.file));
}

#[test]
fn curve_lowered_to_6_then_raised_rewrites_those_sounds() {
    let file = map(&[RED, "1250,-100,4,2,0,80,0,0"], &refs(&circles(&[1000.0, 1200.0, 1400.0])));
    let low = run(&file, &flat(900, 2000, 5));
    assert!(played(&low.file).iter().all(|(_, v)| *v == 6));
    assert_eq!(low.frozen, 0);
    let high = run(&low.file, &flat(900, 2000, 70));
    assert_eq!(high.frozen, 0);
    assert!(played(&high.file).iter().all(|(_, v)| *v == 70));
    assert_eq!(high.added, 0, "the lines of the first write carry the second");
}

#[test]
fn sounds_before_first_red_line_are_reported_not_lined() {
    let file = map(&["1000,500,4,2,0,80,1,0"], &refs(&circles(&[500.0, 700.0, 1500.0])));
    let curve = VolumeEnvelope::new(vec![pt(400, 30, CurveKind::Linear), pt(1600, 90, CurveKind::Step)]);
    let r = run(&file, &curve);
    assert_eq!(r.before_first_line, vec![500.0, 700.0]);
    assert_eq!(played(&r.file), vec![(500.0, 80), (700.0, 80), (1500.0, 85)]);
    assert_eq!(added_greens(&file, &r.file), vec![(1500.0, 85)]);
}

#[test]
fn never_inserts_a_green_line_before_the_first_red_line() {
    // A mapper's green line before the first red line: sounds there differ, nothing is added there.
    let file = map(&["200,-100,4,2,0,70,0,0", "1000,500,4,2,0,80,1,0"], &refs(&circles(&[300.0, 400.0, 1500.0])));
    let curve = VolumeEnvelope::new(vec![pt(300, 40, CurveKind::Step), pt(400, 60, CurveKind::Step), pt(1600, 60, CurveKind::Step)]);
    let r = run(&file, &curve);
    assert!(added_greens(&file, &r.file).iter().all(|(t, _)| *t >= 1000.0), "{:?}", added_greens(&file, &r.file));
    assert_eq!(r.before_first_line, vec![300.0, 400.0]);
    assert_eq!(played(&r.file), vec![(300.0, 70), (400.0, 70), (1500.0, 60)]);
    // No timing line at all: nothing is written.
    let none = map(&[], &refs(&circles(&[500.0])));
    let r = run(&none, &flat(0, 1000, 50));
    assert_eq!((r.added, r.before_first_line.clone()), (0, vec![500.0]));
    assert_eq!(r.file.to_bytes(), none.to_bytes());
}

#[test]
fn pre_first_line_sounds_keep_volume_when_first_line_cannot_carry_them() {
    let file = map(&["1000,500,4,2,0,80,1,0"], &refs(&circles(&[500.0, 700.0, 1500.0])));
    let curve = VolumeEnvelope::new(vec![pt(500, 40, CurveKind::Step), pt(700, 60, CurveKind::Step), pt(1500, 50, CurveKind::Step)]);
    let r = run(&file, &curve);
    assert_eq!(r.before_first_line, vec![500.0, 700.0]);
    assert_eq!(played(&r.file), vec![(500.0, 80), (700.0, 80), (1500.0, 50)]);
    assert_eq!(added_greens(&file, &r.file), vec![(1500.0, 50)]);
    assert!(!greens(&r.file).iter().any(|(t, _)| *t == 1000.0), "nothing on the first line's time");
}

#[test]
fn first_line_is_left_when_pre_first_sounds_share_a_target_the_run_does_not() {
    // Plan § 8.1 M2 (2)-(4): the pre-first-line sounds agree on 40, the run after the first line wants 60.
    let curve = VolumeEnvelope::new(vec![pt(400, 40, CurveKind::Step), pt(1200, 60, CurveKind::Step), pt(1600, 60, CurveKind::Step)]);
    let objs = circles(&[500.0, 700.0, 1500.0]);
    let pair = map(&["1000,500,4,2,0,80,1,0", "1000,-100,4,2,0,70,0,0"], &refs(&objs));
    let r = run(&pair, &curve);
    assert_eq!(r.edited_lines, 0, "the first green line is left");
    assert_eq!(r.before_first_line, vec![500.0, 700.0]);
    assert_eq!(played(&r.file), vec![(500.0, 70), (700.0, 70), (1500.0, 60)]);
    assert_eq!(greens(&r.file), vec![(1000.0, 70), (1500.0, 60)]);
    // A red first line gets nothing on its own millisecond either.
    let red = map(&["1000,500,4,2,0,80,1,0"], &refs(&objs));
    let r = run(&red, &curve);
    assert_eq!(r.before_first_line, vec![500.0, 700.0]);
    assert_eq!(played(&r.file), vec![(500.0, 80), (700.0, 80), (1500.0, 60)]);
    assert_eq!(added_greens(&red, &r.file), vec![(1500.0, 60)]);
    assert_eq!(rasterize(&r.file, &curve, &[]).expect("again").file.to_bytes(), r.file.to_bytes());
}

#[test]
fn a_mapper_green_line_after_the_first_line_does_not_hide_the_next_sound_s_target() {
    // Pins the plan § 8.1 M2 divergence: the first (red) line's segment holds only the early
    // sounds, a mapper's green line at 1200 starts the next segment, and the next sound (1500)
    // wants 60. `next_after_first` still compares the early sounds' 40 with that 60, so the first
    // line is left and the early sounds keep its 80 and are reported, as on a second pass.
    let curve = VolumeEnvelope::new(vec![pt(400, 40, CurveKind::Step), pt(1400, 60, CurveKind::Step), pt(1600, 60, CurveKind::Step)]);
    let file = map(&["1000,500,4,2,0,80,1,0", "1200,-100,4,2,0,70,0,0"], &refs(&circles(&[500.0, 700.0, 1500.0])));
    let r = run(&file, &curve);
    assert_eq!(r.before_first_line, vec![500.0, 700.0]);
    assert_eq!(played(&r.file), vec![(500.0, 80), (700.0, 80), (1500.0, 60)]);
    assert_eq!(greens(&r.file), vec![(1200.0, 60)], "the mapper's line is edited, none is added");
    assert_eq!(rasterize(&r.file, &curve, &[]).expect("again").file.to_bytes(), r.file.to_bytes(), "a second pass converges");
}

#[test]
fn first_line_is_edited_when_pre_first_sounds_share_the_target() {
    let objs = circles(&[500.0, 700.0, 1500.0]);
    let pair = map(&["1000,500,4,2,0,80,1,0", "1000,-100,4,2,0,70,0,0"], &refs(&objs));
    let r = run(&pair, &flat(0, 2000, 50));
    assert_eq!((r.added, r.edited_lines), (0, 1));
    assert_eq!(greens(&r.file), vec![(1000.0, 50)]);
    assert!(played(&r.file).iter().all(|(_, v)| *v == 50));
    // A red first line gets a green line on its own millisecond, which reaches the sounds before it.
    let red = map(&["1000,500,4,2,0,80,1,0"], &refs(&objs));
    let r = run(&red, &flat(0, 2000, 50));
    assert_eq!(added_greens(&red, &r.file), vec![(1000.0, 50)]);
    assert!(played(&r.file).iter().all(|(_, v)| *v == 50));
    assert!(r.before_first_line.is_empty());
}

#[test]
fn slider_head_and_body_get_one_line() {
    let file = map(&[RED], &[SLIDER_AT_1000]);
    let r = run(&file, &flat(900, 2000, 50));
    assert_eq!(added_greens(&file, &r.file), vec![(1000.0, 50)]);
    let o = &objects(&r.file)[0];
    let s = o.slider.as_ref().unwrap();
    assert_eq!(s.parts[0].samples[0].played_volume, 50);
    assert_eq!(o.samples[0].played_volume, 50);
    assert_eq!(s.sliding_samples[0].played_volume, 50);
}

#[test]
fn head_body_split_by_mapper_line_reports_too_close() {
    // Head lookup 1005 reads the red line, body lookup 1006 reads the green line at 1005.5.
    let file = map(&[RED, "1005.5,-100,4,2,0,70,0,0"], &[SLIDER_AT_1000]);
    let r = run(&file, &flat(900, 2000, 50));
    assert_eq!(r.too_close, vec![1000.0]);
    let o = &objects(&r.file)[0];
    assert_eq!(o.slider.as_ref().unwrap().parts[0].samples[0].played_volume, 80);
    assert_eq!(o.samples[0].played_volume, 70);
    assert_eq!(o.slider.as_ref().unwrap().tail_samples[0].played_volume, 50, "the tail still gets its target");
}

#[test]
fn slider_repeat_and_tail_get_their_own_target() {
    let file = map(&[RED], &["256,192,1000,2,0,L|356:192,2,100"]);
    let curve =
        VolumeEnvelope::new(vec![pt(1000, 90, CurveKind::Step), pt(1300, 60, CurveKind::Step), pt(1600, 30, CurveKind::Step), pt(1800, 30, CurveKind::Step)]);
    let r = run(&file, &curve);
    let o = &objects(&r.file)[0];
    let s = o.slider.as_ref().unwrap();
    assert_eq!(s.parts.iter().find(|p| p.kind == PartKind::Head).unwrap().samples[0].played_volume, 90);
    assert_eq!(s.parts.iter().find(|p| p.kind == PartKind::Repeat).unwrap().samples[0].played_volume, 60);
    assert_eq!(s.tail_samples[0].played_volume, 30);
    assert_eq!(o.samples[0].played_volume, 90);
    assert_eq!(r.added, 3);
}

#[test]
fn spinner_end_is_covered() {
    let file = map(&[RED], &["256,192,1000,8,0,2000,0:0:0:0:"]);
    let curve = VolumeEnvelope::new(vec![pt(900, 50, CurveKind::Step), pt(1900, 30, CurveKind::Step), pt(2100, 30, CurveKind::Step)]);
    let r = run(&file, &curve);
    assert_eq!(added_greens(&file, &r.file), vec![(2000.0, 30)]);
    assert_eq!(objects(&r.file)[0].samples[0].played_volume, 30);
}

#[test]
fn tick_volume_changes_do_not_fail_the_self_check() {
    // A long slider (ticks every 140 px) with a circle inside it at another volume.
    let file = map(&[RED], &["256,192,1000,2,0,L|556:192,1,300", "256,192,1200,1,0,0:0:0:0:"]);
    let curve = VolumeEnvelope::new(vec![pt(1000, 90, CurveKind::Step), pt(1100, 40, CurveKind::Step), pt(3000, 40, CurveKind::Step)]);
    let r = run(&file, &curve);
    let ticks = |f: &OsuFile| -> Vec<i32> {
        objects(f)[0].slider.as_ref().unwrap().parts.iter().filter(|p| p.kind == PartKind::Tick).map(|p| p.samples[0].played_volume).collect()
    };
    // Ticks take the body's samples (lazer), so they change with it: 80 before, 90 after.
    assert!(!ticks(&file).is_empty() && ticks(&file).iter().all(|v| *v == 80), "{:?}", ticks(&file));
    assert!(ticks(&r.file).iter().all(|v| *v == 90), "{:?}", ticks(&r.file));
    let o = &objects(&r.file)[0];
    assert_eq!(played_at(&r.file, 1200.0), 40);
    assert_eq!(o.samples[0].played_volume, 90);
}

#[test]
fn sound_after_the_span_gets_its_old_volume_back() {
    let file = map(&[RED], &refs(&circles(&[1000.0, 1500.0, 2500.0])));
    let r = run(&file, &flat(900, 2000, 50));
    assert_eq!(played(&r.file), vec![(1000.0, 50), (1500.0, 50), (2500.0, 80)]);
    assert_eq!(added_greens(&file, &r.file), vec![(1000.0, 50), (2500.0, 80)]);
}

#[test]
fn inserted_line_copies_sample_set_index_velocity_meter_and_kiai() {
    let file = map(&["0,500,3,2,4,80,1,0", "500,-50,3,3,7,80,0,1"], &refs(&circles(&[1000.0, 1500.0])));
    let curve = VolumeEnvelope::new(vec![pt(1000, 80, CurveKind::Step), pt(1500, 40, CurveKind::Step)]);
    let r = run(&file, &curve);
    let old: Vec<LineId> = file.timing_points().iter().map(|t| t.line()).collect();
    let added: Vec<_> = r.file.timing_points().into_iter().filter(|t| !old.contains(&t.line())).collect();
    assert_eq!(added.len(), 1);
    let a = &added[0];
    assert_eq!(
        (a.time(), a.beat_length(), a.meter(), a.sample_set(), a.sample_index(), a.volume(), a.uninherited(), a.effects()),
        (1500.0, -50.0, Some(3), Some(3), Some(7), Some(40), false, Some(1))
    );
}

#[test]
fn inserted_lines_never_repeat_the_volume_in_force() {
    for (file, curve) in [(ramp_map(), ramp()), (ramp_map(), steps()), (map(&[RED], &refs(&circles(&[1000.0, 1500.0, 2500.0]))), flat(900, 2000, 50))] {
        let r = run(&file, &curve);
        let old: Vec<LineId> = file.timing_points().iter().map(|t| t.line()).collect();
        let mut lines = r.file.timing_points();
        lines.sort_by(|a, b| a.time().total_cmp(&b.time()).then_with(|| b.uninherited().cmp(&a.uninherited())));
        for k in 1..lines.len() {
            if !old.contains(&lines[k].line()) {
                assert_ne!(lines[k].volume(), lines[k - 1].volume(), "line at {} repeats the volume in force", lines[k].time());
            }
        }
    }
}

#[test]
fn alternating_curves_line_count_is_pinned() {
    for (a, b) in [(ramp(), steps()), (steps(), flat(900, 2000, 50)), (flat(1100, 1500, 20), ramp())] {
        let file = ramp_map();
        let ab = run(&run(&file, &a).file, &b).file;
        let abab = run(&run(&ab, &a).file, &b).file;
        assert_eq!(greens(&abab).len(), greens(&ab).len());
        assert_eq!(abab.to_bytes(), ab.to_bytes());
    }
}

#[test]
fn untouched_lines_stay_byte_identical() {
    let file = ramp_map();
    let r = run(&file, &steps());
    let input = String::from_utf8(file.to_bytes()).unwrap();
    let output = String::from_utf8(r.file.to_bytes()).unwrap();
    let out_lines: Vec<&str> = output.split("\r\n").collect();
    // Every input line is in the output, in order, except the edited lines.
    let (mut at, mut missing) = (0, 0);
    for line in input.split("\r\n") {
        match out_lines[at..].iter().position(|l| *l == line) {
            Some(p) => at += p + 1,
            None => missing += 1,
        }
    }
    assert_eq!(missing, r.edited_lines);
    assert_eq!(out_lines.len(), input.split("\r\n").count() + r.added);
}

#[test]
fn object_count_times_and_samples_are_unchanged() {
    let file = map(
        &[RED, "1250,-100,4,2,0,80,0,0"],
        &["256,192,1000,2,2,L|356:192,2,100,2|0|8,1:2|2:0|0:0,0:0:0:0:", "256,192,1900,1,4,2:3:1:0:", "256,192,2100,8,0,2600,0:0:0:0:"],
    );
    let r = run(&file, &steps());
    assert!(r.added + r.edited_lines > 0);
    assert_eq!(format!("{:?}", r.file.hit_objects()), format!("{:?}", file.hit_objects()));
    assert_eq!(masked(&objects(&r.file)), masked(&objects(&file)));
}

#[test]
fn own_volume_objects_outside_the_span_are_left_and_counted() {
    // S1a pinned every own-volume object as left; S1b writes those inside the span (tests below),
    // so this keeps only the out-of-span case.
    let file = map(&[RED], &["256,192,1000,1,0,0:0:0:40:", "256,192,1500,8,0,1800,0:0:0:30:", "256,192,1900,1,0,0:0:0:0:"]);
    let r = run(&file, &flat(1900, 2000, 50));
    assert_eq!(r.own_volume, 2);
    assert_eq!(r.edited_objects, 0);
    assert_eq!(format!("{:?}", r.file.hit_objects()), format!("{:?}", file.hit_objects()));
    let v: Vec<i32> = objects(&r.file).iter().map(|o| o.samples[0].played_volume).collect();
    assert_eq!(v, vec![40, 30, 50]);
}

fn text(file: &OsuFile) -> String {
    String::from_utf8(file.to_bytes()).expect("utf-8")
}

fn head_played(file: &OsuFile, t: f64) -> i32 {
    let o = objects(file).into_iter().find(|o| o.start_time == t).expect("object");
    o.slider.expect("slider").parts.iter().find(|p| p.kind == PartKind::Head).expect("head").samples[0].played_volume
}

#[test]
fn own_volume_circle_gets_its_field_set_and_no_line() {
    let file = map(&[RED], &["256,192,1000,1,0,0:0:0:40:", "256,192,1500,1,2,1:2:3:70:"]);
    let r = run(&file, &flat(900, 2000, 50));
    assert_eq!((r.added, r.edited_lines, r.edited_objects, r.own_volume), (0, 0, 2, 2));
    assert_eq!(r.file.timing_points(), file.timing_points());
    let t = text(&r.file);
    assert!(t.contains("256,192,1000,1,0,0:0:0:50:\r\n"), "{t}");
    assert!(t.contains("256,192,1500,1,2,1:2:3:50:\r\n"), "{t}");
    assert_eq!((played_at(&r.file, 1000.0), played_at(&r.file, 1500.0)), (50, 50));
    assert!(objects(&r.file)[1].samples.iter().all(|s| s.played_volume == 50));
}

#[test]
fn own_volume_spinner_gets_field_6_set() {
    let file = map(&[RED], &["256,192,1000,8,0,1600,0:0:0:40:"]);
    let r = run(&file, &flat(900, 2000, 70));
    assert_eq!((r.added, r.edited_lines, r.edited_objects), (0, 0, 1));
    assert!(text(&r.file).contains("256,192,1000,8,0,1600,0:0:0:70:\r\n"));
    assert_eq!(played_at(&r.file, 1000.0), 70);
}

#[test]
fn own_volume_outside_span_is_left() {
    let file = map(&[RED], &["256,192,1000,1,0,0:0:0:40:", "256,192,3000,1,0,0:0:0:40:", "256,192,3500,8,0,3800,0:0:0:30:"]);
    let r = run(&file, &flat(900, 2000, 60));
    assert_eq!((r.added, r.edited_lines, r.edited_objects, r.own_volume), (0, 0, 1, 3));
    let t = text(&r.file);
    assert!(t.contains("256,192,1000,1,0,0:0:0:60:\r\n"));
    assert!(t.contains("256,192,3000,1,0,0:0:0:40:\r\n"));
    assert!(t.contains("256,192,3500,8,0,3800,0:0:0:30:\r\n"));
    assert_eq!(played(&r.file).iter().map(|p| p.1).collect::<Vec<_>>(), vec![60, 40, 30]);
}

#[test]
fn own_volume_three_percent_is_frozen() {
    let file = map(&[RED], &["256,192,1000,1,0,0:0:0:3:", "256,192,1500,8,0,1800,0:0:0:5:"]);
    let r = run(&file, &flat(900, 2000, 60));
    assert_eq!((r.added, r.edited_lines, r.edited_objects, r.own_volume), (0, 0, 0, 0));
    assert_eq!(r.frozen, 2);
    assert_eq!(r.frozen_objects, vec![1000.0, 1800.0]);
    assert_eq!(r.file.to_bytes(), file.to_bytes());
    assert_eq!(played(&r.file).iter().map(|p| p.1).collect::<Vec<_>>(), vec![5, 5]);
}

#[test]
fn hold_object_is_frozen_and_reported() {
    // One hold with its own volume, one that reads the line; a circle between them wants 50.
    let holds = ["256,192,1000,128,0,1400:0:0:0:40:", "256,192,2000,128,0,2400:0:0:0:0:"];
    let file = map(&[RED], &[holds[0], "256,192,1700,1,0,0:0:0:0:", holds[1]]);
    let r = run(&file, &flat(900, 3000, 50));
    assert_eq!((r.edited_objects, r.own_volume), (0, 0));
    assert_eq!(r.frozen, 2);
    assert_eq!(r.frozen_objects, vec![1400.0, 2400.0]);
    let t = text(&r.file);
    assert!(holds.iter().all(|h| t.contains(&format!("{h}\r\n"))), "{t}");
    assert_eq!(played(&r.file).iter().map(|p| p.1).collect::<Vec<_>>(), vec![40, 50, 80]);
    assert_greens_alone_on_their_ms(&r.file);
}

#[test]
fn slider_own_hit_sample_volume_is_ignored_and_head_reads_the_line() {
    let file = map(&[RED], &["256,192,1000,2,0,L|356:192,1,100,0|0,0:0|0:0,0:0:0:40:"]);
    let r = run(&file, &flat(900, 2000, 50));
    assert_eq!((r.edited_objects, r.own_volume, r.frozen), (0, 0, 0));
    assert_eq!(r.added + r.edited_lines, 1);
    assert_eq!(format!("{:?}", r.file.hit_objects()), format!("{:?}", file.hit_objects()));
    assert_eq!((head_played(&r.file, 1000.0), played_at(&r.file, 1000.0)), (50, 50));
}

#[test]
fn node_entry_with_own_volume_is_frozen_and_reported() {
    let file = map(&[RED], &["256,192,1000,2,0,L|356:192,1,100,0|0,0:0|0:0:0:30,0:0:0:0:"]);
    let r = run(&file, &flat(900, 3000, 50));
    assert_eq!(r.frozen, 1);
    assert_eq!(r.frozen_objects.len(), 1);
    assert_eq!(r.edited_objects, 0);
    assert_eq!(format!("{:?}", r.file.hit_objects()), format!("{:?}", file.hit_objects()));
    assert_eq!(head_played(&r.file, 1000.0), 50);
    let tail = objects(&r.file)[0].slider.clone().expect("slider").tail_samples;
    assert_eq!(tail[0].played_volume, 30);
}

#[test]
fn own_volume_rasterize_twice_gives_identical_bytes() {
    let file = map(
        &[RED, "1250,-100,4,2,0,80,0,0"],
        &[
            "256,192,1000,1,0,0:0:0:45:",
            "256,192,1100,1,0,0:0:0:0:",
            "256,192,1200,8,0,1400,0:0:0:60:",
            "256,192,1500,1,0,0:0:0:3:",
            "256,192,1600,1,2,0:0:0:0:",
            "256,192,1700,1,0,0:0:0:25:",
        ],
    );
    for curve in [ramp(), steps()] {
        let once = run(&file, &curve);
        assert!(once.edited_objects > 0);
        let twice = run(&once.file, &curve);
        assert_eq!(twice.file.to_bytes(), once.file.to_bytes());
        assert_eq!((twice.added, twice.edited_lines, twice.edited_objects), (0, 0, 0));
    }
}

#[test]
fn sound_with_no_samples_is_dont_care() {
    let file = map(&[RED], &["256,192,1000,1,0,0:0:0:40:", "256,192,1500,1,0,0:0:0:0:", "256,192,2000,8,0,2300,0:0:0:3:"]);
    let mut answer = objects(&file);
    for o in &mut answer {
        o.samples.clear();
    }
    assert!(sounds(&file, &answer).iter().all(|s| s.class == Class::DontCare && s.played.is_empty()));
    let full = sounds(&file, &objects(&file));
    assert_eq!(full.iter().map(|s| s.class).collect::<Vec<_>>(), vec![Class::OwnVolume, Class::Line, Class::OwnFrozen]);
}

#[test]
fn taiko_file_is_refused() {
    let file = map_v(14, 1, &[RED], &refs(&circles(&[1000.0])));
    assert_eq!(rasterize(&file, &flat(0, 2000, 50), &[]).unwrap_err(), RasterError::UnsupportedMode { mode: 1 });
}

#[test]
fn empty_curve_changes_nothing() {
    for file in [ramp_map(), map(&[RED, "1350,-100,4,2,0,5,0,0"], &[SLIDER_AT_1000])] {
        let r = run(&file, &VolumeEnvelope::default());
        assert_eq!((r.added, r.edited_lines), (0, 0));
        assert_eq!(r.file.to_bytes(), file.to_bytes());
    }
}

#[test]
fn volume_raster_reads_no_audio() {
    // A tripwire, not the enforcement (plan § 8 note m11): the self-check's post-conditions are.
    // `decompile` is allowed beside the listed modules: `verify_envelope_preserved` takes its output.
    let allowed = [
        "crate::rules",
        "crate::volume_envelope",
        "crate::green_line_text",
        "crate::lazer::control_points",
        "crate::verify",
        "crate::decompile",
        "dawsu_osu_format",
        "std::",
        "super::",
    ];
    for (name, src) in
        [("volume_raster.rs", include_str!("../volume_raster.rs")), ("place.rs", include_str!("place.rs")), ("own_volume.rs", include_str!("own_volume.rs"))]
    {
        for line in src.lines().map(str::trim).filter(|l| l.starts_with("use ")) {
            let path = line.trim_start_matches("use ");
            assert!(allowed.iter().any(|a| path.starts_with(a)), "{name}: {line}");
        }
    }
}

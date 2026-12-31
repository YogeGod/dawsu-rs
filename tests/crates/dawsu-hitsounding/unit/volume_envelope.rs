use super::*;
use crate::test_hits::pt;

#[test]
fn empty_envelope_leaves_volume_and_file_unchanged() {
    let env = VolumeEnvelope::default();
    assert_eq!(env.at(500.0), 100.0);
    assert_eq!(env.scale(70, 500.0), 70);
    let raw = "osu file format v14\n\n[General]\nMode: 0\n\n[TimingPoints]\n0,500,4,2,0,80,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";
    let file = OsuFile::read(raw.as_bytes().to_vec()).file;
    let (out, changed) = apply_envelope_to_osu(&file, &env);
    assert_eq!(changed, 0);
    assert_eq!(out.to_bytes(), file.to_bytes());
}

#[test]
fn linear_ramp_and_step_hold_evaluate_and_clamp_correctly() {
    let env = VolumeEnvelope::new(vec![pt(1000, 100, CurveKind::Linear), pt(2000, 60, CurveKind::Step), pt(3000, 80, CurveKind::Linear)]);
    assert_eq!(env.at(0.0), 100.0);
    assert!((env.at(1500.0) - 80.0).abs() < 1e-6);
    assert_eq!(env.at(2500.0), 60.0);
    assert_eq!(env.at(4000.0), 80.0);
    assert_eq!(env.scale(50, 1500.0), 40);
    assert_eq!(env.scale(1, 2500.0), 5, "clamped to 5% floor");
}

#[test]
fn upsert_toggle_and_remove_maintain_sorted_order() {
    let mut env = VolumeEnvelope::default();
    env.upsert(pt(2000, 50, CurveKind::Linear));
    env.upsert(pt(1000, 90, CurveKind::Step));
    assert_eq!(env.points.len(), 2);
    assert_eq!(env.points[0].time_ms, 1000);
    assert_eq!(env.toggle_curve_at(1000), Some(CurveKind::Linear));
    assert_eq!(env.points[0].curve, CurveKind::Linear);
    assert!(env.remove_at(2000));
    assert_eq!(env.points.len(), 1);
}

#[test]
fn level_at_is_none_outside_the_span() {
    assert_eq!(VolumeEnvelope::default().level_at(0.0), None);
    assert_eq!(VolumeEnvelope::default().level_at(1000.0), None);
    let env = VolumeEnvelope::new(vec![pt(1000, 80, CurveKind::Linear), pt(2000, 40, CurveKind::Step)]);
    assert_eq!(env.level_at(999.0), None);
    assert_eq!(env.level_at(999.999), None);
    assert_eq!(env.level_at(2000.001), None);
    assert_eq!(env.level_at(5000.0), None);
    assert_eq!(env.level_at(f64::NAN), None);
    let single = VolumeEnvelope::new(vec![pt(1500, 70, CurveKind::Step)]);
    assert_eq!(single.level_at(1499.0), None);
    assert_eq!(single.level_at(1500.0), Some(70.0));
    assert_eq!(single.level_at(1501.0), None);
}

#[test]
fn level_at_matches_at_inside_the_span() {
    let env = VolumeEnvelope::new(vec![
        pt(1000, 100, CurveKind::Linear),
        pt(2000, 60, CurveKind::Step),
        pt(3000, 80, CurveKind::Linear),
        pt(4000, 20, CurveKind::Step),
    ]);
    for t in [1000.0, 1250.0, 1500.0, 1999.5, 2000.0, 2500.0, 2999.0, 3000.0, 3500.0, 4000.0] {
        assert_eq!(env.level_at(t), Some(env.at(t)), "at {t}");
    }
    // Both end points, the middle of a ramp and a step hold.
    assert_eq!(env.level_at(1000.0), Some(100.0));
    assert_eq!(env.level_at(4000.0), Some(20.0));
    assert!((env.level_at(1500.0).unwrap() - 80.0).abs() < 1e-9);
    assert!((env.level_at(3500.0).unwrap() - 50.0).abs() < 1e-9);
    assert_eq!(env.level_at(2500.0), Some(60.0));
}

#[test]
fn level_min_is_six() {
    assert_eq!(LEVEL_MIN_VOLUME, 6);
    assert_eq!(LEVEL_MIN_VOLUME, MIN_ENVELOPE_VOLUME + 1, "one above the Frozen threshold");
}

#[test]
fn apply_envelope_scales_green_lines_without_touching_hit_objects() {
    let raw = concat!(
        "osu file format v14\r\n\r\n",
        "[General]\r\nMode: 0\r\n\r\n",
        "[TimingPoints]\r\n0,500,4,2,1,100,1,0\r\n\r\n",
        "[HitObjects]\r\n",
        "256,192,1000,1,0,0:0:0:0:\r\n",
        "256,192,1500,1,0,0:0:0:0:\r\n",
        "256,192,2000,1,0,0:0:0:0:\r\n",
    );
    let file = OsuFile::read(raw.as_bytes().to_vec()).file;
    let env = VolumeEnvelope::new(vec![pt(1000, 100, CurveKind::Linear), pt(2000, 50, CurveKind::Step)]);
    let (patched, changed) = apply_envelope_to_osu(&file, &env);
    assert!(changed >= 2, "expected ramp & endpoint green lines");
    assert_eq!(patched.hit_objects().len(), 3, "hit objects unchanged");
    let tps = patched.timing_points();
    assert!(tps.iter().any(|tp| (tp.time() - 1500.0).abs() < 1.0 && tp.volume() == Some(75)));
    assert!(tps.iter().any(|tp| (tp.time() - 2000.0).abs() < 1.0 && tp.volume() == Some(50)));
}

#[test]
fn a_step_after_a_line_of_the_map_gets_its_own_line() {
    let raw = "osu file format v14\n\n[TimingPoints]\n0,500,4,2,1,100,1,0\n1500,-100,4,2,1,50,0,0\n\n[HitObjects]\n";
    let file = OsuFile::read(raw.as_bytes().to_vec()).file;
    let env = VolumeEnvelope::new(vec![pt(1000, 50, CurveKind::Step), pt(2000, 100, CurveKind::Step)]);
    let (patched, _) = apply_envelope_to_osu(&file, &env);
    let lines: Vec<_> = patched.timing_points().iter().map(|tp| (tp.time(), tp.volume().unwrap())).collect();
    assert_eq!(lines, [(0.0, 50), (1000.0, 50), (1500.0, 25), (2000.0, 50)]);
}

use super::*;

fn point(time_ms: i64, volume: u32, curve: CurveKind) -> VolumePoint {
    VolumePoint { time_ms, volume, curve }
}

#[test]
fn the_volume_line_is_drawn_and_read_where_its_points_are() {
    let m = view::View::default().mapping(100.0, 1000.0, 10_000.0);
    assert!((m.x_of(5_000.0) - 600.0).abs() < 1e-3);
    assert!((m.ms_at(600.0) - 5_000.0).abs() < 1e-6);
    let axis = Axis::of(Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, 84.0)));
    for v in [6u32, 25, 50, 73, 100] {
        assert_eq!(axis.volume_at(axis.y_of(f64::from(v))), v, "{v} % round-trips");
    }
    assert!(axis.y_of(100.0) < axis.y_of(50.0) && axis.y_of(50.0) < axis.y_of(0.0), "louder is higher");
    assert_eq!(axis.volume_at(axis.y_of(0.0)), LEVEL_MIN_VOLUME, "the bottom reads as 6");
    assert_eq!(axis.volume_at(134.0), LEVEL_MIN_VOLUME, "below the lane clamps to 6");
    assert_eq!(axis.volume_at(-50.0), 100, "above the lane clamps to 100");
    assert_eq!(axis.volume_at(f32::NAN), LEVEL_MIN_VOLUME);
    // A step holds and then jumps, a ramp is straight.
    let x = |ms: f64| ms as f32;
    let y = |v: f64| 100.0 - v as f32;
    let step = polyline(&[point(0, 80, CurveKind::Step), point(100, 40, CurveKind::Linear)], x, y);
    assert_eq!(step, vec![pos2(0.0, 20.0), pos2(100.0, 20.0), pos2(100.0, 60.0)], "hold at 80 then a vertical jump to 40");
    let ramp = polyline(&[point(0, 80, CurveKind::Linear), point(100, 40, CurveKind::Step), point(200, 60, CurveKind::Linear)], x, y);
    assert_eq!(ramp, vec![pos2(0.0, 20.0), pos2(100.0, 60.0), pos2(200.0, 60.0), pos2(200.0, 40.0)], "a ramp is one straight segment");
    assert!(polyline(&[], x, y).is_empty());
}

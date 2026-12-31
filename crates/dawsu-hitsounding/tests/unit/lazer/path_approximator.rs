use super::*;

#[test]
fn a_straight_bezier_gives_its_end_points() {
    let out = bezier_to_piecewise_linear(&[Vector2::new(0.0, 0.0), Vector2::new(100.0, 0.0)]);
    assert_eq!(out.first(), Some(&Vector2::new(0.0, 0.0)));
    assert_eq!(out.last(), Some(&Vector2::new(100.0, 0.0)));
}

#[test]
fn a_half_circle_arc_is_about_pi_r_long() {
    let out = circular_arc_to_piecewise_linear(&[Vector2::new(-100.0, 0.0), Vector2::new(0.0, 100.0), Vector2::new(100.0, 0.0)]);
    let len: f64 = out.windows(2).map(|w| f64::from((w[1] - w[0]).length())).sum();
    assert!((len - std::f64::consts::PI * 100.0).abs() < 0.5, "{len}");
}

#[test]
fn colinear_arc_points_are_not_a_valid_arc() {
    assert!(!CircularArcProperties::new(&[Vector2::new(0.0, 0.0), Vector2::new(50.0, 0.0), Vector2::new(100.0, 0.0)]).is_valid);
}

use super::*;

#[test]
fn lines_and_arcs_are_as_long_as_osu_draws_them() {
    // A straight Bezier.
    let out = bezier_to_piecewise_linear(&[Vector2::new(0.0, 0.0), Vector2::new(100.0, 0.0)]);
    assert_eq!(out.first(), Some(&Vector2::new(0.0, 0.0)));
    assert_eq!(out.last(), Some(&Vector2::new(100.0, 0.0)));

    // A half circle.
    let out = circular_arc_to_piecewise_linear(&[Vector2::new(-100.0, 0.0), Vector2::new(0.0, 100.0), Vector2::new(100.0, 0.0)]);
    let len: f64 = out.windows(2).map(|w| f64::from((w[1] - w[0]).length())).sum();
    assert!((len - std::f64::consts::PI * 100.0).abs() < 0.5, "{len}");

    // Three points on one line make no arc.
    assert!(!CircularArcProperties::new(&[Vector2::new(0.0, 0.0), Vector2::new(50.0, 0.0), Vector2::new(100.0, 0.0)]).is_valid);
}

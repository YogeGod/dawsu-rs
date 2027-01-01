use super::*;

fn length_of(curve: &str, expected: Option<f64>, version: u32) -> PathLength {
    let points = parse_curve(curve, Vector2::new(300.0, 200.0), version).unwrap();
    path_length(&points, expected, true)
}

#[test]
fn a_slider_is_read_and_ends_at_its_stored_length_as_in_lazer() {
    // The letter of the curve.
    assert_eq!(convert_path_type("B"), SplineType::Bezier);
    assert_eq!(convert_path_type("B3"), SplineType::BSpline(3));
    assert_eq!(convert_path_type("B0"), SplineType::Bezier);
    assert_eq!(convert_path_type("X"), SplineType::Catmull);

    // A stored length shorter than the curve.
    let l = length_of("L|400:200", Some(70.0), 14);
    assert_eq!(l.calculated, 100.0);
    assert_eq!(l.distance, 70.0);

    let g = geometry_of("L|400:200", Some(70.0));
    assert_eq!(g.points, vec![Vector2::ZERO, Vector2::new(70.0, 0.0)]);
    assert_eq!(g.position_at(1.0), Vector2::new(70.0, 0.0));
    assert_eq!(g.position_at(0.5), Vector2::new(35.0, 0.0));

    // A longer one goes on past the last point.
    let g = geometry_of("L|400:200", Some(140.0));
    assert_eq!(g.position_at(1.0), Vector2::new(140.0, 0.0));
    assert_eq!(g.cumulative, vec![0.0, 140.0]);

    // A linear path with a repeated end point keeps both points, so its last two are equal.
    let l = length_of("L|400:200|400:200", Some(140.0), 14);
    assert_eq!(l.distance, l.calculated);
    assert_eq!(l.distance, 100.0);

    // No stored length.
    let l = length_of("L|400:200", None, 14);
    assert_eq!(l.distance, 100.0);

    // Positions follow the path round a corner.
    let g = geometry_of("L|400:200|400:300", Some(200.0));
    assert_eq!(g.position_at(0.25), Vector2::new(50.0, 0.0));
    assert_eq!(g.position_at(0.75), Vector2::new(100.0, 50.0));
    // Progress is clamped to 0 to 1, as lazer's progressToDistance does.
    assert_eq!(g.position_at(2.0), Vector2::new(100.0, 100.0));
    assert_eq!(g.position_at(-1.0), Vector2::ZERO);
}

fn geometry_of(curve: &str, expected: Option<f64>) -> SliderGeometry {
    let points = parse_curve(curve, Vector2::new(300.0, 200.0), 14).unwrap();
    SliderGeometry::new(&points, expected, true)
}

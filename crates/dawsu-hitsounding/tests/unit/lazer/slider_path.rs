use super::*;

fn length_of(curve: &str, expected: Option<f64>, version: u32) -> PathLength {
    let points = parse_curve(curve, Vector2::new(300.0, 200.0), version).unwrap();
    path_length(&points, expected, true)
}

#[test]
fn a_linear_slider_is_cut_to_its_stored_length() {
    let l = length_of("L|400:200", Some(70.0), 14);
    assert_eq!(l.calculated, 100.0);
    assert_eq!(l.distance, 70.0);
}

#[test]
fn equal_last_points_stop_the_extension() {
    // A linear path with a repeated end point keeps both points, so its last two are equal.
    let l = length_of("L|400:200|400:200", Some(140.0), 14);
    assert_eq!(l.distance, l.calculated);
    assert_eq!(l.distance, 100.0);
}

#[test]
fn no_stored_length_keeps_the_calculated_one() {
    let l = length_of("L|400:200", None, 14);
    assert_eq!(l.distance, 100.0);
}

#[test]
fn path_types_are_read_like_lazer() {
    assert_eq!(convert_path_type("B"), SplineType::Bezier);
    assert_eq!(convert_path_type("B3"), SplineType::BSpline(3));
    assert_eq!(convert_path_type("B0"), SplineType::Bezier);
    assert_eq!(convert_path_type("X"), SplineType::Catmull);
}

fn geometry_of(curve: &str, expected: Option<f64>) -> SliderGeometry {
    let points = parse_curve(curve, Vector2::new(300.0, 200.0), 14).unwrap();
    SliderGeometry::new(&points, expected, true)
}

#[test]
fn a_shortened_path_ends_at_its_stored_length() {
    let g = geometry_of("L|400:200", Some(70.0));
    assert_eq!(g.points, vec![Vector2::ZERO, Vector2::new(70.0, 0.0)]);
    assert_eq!(g.position_at(1.0), Vector2::new(70.0, 0.0));
    assert_eq!(g.position_at(0.5), Vector2::new(35.0, 0.0));
}

#[test]
fn a_lengthened_path_ends_past_its_last_point() {
    let g = geometry_of("L|400:200", Some(140.0));
    assert_eq!(g.position_at(1.0), Vector2::new(140.0, 0.0));
    assert_eq!(g.cumulative, vec![0.0, 140.0]);
}

#[test]
fn positions_follow_the_path_round_a_corner() {
    let g = geometry_of("L|400:200|400:300", Some(200.0));
    assert_eq!(g.position_at(0.25), Vector2::new(50.0, 0.0));
    assert_eq!(g.position_at(0.75), Vector2::new(100.0, 50.0));
    // Progress is clamped to 0 to 1, as lazer's progressToDistance does.
    assert_eq!(g.position_at(2.0), Vector2::new(100.0, 100.0));
    assert_eq!(g.position_at(-1.0), Vector2::ZERO);
}

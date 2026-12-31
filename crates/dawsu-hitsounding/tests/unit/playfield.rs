use super::*;

#[test]
fn circle_size_and_approach_rate_follow_lazer() {
    // CS 4: (1 - 0.7 × -0.2) / 2 × 1.00041.
    assert!((scale_from_circle_size(4.0) - 0.570_233_7).abs() < 1e-6);
    assert_eq!(difficulty_range_int(9.0, 1800.0, 1200.0, 450.0), 600);
    assert_eq!(difficulty_range_int(5.0, 1800.0, 1200.0, 450.0), 1200);
    assert_eq!(difficulty_range_int(0.0, 1800.0, 1200.0, 450.0), 1800);
    // The map's value is a float, as in lazer: 8.3f is a little over 8.3, so 1200 - 750 × 0.66
    // lands just under 705 and truncates to 704.
    assert_eq!(difficulty_range_int(f64::from(8.3f32), 1800.0, 1200.0, 450.0), 704);
}

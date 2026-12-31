use super::*;

#[test]
fn the_time_slider_spans_the_cap_to_the_closest_zoom() {
    let cap = 12.0;
    assert_eq!(time_fraction(cap, cap), 0.0, "the widest zoom sits at the left end");
    assert!((ms_per_px_at(0.0, cap) - cap).abs() < 1e-9, "the left end is the cap");
    assert!(ms_per_px_at(1.0, cap) < 0.34, "the right end is the closest zoom");
    for frac in [0.1_f32, 0.5, 0.9] {
        assert!((time_fraction(ms_per_px_at(frac, cap), cap) - frac).abs() < 1e-4);
    }
    assert!(ms_per_px_at(-1.0, cap) <= cap, "never wider than the cap");
}

/// A long song's cap is wider than 200 ms/px; the slider's left end still reaches it, as the
/// old status-bar slider did (ready-review #222 issue 1).
#[test]
fn the_left_end_reaches_a_long_songs_cap() {
    let cap = 600.0;
    assert!((ms_per_px_at(0.0, cap) - cap).abs() < 1e-6);
    assert_eq!(time_fraction(cap, cap), 0.0);
}

#[test]
fn the_lane_slider_spans_the_row_height_range() {
    assert_eq!(row_height_at(0.0), 20.0);
    assert_eq!(row_height_at(1.0), 65.0);
    assert_eq!(row_height_at(2.0), 65.0);
    assert_eq!(row_height_at(0.5), 43.0);
}

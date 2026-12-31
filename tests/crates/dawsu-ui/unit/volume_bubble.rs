use super::*;

/// Tauri's volume-bubble test, case for case (the markup cases aside).
#[test]
fn the_bubble_reads_and_places_as_tauri_s() {
    assert_eq!(parse_volume_input("65"), Some(65));
    assert_eq!(parse_volume_input(" 82% "), Some(82));
    assert_eq!(parse_volume_input("2"), Some(5));
    assert_eq!(parse_volume_input("150"), Some(100));
    assert_eq!(parse_volume_input("49.6"), Some(50));
    assert_eq!(parse_volume_input(""), None);
    assert_eq!(parse_volume_input("abc"), None);
    assert_eq!(parse_volume_input("1e2"), None);
    assert_eq!(parse_volume_input("-3"), Some(5));

    assert_eq!(place_volume_bubble(300.0, 400.0, 1200.0), (300.0, 390.0, false));
    assert_eq!(place_volume_bubble(20.0, 30.0, 1200.0), (64.0, 44.0, true));
    assert_eq!(format_volume_time(72500.0), "1:12.500");

    // `volumeBubbleAtMoment`'s pick: the nearest bar within the tolerance, none beyond it.
    let bars = [(1500.0, 75), (2000.0, 100)];
    assert_eq!(nearest(&bars, 1502.0, 5.0001), Some((1500.0, 75)));
    assert_eq!(nearest(&bars, 2000.0, 5.0001), Some((2000.0, 100)));
    assert_eq!(nearest(&bars, 9999.0, 5.0001), None);
}

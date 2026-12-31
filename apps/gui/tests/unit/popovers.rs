use super::*;

/// Tauri's popovers test cases.
#[test]
fn the_popover_helpers_equal_tauri_s() {
    assert_eq!((clamp_snap_part("0", 4), clamp_snap_part("99", 4), clamp_snap_part("", 4), clamp_snap_part("6", 4)), (1, 64, 4, 6));
    assert_eq!(clamp_snap_part("abc", 3), 3);
    assert_eq!((triplet_divisor(true), triplet_divisor(false)), (6, 4));
    assert_eq!((step_lane_height(30.0, 1.15), step_lane_height(35.0, 1.0 / 1.15)), (35.0, 30.0));
    assert!(lane_matches(&["Snare", "drum-hitnormal"], " sNa "));
    assert!(lane_matches(&["Kick"], ""));
    assert!(!lane_matches(&["Kick", "drum-hitclap"], "snare"));
}

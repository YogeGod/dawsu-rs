use super::*;

#[test]
fn lane_count_is_the_highest_slot_plus_one() {
    assert_eq!(lane_count(&[]), 0);
    assert_eq!(lane_count(&[OverviewHit(0.0, 50, 0)]), 0);
    assert_eq!(lane_count(&[OverviewHit(0.0, 50, 0b1), OverviewHit(1.0, 50, 0b100)]), 3);
    assert_eq!(OverviewHit(0.0, 50, 0b101).lanes().collect::<Vec<_>>(), vec![0, 2]);
    assert_eq!(lane_count(&[OverviewHit(0.0, 50, 1u64 << 63)]), MASK_LANES);
}

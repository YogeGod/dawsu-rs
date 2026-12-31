use super::*;

#[test]
fn ramp_at_clamps_to_saved_volume_floor() {
    assert_eq!(ramp_at(RampShape::Linear, 0.0, 0, 100), 5);
    assert_eq!(ramp_at(RampShape::Linear, 0.0, 1, 100), 5);
    assert_eq!(ramp_at(RampShape::Linear, 0.0, 4, 100), 5);
    assert_eq!(ramp_at(RampShape::Linear, 1.0, 100, 0), 5);
    assert_eq!(ramp_at(RampShape::Linear, 1.0, 0, 120), 100);
}

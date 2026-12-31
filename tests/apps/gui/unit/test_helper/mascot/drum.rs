use super::*;
#[test]
fn sticks_take_turns_and_rebound_more_slowly_than_they_fall() {
    assert_eq!((strike(0.), strike(1.), strike(2.)), (1., 0., 1.));
    assert!(strike(0.2) > strike(-0.2));
    for n in 0..120 {
        let beat = n as f32 / 30.;
        assert!((strike(beat + 1. / 30.) - strike(beat)).abs() < 0.18);
    }
}

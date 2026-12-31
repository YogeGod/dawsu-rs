use super::*;

#[test]
fn it_ends_in_time_and_stays_there() {
    let clock = Clock::new(true, 10.0);
    assert_eq!((clock.at(10.0), clock.is_done(10.0)), (0.0, false));
    assert!((clock.at(10.25) - 0.5).abs() < 1e-3, "halfway in the middle");
    assert_eq!((clock.at(10.0 + IN_S), clock.is_done(10.0 + IN_S)), (1.0, true));
    assert_eq!((clock.at(99.0), clock.is_done(99.0)), (1.0, true));
    let out = Clock::new(false, 10.0);
    assert_eq!((out.at(10.0), out.at(10.0 + OUT_S), out.is_done(10.0 + OUT_S)), (1.0, 0.0, true));
    assert_eq!(out.at(9.0), 1.0, "a clock that runs back");
}

#[test]
fn it_turns_around_without_a_jump() {
    for moment in [0.05, 0.2, 0.31, 0.49] {
        let mut clock = Clock::new(true, 0.0);
        let before = clock.at(moment);
        clock.turn(false, moment);
        assert!((clock.at(moment) - before).abs() < 1e-5, "{moment}");
        let mut last = before;
        for frame in 1..=30 {
            let q = clock.at(moment + f64::from(frame) / 60.0);
            assert!(q <= last, "it only goes back from there");
            last = q;
        }
        assert!(clock.is_done(moment + OUT_S) && last == 0.0);
        // And back in again.
        clock.turn(true, moment + 0.1);
        assert!(clock.inwards && !clock.is_done(moment + 0.1) && clock.is_done(moment + 0.1 + IN_S));
    }
}

#[test]
fn turning_to_where_it_goes_changes_nothing() {
    let mut clock = Clock::new(true, 0.0);
    clock.turn(true, 0.3);
    assert_eq!(clock, Clock::new(true, 0.0));
}

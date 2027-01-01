use super::*;

#[test]
fn the_ruler_has_room_for_its_times_and_ticks_stand_on_whole_steps() {
    for px_per_s in [0.5, 1.0, 5.0, 20.0, 100.0] {
        let (label, tick) = step_for(px_per_s);
        assert!(label * px_per_s >= LABEL_W || label == 300.0, "{px_per_s}: {label}");
        assert!((label / tick).fract() == 0.0, "every label is on a tick");
    }

    // The ticks.
    assert_eq!(ticks(0.0, 16.0, (15.0, 5.0)).collect::<Vec<_>>(), [(0.0, true), (5.0, false), (10.0, false), (15.0, true)]);
    assert_eq!(ticks(12.0, 31.0, (15.0, 5.0)).collect::<Vec<_>>(), [(15.0, true), (20.0, false), (25.0, false), (30.0, true)]);
    assert_eq!(ticks(-3.0, 1.0, (1.0, 0.5)).count(), 3, "nothing before the song");
}

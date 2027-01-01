use super::*;

#[test]
fn a_row_names_the_pitch_the_time_and_how_far_off_it_is() {
    let row = |pitch, offset_ms, count, doubled| ChordCheckRow { time_ms: 1000.0, track: "Piano".into(), pitch, offset_ms, count, doubled };
    assert_eq!(row_text(&row(61, 1, 1, false)), "C#4 is 1 ms after its object");
    assert_eq!(row_text(&row(72, -2, 1, false)), "C5 is 2 ms before its object");
    assert_eq!(row_text(&row(60, 0, 2, true)), "C4 plays 2 times on one object");
    assert_eq!(row_time(1001.0), "00:01:001");
    assert_eq!(row_time(61_998.0), "01:01:998");
}

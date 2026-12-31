use super::*;

#[test]
fn the_banner_counts_the_checks() {
    assert_eq!(banner(0), "");
    assert_eq!(banner(1), "1 thing to check");
    assert_eq!(banner(3), "3 things to check");
    assert_eq!(heading(3), "Things to check (3)");
}

#[test]
fn rows_name_the_pitch_like_the_chord_title() {
    let row = |pitch, offset_ms, count, doubled| ChordCheckRow { time_ms: 1000.0, track: "Piano".into(), pitch, offset_ms, count, doubled };
    assert_eq!(row_text(&row(61, 1, 1, false)), "C#4 is 1 ms after its object");
    assert_eq!(row_text(&row(72, -2, 1, false)), "C5 is 2 ms before its object");
    assert_eq!(row_text(&row(60, 0, 2, true)), "C4 plays 2 times on one object");
}

#[test]
fn a_row_shows_its_time_to_the_ms() {
    assert_eq!(row_time(1001.0), "00:01:001");
    assert_eq!(row_time(61_998.0), "01:01:998");
}

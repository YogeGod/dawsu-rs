//! Kit pieces: rows that share one Drums lane.
use super::*;

fn names(m: &DrumMap) -> Vec<&str> {
    m.rows.iter().map(|r| r.name.as_str()).collect()
}

fn kit() -> DrumMap {
    map(vec![
        row(1, "Snare", None, Some(38)),
        row(2, "Kick", None, Some(36)),
        row(3, "Snare Ghost", None, Some(38)),
        row(4, "Ride", None, Some(51)),
        row(5, "Snare Rim", None, Some(40)),
    ])
}

#[test]
fn a_drum_piece_is_saved_and_a_broken_one_never_loses_the_kit() {
    let mut m = kit();
    let before = write_dawsudrum(&m).unwrap();
    assert!(!before.contains("Piece"), "{before}");
    assert_eq!(m.group_rows(&[0, 2]).unwrap(), "Snare");
    let text = write_dawsudrum(&m).unwrap();
    assert_eq!(read_dawsudrum(&text).unwrap(), m);
    assert_eq!(write_dawsudrum(&read_dawsudrum(&before).unwrap()).unwrap(), before);

    for bad in ["7", "null", "\"  \"", "[\"Snare\"]", "\"a\\nb\""] {
        let text = format!(r#"{{"Id":"{ID}","Name":"Kit","Rows":[{{"Id":"{ID}","Name":"Kick","LaneKey":null,"SlotKey":null,"Piece":{bad}}}]}}"#);
        let read = read_dawsudrum(&text).unwrap_or_else(|e| panic!("{bad}: {e}"));
        assert_eq!((read.rows[0].name.as_str(), &read.rows[0].piece), ("Kick", &None), "{bad}");
    }
    let mut m = kit();
    m.rows[0].piece = Some(" Snare".into());
    refused(m.validate());
}

#[test]
fn drums_of_one_piece_stand_together_until_they_leave_it() {
    let mut m = kit();
    m.group_rows(&[4, 0]).unwrap();
    assert_eq!(names(&m), ["Snare", "Snare Rim", "Kick", "Snare Ghost", "Ride"]);
    // Adding a row to a piece keeps the piece's name and its other rows.
    assert_eq!(m.group_rows(&[1, 3]).unwrap(), "Snare");
    assert_eq!(names(&m), ["Snare", "Snare Rim", "Snare Ghost", "Kick", "Ride"]);
    assert_eq!(m.piece_rows("SNARE"), [0, 1, 2]);
    m.make_main_row(2).unwrap();
    assert_eq!(names(&m), ["Snare Ghost", "Snare", "Snare Rim", "Kick", "Ride"]);

    let mut m = kit();
    m.group_rows(&[0, 2, 4]).unwrap();
    m.ungroup_row(0).unwrap();
    assert_eq!(names(&m), ["Snare Ghost", "Snare Rim", "Snare", "Kick", "Ride"], "a row leaves its piece");
    assert_eq!(m.piece_rows("Snare"), [0, 1], "a row leaves its piece");
    m.ungroup_row(1).unwrap();
    assert!(m.rows.iter().all(|r| r.piece.is_none()), "a row leaves its piece");
    assert_eq!(m.ungroup_row(0), Err(PieceError::NotInPiece), "a row leaves its piece");

    let mut m = kit();
    let before = m.clone();
    assert_eq!(m.group_rows(&[1]), Err(PieceError::TooFew), "an unusable selection changes nothing");
    assert_eq!(m.group_rows(&[1, 9]), Err(PieceError::NoRow), "an unusable selection changes nothing");
    assert_eq!(m.make_main_row(9), Err(PieceError::NoRow), "an unusable selection changes nothing");
    assert_eq!(m, before, "an unusable selection changes nothing");

    let mut m = map((1..=4).map(|i| row(i, &format!("Hats {i}"), None, Some(42))).collect());
    assert_eq!(m.group_rows(&[0, 1]).unwrap(), "Hats", "a second piece gets a free name");
    assert_eq!(m.group_rows(&[2, 3]).unwrap(), "Hats 2", "a second piece gets a free name");
    m.validate().unwrap();
}

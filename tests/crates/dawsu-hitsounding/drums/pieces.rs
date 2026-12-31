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
fn a_piece_round_trips_and_a_map_without_one_writes_no_new_field() {
    let mut m = kit();
    let before = write_dawsudrum(&m).unwrap();
    assert!(!before.contains("Piece"), "{before}");
    assert_eq!(m.group_rows(&[0, 2]).unwrap(), "Snare");
    let text = write_dawsudrum(&m).unwrap();
    assert_eq!(read_dawsudrum(&text).unwrap(), m);
    assert_eq!(write_dawsudrum(&read_dawsudrum(&before).unwrap()).unwrap(), before);
}

#[test]
fn a_piece_this_version_cannot_read_never_loses_the_kit() {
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
fn grouped_rows_stand_together_and_the_first_is_the_main_sound() {
    let mut m = kit();
    m.group_rows(&[4, 0]).unwrap();
    assert_eq!(names(&m), ["Snare", "Snare Rim", "Kick", "Snare Ghost", "Ride"]);
    // Adding a row to a piece keeps the piece's name and its other rows.
    assert_eq!(m.group_rows(&[1, 3]).unwrap(), "Snare");
    assert_eq!(names(&m), ["Snare", "Snare Rim", "Snare Ghost", "Kick", "Ride"]);
    assert_eq!(m.piece_rows("SNARE"), [0, 1, 2]);
    m.make_main_row(2).unwrap();
    assert_eq!(names(&m), ["Snare Ghost", "Snare", "Snare Rim", "Kick", "Ride"]);
}

#[test]
fn a_row_leaves_its_piece_and_the_last_one_is_ordinary_again() {
    let mut m = kit();
    m.group_rows(&[0, 2, 4]).unwrap();
    m.ungroup_row(0).unwrap();
    assert_eq!(names(&m), ["Snare Ghost", "Snare Rim", "Snare", "Kick", "Ride"]);
    assert_eq!(m.piece_rows("Snare"), [0, 1]);
    m.ungroup_row(1).unwrap();
    assert!(m.rows.iter().all(|r| r.piece.is_none()));
    assert_eq!(m.ungroup_row(0), Err(PieceError::NotInPiece));
}

#[test]
fn unusable_selections_change_nothing() {
    let mut m = kit();
    let before = m.clone();
    assert_eq!(m.group_rows(&[1]), Err(PieceError::TooFew));
    assert_eq!(m.group_rows(&[1, 9]), Err(PieceError::NoRow));
    assert_eq!(m.make_main_row(9), Err(PieceError::NoRow));
    assert_eq!(m, before);
}

#[test]
fn a_second_piece_gets_a_free_name() {
    let mut m = map((1..=4).map(|i| row(i, &format!("Hats {i}"), None, Some(42))).collect());
    assert_eq!(m.group_rows(&[0, 1]).unwrap(), "Hats");
    assert_eq!(m.group_rows(&[2, 3]).unwrap(), "Hats 2");
    m.validate().unwrap();
}

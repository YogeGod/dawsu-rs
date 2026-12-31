use super::*;

#[test]
fn every_answer_says_whether_the_row_moves() {
    let snare = || "Snare".to_owned();
    assert_eq!(after_text(&AfterApply::Keeps, true), ("Keeps its lane".into(), false));
    assert_eq!(after_text(&AfterApply::GoesTo("soft-hitclap2".into()), false), ("Goes to soft-hitclap2".into(), true));
    assert_eq!(after_text(&AfterApply::Along { with: snare(), lane: None }, true), ("Stays, shares hits with Snare".into(), false));
    assert_eq!(after_text(&AfterApply::SharedSample(snare()), true), ("Stays, shares its sample with Snare".into(), false));
    assert_eq!(applied_text(3, false), "3 rows went to their defaults, with their hits.");
    assert!(applied_text(1, true).contains("stayed"));
    assert_eq!(after_text(&AfterApply::HitsStay("soft-hitclap".into()), true), ("Hits stay · soft-hitclap".into(), true));
}

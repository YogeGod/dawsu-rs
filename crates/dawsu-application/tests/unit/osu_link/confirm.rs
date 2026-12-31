#[test]
fn only_the_matching_stable_revert_can_be_confirmed() {
    let q = "Revert file to last saved state?";
    assert!(matches_prompt(2, 2, 4, 4, q));
    assert!(!matches_prompt(2, 3, 4, 4, q));
    assert!(!matches_prompt(2, 2, 4, 5, q));
    assert!(!matches_prompt(2, 2, 0, 0, q));
    assert!(!matches_prompt(2, 2, 4, 4, "Save changes?"));
}

use super::*;

#[test]
fn checklist_header_names_fails_only_when_there_are_some() {
    assert_eq!(header("b2", 0, 0, 2), "Build b2: 0 of 2 passed");
    assert_eq!(header("b2", 1, 0, 2), "Build b2: 1 of 2 passed");
    assert_eq!(header("b2", 1, 1, 3), "Build b2: 1 passed, 1 failed, of 3");
    assert_eq!(header("b2", 0, 2, 2), "Build b2: 0 passed, 2 failed, of 2");
}

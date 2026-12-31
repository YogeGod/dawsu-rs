use super::status_text;

#[test]
fn apply_says_what_changed() {
    assert_eq!(status_text(0, 0, 0), "Every drum map already uses these defaults.");
    assert_eq!(status_text(1, 0, 2), "Changed 1 row in this drum map, 0 other difficulties' drum maps and 2 saved drum maps.");
    assert_eq!(status_text(3, 1, 1), "Changed 3 rows in this drum map, 1 other difficulty's drum map and 1 saved drum map.");
}

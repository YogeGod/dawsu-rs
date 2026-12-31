use super::*;

#[test]
fn backup_names_match_only_their_own_pattern() {
    assert_eq!(backup_number("Normal.osu.3.bak", "Normal.osu"), Some(3));
    assert_eq!(backup_number("Normal.osu.bak", "Normal.osu"), None);
    assert_eq!(backup_number("Normal.osu.3x.bak", "Normal.osu"), None);
    assert_eq!(backup_number("Other.osu.3.bak", "Normal.osu"), None);
    assert_eq!(backup_number("notes.txt", "Normal.osu"), None);
}

#[test]
fn fnv1a_is_stable() {
    assert_eq!(fnv1a(b""), 0xcbf2_9ce4_8422_2325);
    assert_eq!(fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
}

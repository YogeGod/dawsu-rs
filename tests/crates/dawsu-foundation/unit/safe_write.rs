use super::*;

#[test]
fn backups_of_earlier_versions_are_found_again_and_nothing_else_counts_as_one() {
    assert_eq!(backup_number("Normal.osu.3.bak", "Normal.osu"), Some(3));
    assert_eq!(backup_number("Normal.osu.bak", "Normal.osu"), None);
    assert_eq!(backup_number("Normal.osu.3x.bak", "Normal.osu"), None);
    assert_eq!(backup_number("Other.osu.3.bak", "Normal.osu"), None);
    assert_eq!(backup_number("notes.txt", "Normal.osu"), None);

    // The name of a file's backup folder is made with this hash.
    assert_eq!(fnv1a(b""), 0xcbf2_9ce4_8422_2325);
    assert_eq!(fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
}

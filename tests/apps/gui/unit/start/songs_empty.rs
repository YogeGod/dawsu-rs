use super::*;

/// Finding 1: a BPM or stars filter on an index without osu!.db said nothing useful.
#[test]
fn a_bpm_or_stars_filter_without_osu_db_says_why_the_list_is_empty() {
    let stars = ["Stars 4.5 to no limit".to_string()];
    assert_eq!(empty_text("bpm>200", &[], false, true), NEEDS_OSU_DB);
    assert_eq!(empty_text("", &stars, false, true), NEEDS_OSU_DB);
    assert_eq!(empty_text("bpm>200", &[], false, false), "No matching mapsets");
}

#[test]
fn folder_errors_read_in_plain_words() {
    assert_eq!(plain_folder_error("The system cannot find the path specified. (os error 3)"), "not found");
    assert_eq!(plain_folder_error("Access is denied. (os error 5)"), "no access");
    assert_eq!(plain_folder_error("The directory name is invalid. (os error 267)"), "not a folder");
    assert_eq!(plain_folder_error("Not a directory (os error 20)"), "not a folder");
    assert_eq!(plain_folder_error("The disk is full. (os error 112)"), "The disk is full.");
    assert_eq!(folder_error_text("C:/Songs", "No such file or directory"), "Can't read the Songs folder C:/Songs: not found");
}

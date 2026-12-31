use super::check_songs_folder;
use dawsu_test_support::Scratch;

/// R-UX-START M5: a missing or non-folder Songs path is an error, not an empty index.
#[test]
fn a_missing_or_file_songs_folder_is_an_error() {
    let scratch = Scratch::new("songs-folder-check");
    let songs = scratch.path("Songs");
    assert!(check_songs_folder(&songs).is_err(), "a missing folder must be an error");
    std::fs::write(&songs, b"not a folder").unwrap();
    assert!(check_songs_folder(&songs).is_err(), "a file must be an error");
    let real = scratch.path("Real Songs");
    std::fs::create_dir_all(&real).unwrap();
    assert!(check_songs_folder(&real).is_ok(), "an empty folder is fine");
}

//! The process-wide data-folder override a test build sets (owner decision 2026-12-11). Its own
//! test binary, so the override never leaks into other tests: one test only.

use dawsu_application::{base_data_folder, data_folder, data_folder_override, set_data_folder_override};
use std::path::PathBuf;

#[test]
fn the_override_moves_the_data_folder_once() {
    let base = base_data_folder();
    assert_eq!(data_folder(), base, "no override: the data folder is the base folder");
    assert!(data_folder_override().is_none());

    // Only a path: nothing is created or written.
    let profile = std::env::temp_dir().join("dawsu-override-test").join("dawsu-rs-test").join("profile");
    assert!(set_data_folder_override(profile.clone()));
    assert_eq!(data_folder(), profile);
    assert_eq!(data_folder_override(), Some(profile.as_path()));
    assert_eq!(base_data_folder(), base, "the base folder ignores the override");

    assert!(!set_data_folder_override(PathBuf::from("elsewhere")), "a second override is refused");
    assert_eq!(data_folder(), profile);
}

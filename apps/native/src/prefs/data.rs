//! The folder of the small settings that the window keeps itself: interface size, recent commands,
//! order of the Inspector, preview skin.

use std::path::PathBuf;

/// dawsu!'s data folder. The tests have one of their own: a test that changes the interface size or
/// runs a command must not change the settings of whoever runs the tests.
pub(crate) fn folder() -> PathBuf {
    if !cfg!(test) {
        return dawsu_application::data_folder();
    }
    let folder = std::env::temp_dir().join("dawsu-native-tests");
    let _ = std::fs::create_dir_all(&folder);
    folder
}

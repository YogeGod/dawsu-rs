//! Where dawsu! keeps its own data (`%LOCALAPPDATA%\dawsu-rs` on Windows), and the one override
//! a test build sets so that it runs on its own profile (owner decision 2026-12-11, "Reset once
//! per new build"). Without the override nothing changes.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

static OVERRIDE: OnceLock<PathBuf> = OnceLock::new();

/// dawsu!'s data folder: the override when a test build set one, else [`base_data_folder`].
pub fn data_folder() -> PathBuf {
    resolve(data_folder_override(), base_data_folder)
}

/// The data folder without the override: `%LOCALAPPDATA%\dawsu-rs` on Windows. A test build
/// keeps its helper folder (`test-helper`) here, where the `dawsu-helper` CLI reads it.
pub fn base_data_folder() -> PathBuf {
    if let Some(path) = std::env::var_os("LOCALAPPDATA") {
        PathBuf::from(path).join("dawsu-rs")
    } else if let Some(path) = std::env::var_os("XDG_DATA_HOME") {
        PathBuf::from(path).join("dawsu")
    } else {
        PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share/dawsu")
    }
}

/// Points [`data_folder`] at `path` for the rest of the process. Only a test build calls it,
/// once, before anything reads the data folder. Returns false, and changes nothing, when an
/// override is already set.
pub fn set_data_folder_override(path: PathBuf) -> bool {
    OVERRIDE.set(path).is_ok()
}

/// The override a test build set, if any.
pub fn data_folder_override() -> Option<&'static Path> {
    OVERRIDE.get().map(PathBuf::as_path)
}

/// The old C# editor's data folder (`%LOCALAPPDATA%\OsuHitsoundEditor`), read once to carry its
/// preferences and session files over. None in a test profile, so a test build starts like a
/// new user.
pub(crate) fn legacy_editor_folder() -> Option<PathBuf> {
    legacy_from(data_folder_override(), std::env::var_os("LOCALAPPDATA"))
}

fn resolve(override_path: Option<&Path>, base: impl FnOnce() -> PathBuf) -> PathBuf {
    override_path.map_or_else(base, Path::to_path_buf)
}

fn legacy_from(override_path: Option<&Path>, local_app_data: Option<OsString>) -> Option<PathBuf> {
    if override_path.is_some() {
        return None;
    }
    local_app_data.map(|base| PathBuf::from(base).join("OsuHitsoundEditor"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_override_replaces_the_data_folder() {
        let profile = Path::new("C:/Users/x/AppData/Local/dawsu-rs-test/profile");
        assert_eq!(resolve(Some(profile), || PathBuf::from("C:/real/dawsu-rs")), profile);
    }

    #[test]
    fn without_an_override_the_data_folder_is_unchanged() {
        assert_eq!(resolve(None, || PathBuf::from("C:/real/dawsu-rs")), PathBuf::from("C:/real/dawsu-rs"));
        // No test in this process sets the override: the real function gives the base folder.
        assert!(data_folder_override().is_none());
        assert_eq!(data_folder(), base_data_folder());
    }

    #[test]
    fn a_test_profile_reads_no_legacy_editor_data() {
        let local = OsString::from("C:/Users/x/AppData/Local");
        assert_eq!(legacy_from(None, Some(local.clone())), Some(PathBuf::from("C:/Users/x/AppData/Local").join("OsuHitsoundEditor")));
        assert_eq!(legacy_from(Some(Path::new("C:/p/dawsu-rs-test/profile")), Some(local)), None);
        assert_eq!(legacy_from(None, None), None);
    }
}

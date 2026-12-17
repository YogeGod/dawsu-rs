//! Test builds run on their own data folder (owner decision 2026-12-11, "Reset once per new
//! build"): `%LOCALAPPDATA%\dawsu-rs-test\profile`, next to the real `dawsu-rs` folder. The first
//! time a new build starts, the profile is emptied, so every setting starts like a new user's.
//! Within one build, changes stay. The helper folder (`dawsu-rs\test-helper`) stays in the real
//! data folder, where the `dawsu-helper` CLI reads it; this module never touches it.

#[cfg(feature = "test-helper")]
use dawsu_foundation::safe_write;
#[cfg(feature = "test-helper")]
use std::fs;
#[cfg(feature = "test-helper")]
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
#[cfg(feature = "test-helper")]
use std::sync::OnceLock;

#[cfg(feature = "test-helper")]
/// The test builds' folder, next to the real data folder.
pub(crate) const TEST_FOLDER: &str = "dawsu-rs-test";
#[cfg(feature = "test-helper")]
const PROFILE: &str = "profile";
#[cfg(feature = "test-helper")]
/// The build id of the last test build that started (`<test folder>\build.txt`).
const BUILD_FILE: &str = "build.txt";

/// Why this start's reset failed, for the helper panel: a release test build has no console,
/// so `eprintln!` shows nowhere. Empty until [`start`] runs; `None` inside when all went well.
#[cfg(feature = "test-helper")]
static RESET_ERROR: OnceLock<Option<String>> = OnceLock::new();

#[cfg(feature = "test-helper")]
/// What [`prepare`] did.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Prepared {
    pub(crate) profile: PathBuf,
    /// The profile was emptied for this start.
    pub(crate) fresh: bool,
    /// Why the reset failed; the app then goes on with the profile as it is.
    pub(crate) error: Option<String>,
}

#[cfg(feature = "test-helper")]
/// Points dawsu!'s data folder at the test profile. Called first in `run_app`, before anything
/// reads the data folder: a few milliseconds of file work on one folder.
pub(crate) fn start() {
    let base = dawsu_application::base_data_folder();
    let Some(parent) = base.parent() else {
        eprintln!("dawsu! test profile: no folder above {}; using the normal data folder", base.display());
        return;
    };
    let prepared = prepare(&parent.join(TEST_FOLDER), super::build_id());
    if prepared.fresh {
        eprintln!("dawsu! test profile: emptied {} for build {}", prepared.profile.display(), super::build_id());
    }
    let _ = RESET_ERROR.set(prepared.error);
    if !dawsu_application::set_data_folder_override(prepared.profile) {
        eprintln!("dawsu! test profile: the data folder was already set");
    }
}

#[cfg(feature = "test-helper")]
/// Makes sure `<test_root>\profile` exists and is empty the first time `build` starts.
/// The build id is written only after the reset worked, so a failed reset tries again at the
/// next start. A failed reset is logged, and the app goes on with the profile as it is.
pub(crate) fn prepare(test_root: &Path, build: &str) -> Prepared {
    let profile = test_root.join(PROFILE);
    let marker = test_root.join(BUILD_FILE);
    let last = fs::read_to_string(&marker).ok();
    if last.as_deref().map(str::trim) == Some(build) && profile.is_dir() {
        return Prepared { profile, fresh: false, error: None };
    }
    let reset = reset(&profile).and_then(|()| safe_write::write_new(&marker, build.as_bytes()).map_err(|err| format!("{}: {err}", marker.display())));
    match reset {
        Ok(()) => Prepared { profile, fresh: true, error: None },
        Err(err) => {
            eprintln!("dawsu! test profile: {err}; going on with the profile as it is");
            if let Err(err) = fs::create_dir_all(&profile) {
                eprintln!("dawsu! test profile: {}: {err}", profile.display());
            }
            Prepared { profile, fresh: false, error: Some(err) }
        }
    }
}

#[cfg(feature = "test-helper")]
/// Deletes and recreates the test profile. Refuses any folder that is not a test profile.
pub(crate) fn reset(profile: &Path) -> Result<(), String> {
    if !is_test_profile(profile) {
        return Err(format!("refused to empty {}: not a dawsu! test profile", profile.display()));
    }
    match fs::remove_dir_all(profile) {
        Ok(()) => {}
        Err(err) if err.kind() == ErrorKind::NotFound => {}
        Err(err) => return Err(format!("{}: {err}", profile.display())),
    }
    fs::create_dir_all(profile).map_err(|err| format!("{}: {err}", profile.display()))
}

#[cfg(feature = "test-helper")]
/// True only for an absolute path that ends in `dawsu-rs-test\profile` (whole folder names).
pub(crate) fn is_test_profile(path: &Path) -> bool {
    path.is_absolute() && path.ends_with(Path::new(TEST_FOLDER).join(PROFILE))
}

/// Where the helper folder lives: the real data folder when a test profile is on, else the app's
/// own data root (the smoke tests' scratch folder).
pub(crate) fn helper_data_root(app_root: &Path) -> PathBuf {
    helper_root_for(app_root, dawsu_application::data_folder_override().is_some(), dawsu_application::base_data_folder)
}

fn helper_root_for(app_root: &Path, profile_on: bool, base: impl FnOnce() -> PathBuf) -> PathBuf {
    if profile_on { base() } else { app_root.to_path_buf() }
}

/// The helper panel's tooltip on the build id, when this build runs on a test profile.
#[cfg(feature = "test-helper")]
pub(crate) fn hover_text() -> Option<String> {
    let error = RESET_ERROR.get().and_then(Option::as_deref);
    dawsu_application::data_folder_override().map(|_| status_text(super::build_id(), error))
}

#[cfg(feature = "test-helper")]
fn status_text(build: &str, error: Option<&str>) -> String {
    match error {
        None => format!("Test profile: fresh for build {build}"),
        Some(error) => format!("Test profile: NOT reset for build {build}, old settings kept ({error})"),
    }
}

#[cfg(test)]
#[cfg(feature = "test-helper")]
mod tests {
    use super::*;
    use dawsu_test_support::Scratch;
    use std::fs;

    /// A fake `%LOCALAPPDATA%`: the real data folder with helper data, and the test folder.
    fn local(scratch: &Scratch) -> (PathBuf, PathBuf) {
        let local = scratch.path("Local");
        let helper = local.join("dawsu-rs").join("test-helper");
        fs::create_dir_all(helper.join("checklist")).unwrap();
        fs::write(helper.join("checklist").join("ticks.json"), b"{\"ticked\":1}").unwrap();
        (local.join(TEST_FOLDER), helper)
    }

    fn fill(profile: &Path) {
        fs::create_dir_all(profile.join("projects")).unwrap();
        fs::write(profile.join("preferences.json"), b"{}").unwrap();
        fs::write(profile.join("quick-start-done"), b"").unwrap();
        fs::write(profile.join("projects").join("a.json"), b"{}").unwrap();
    }

    #[test]
    fn a_first_start_makes_an_empty_profile_and_records_the_build() {
        let scratch = Scratch::new("profile-1");
        let (test_root, _) = local(&scratch);
        let prepared = prepare(&test_root, "abc123");
        assert_eq!(prepared, Prepared { profile: test_root.join("profile"), fresh: true, error: None });
        assert!(prepared.profile.is_dir());
        assert_eq!(fs::read_dir(&prepared.profile).unwrap().count(), 0);
        assert_eq!(fs::read_to_string(test_root.join("build.txt")).unwrap(), "abc123");
    }

    #[test]
    fn a_new_build_empties_the_profile_and_keeps_helper_data() {
        let scratch = Scratch::new("profile-2");
        let (test_root, helper) = local(&scratch);
        let first = prepare(&test_root, "abc123");
        fill(&first.profile);

        let next = prepare(&test_root, "def456");
        assert!(next.fresh, "a new build id starts fresh");
        assert!(next.profile.is_dir());
        assert_eq!(fs::read_dir(&next.profile).unwrap().count(), 0, "settings from the last build are gone");
        assert_eq!(fs::read_to_string(test_root.join("build.txt")).unwrap(), "def456");
        assert_eq!(fs::read(helper.join("checklist").join("ticks.json")).unwrap(), b"{\"ticked\":1}", "helper ticks, bugs and ideas stay");
    }

    #[test]
    fn the_same_build_keeps_the_profile() {
        let scratch = Scratch::new("profile-3");
        let (test_root, _) = local(&scratch);
        let first = prepare(&test_root, "abc123");
        fill(&first.profile);

        let again = prepare(&test_root, "abc123");
        assert!(!again.fresh);
        assert!(again.profile.join("preferences.json").is_file(), "changes stay within one build");
        assert!(again.profile.join("projects").join("a.json").is_file());
    }

    #[test]
    fn the_guard_refuses_any_folder_but_a_test_profile() {
        let scratch = Scratch::new("profile-4");
        let (test_root, helper) = local(&scratch);
        let real = helper.parent().unwrap().to_path_buf();
        assert!(is_test_profile(&test_root.join("profile")));
        for path in [
            real.clone(),
            helper.clone(),
            test_root.clone(),
            real.join("profile"),
            test_root.join("profile").join("projects"),
            scratch.path("Local").join("dawsu-rs-testprofile"),
            scratch.path("Local").join("x-dawsu-rs-test").join("profile"),
            PathBuf::from("dawsu-rs-test").join("profile"),
        ] {
            assert!(!is_test_profile(&path), "{} is not a test profile", path.display());
            assert!(reset(&path).is_err(), "reset refuses {}", path.display());
        }
        assert!(real.join("test-helper").join("checklist").join("ticks.json").is_file(), "nothing was deleted");
    }

    #[test]
    fn a_failed_reset_goes_on_with_the_old_profile() {
        let scratch = Scratch::new("profile-5");
        // The test folder's name is wrong, so the guard refuses the delete.
        let wrong = scratch.path("Local").join("not-the-test-folder");
        let first = prepare(&wrong, "abc123");
        fill(&first.profile);
        let next = prepare(&wrong, "def456");
        assert!(!next.fresh);
        assert!(next.error.as_deref().is_some_and(|e| e.contains("refused")), "the reason is kept: {:?}", next.error);
        assert!(next.profile.join("preferences.json").is_file(), "the refused profile is not touched");
        assert!(!wrong.join("build.txt").exists(), "no build id is recorded, so the next start tries again");
    }

    #[test]
    fn the_helper_folder_stays_in_the_real_data_folder() {
        let real = PathBuf::from("C:/Local/dawsu-rs");
        assert_eq!(helper_root_for(Path::new("C:/Local/dawsu-rs-test/profile"), true, || real.clone()), real);
        assert_eq!(helper_root_for(Path::new("C:/scratch/data"), false, || real.clone()), PathBuf::from("C:/scratch/data"));
    }

    #[test]
    fn the_panel_says_when_the_reset_failed() {
        assert_eq!(status_text("abc123", None), "Test profile: fresh for build abc123");
        let failed = status_text("abc123", Some("access denied"));
        assert!(failed.contains("NOT reset") && failed.contains("access denied"), "{failed}");
    }
}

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
fn a_new_test_build_starts_empty_the_same_build_keeps_its_work_and_feedback_always_stays() {
    let scratch = Scratch::new("profile-1");
    let (test_root, _) = local(&scratch);
    let prepared = prepare(&test_root, "abc123");
    assert_eq!(prepared, Prepared { profile: test_root.join("profile"), fresh: true, error: None });
    assert!(prepared.profile.is_dir());
    assert_eq!(fs::read_dir(&prepared.profile).unwrap().count(), 0);
    assert_eq!(fs::read_to_string(test_root.join("build.txt")).unwrap(), "abc123");

    // The same build again.
    let scratch = Scratch::new("profile-3");
    let (test_root, _) = local(&scratch);
    let first = prepare(&test_root, "abc123");
    fill(&first.profile);

    let again = prepare(&test_root, "abc123");
    assert!(!again.fresh);
    assert!(again.profile.join("preferences.json").is_file(), "changes stay within one build");
    assert!(again.profile.join("projects").join("a.json").is_file());

    // The next build.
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

    // Feedback lives in the real data folder, which no build empties.
    let real = PathBuf::from("C:/Local/dawsu-rs");
    assert_eq!(helper_root_for(Path::new("C:/Local/dawsu-rs-test/profile"), true, || real.clone()), real);
    assert_eq!(helper_root_for(Path::new("C:/scratch/data"), false, || real.clone()), PathBuf::from("C:/scratch/data"));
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

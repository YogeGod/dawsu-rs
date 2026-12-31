use super::*;
use dawsu_test_support::Scratch;
use std::fs;

/// A second name for a folder: a junction on Windows, which needs no rights.
fn link(folder: &Path, at: &Path) {
    #[cfg(windows)]
    {
        let plain = |path: &Path| path.to_string_lossy().replace('/', "\\");
        let made = std::process::Command::new("cmd").args(["/C", "mklink", "/J", &plain(at), &plain(folder)]).output().unwrap();
        assert!(made.status.success(), "{made:?}");
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(folder, at).unwrap();
}

fn library(scratch: &Scratch) -> (PathBuf, String) {
    let root = scratch.path("library");
    fs::create_dir_all(&root).unwrap();
    let key = normalize_root_key(&root);
    (root, key)
}

fn count(dir: &Path) -> usize {
    fs::read_dir(dir).unwrap().count()
}

#[test]
fn only_a_name_that_works_everywhere_is_taken() {
    for good in ["Kicks", "My kit 2", "Ü-Pack", "音", "a.b", "COM", "COM10", "console", "nullify", &"x".repeat(255)] {
        assert_eq!(folder_name_problem(good), None, "{good}");
    }
    let long = "x".repeat(256);
    for bad in [
        "",
        " ",
        "\u{3000}",
        " a",
        "a ",
        ".",
        "..",
        ".git",
        "a.",
        "a/b",
        "a\\b",
        "../a",
        "C:",
        "a:b",
        "a*",
        "a?",
        "a\"",
        "<a",
        "a>",
        "a|b",
        "a\nb",
        "a\0",
        "CON",
        "con",
        "Con.wav",
        "nul .txt",
        "PRN",
        "aux",
        "COM1",
        "lpt9",
        "COM\u{b9}",
        "conin$",
        &long,
    ] {
        assert!(folder_name_problem(bad).is_some(), "{bad:?}");
    }
}

#[test]
fn makes_one_empty_folder_also_inside_another() {
    let scratch = Scratch::new("media-folder-make");
    let (root, key) = library(&scratch);
    assert_eq!(create_media_folder(&root, &key, "", "Kicks"), Ok("Kicks".into()));
    assert_eq!(create_media_folder(&root, &key, "Kicks", "Deep one"), Ok("Kicks/Deep one".into()));
    assert!(root.join("Kicks/Deep one").is_dir());
    assert_eq!((count(&root), count(&root.join("Kicks")), count(&root.join("Kicks/Deep one"))), (1, 1, 0));
}

#[test]
fn never_takes_over_what_is_there() {
    let scratch = Scratch::new("media-folder-taken");
    let (root, key) = library(&scratch);
    fs::create_dir_all(root.join("Kicks")).unwrap();
    fs::write(root.join("Kicks/a.wav"), b"mine").unwrap();
    fs::write(root.join("snare"), b"a file").unwrap();
    for name in ["Kicks", "KICKS", "Snare"] {
        assert_eq!(create_media_folder(&root, &key, "", name), Err(taken()), "{name}");
    }
    assert_eq!(fs::read(root.join("Kicks/a.wav")).unwrap(), b"mine");
    assert_eq!(fs::read(root.join("snare")).unwrap(), b"a file");
    assert_eq!(count(&root), 2);
}

#[test]
fn stays_inside_the_chosen_folder() {
    let scratch = Scratch::new("media-folder-inside");
    let (root, key) = library(&scratch);
    let outside = scratch.path("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(root.join("a.wav"), b"x").unwrap();
    link(&outside, &root.join("linked"));
    let absolute = outside.to_string_lossy().into_owned();
    for parent in ["..", "../outside", "linked/../..", "linked", "a.wav", "missing", "/", absolute.as_str()] {
        assert!(create_media_folder(&root, &key, parent, "New").is_err(), "{parent}");
    }
    assert_eq!(count(&outside), 0);
    assert_eq!(count(&root), 2);
}

#[test]
fn a_root_that_leads_somewhere_else_by_now_is_refused() {
    let scratch = Scratch::new("media-folder-root-moved");
    let (one, two, root) = (scratch.path("one"), scratch.path("two"), scratch.path("root"));
    fs::create_dir_all(&one).unwrap();
    fs::create_dir_all(&two).unwrap();
    link(&one, &root);
    let key = normalize_root_key(&root);
    assert_eq!(create_media_folder(&root, &key, "", "First"), Ok("First".into()), "a linked root the user chose is fine");
    #[cfg(windows)]
    fs::remove_dir(&root).unwrap();
    #[cfg(unix)]
    fs::remove_file(&root).unwrap();
    link(&two, &root);
    assert!(create_media_folder(&root, &key, "", "Second").is_err());
    assert_eq!((count(&one), count(&two)), (1, 0));
    fs::rename(&one, scratch.path("gone")).unwrap();
    assert_eq!(create_media_folder(&one, &key, "", "Third"), Err(GONE.into()));
}

#[test]
fn a_place_without_rights_says_so() {
    let said = problem_of(&std::io::Error::from(ErrorKind::PermissionDenied));
    assert!(said.contains("not allowed"), "{said}");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let scratch = Scratch::new("media-folder-rights");
        let (root, key) = library(&scratch);
        fs::set_permissions(&root, fs::Permissions::from_mode(0o555)).unwrap();
        let made = create_media_folder(&root, &key, "", "New");
        // The administrator may write anywhere.
        let allowed = made.is_ok();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(allowed || made == Err(said));
    }
}

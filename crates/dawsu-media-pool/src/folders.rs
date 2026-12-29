//! Makes one new, empty folder inside a media folder. Nothing else is written, and nothing that is
//! there already is touched.

use crate::index::normalize_root_key;
use dawsu_foundation::path::display_path;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

/// The longest folder name that Windows, macOS and Linux all take, in bytes.
const MAX_NAME_BYTES: usize = 255;
/// Windows programs without long-path support, osu! among them, open no folder with a longer path.
const MAX_WINDOWS_PATH: usize = 247;
const GONE: &str = "The folder it goes in is not there any more. Press Refresh and try again.";
const LINKED: &str = "This folder is a link to another place. Make the new folder there instead.";
const OUTSIDE: &str = "Choose a folder inside the selected media folder.";

/// Why `name` is no folder name that works on every system, or `None` when it is one.
pub fn folder_name_problem(name: &str) -> Option<&'static str> {
    if name.trim().is_empty() {
        return Some("Type a name for the folder.");
    }
    if name.trim() != name {
        return Some("A folder name cannot start or end with a space.");
    }
    if name.starts_with('.') {
        return Some("A folder name cannot start with a dot: the list would hide it.");
    }
    if name.ends_with('.') {
        return Some("A folder name cannot end with a dot.");
    }
    if name.chars().any(|c| c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')) {
        return Some("A folder name cannot have any of these: < > : \" / \\ | ? *");
    }
    if name.len() > MAX_NAME_BYTES {
        return Some("This name is too long.");
    }
    is_device_name(name).then_some("Windows keeps this name for itself. Choose another one.")
}

/// `CON`, `nul.txt`, `COM1` and the like: Windows opens a device instead of a folder.
fn is_device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("").trim_end().to_uppercase();
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") {
        return true;
    }
    let port = stem.strip_prefix("COM").or_else(|| stem.strip_prefix("LPT"));
    port.is_some_and(|n| matches!(n.chars().next(), Some('0'..='9' | '\u{b9}' | '\u{b2}' | '\u{b3}')) && n.chars().count() == 1)
}

/// Makes the folder `name` in `parent` (`/` separators, empty for the root itself) under `root`
/// and returns its path under the root. `root_key` is the [`normalize_root_key`] of the root when
/// the user chose it: a root that leads somewhere else by now is refused. No part of `parent` may
/// be a link. Touches the disk, so call it on a worker.
pub fn create_media_folder(root: &Path, root_key: &str, parent: &str, name: &str) -> Result<String, String> {
    if let Some(problem) = folder_name_problem(name) {
        return Err(problem.into());
    }
    let mut parts = Vec::new();
    let normalized = parent.replace('\\', "/");
    for part in Path::new(&normalized).components() {
        match part {
            Component::Normal(part) => parts.push(part.to_str().ok_or(OUTSIDE)?.to_owned()),
            _ => return Err(OUTSIDE.into()),
        }
    }
    let root = root.canonicalize().map_err(|e| problem_of(&e))?;
    if normalize_root_key(&root) != root_key {
        return Err("The sample folder changed. Open New folder again.".into());
    }
    let parent = real_folder(&root, &parts)?;
    if cfg!(windows) && display_path(&parent).encode_utf16().count() + 1 + name.encode_utf16().count() > MAX_WINDOWS_PATH {
        return Err("The whole path would be too long for Windows. Choose a shorter name.".into());
    }
    // Two names that differ only in capitals are one folder on Windows, so no system gets both.
    let wanted = name.to_lowercase();
    for entry in std::fs::read_dir(&parent).map_err(|e| problem_of(&e))? {
        if entry.map_err(|e| problem_of(&e))?.file_name().to_string_lossy().to_lowercase() == wanted {
            return Err(taken());
        }
    }
    let made = parent.join(name);
    // Fails when something with this name came up since: it never takes over what is there.
    std::fs::create_dir(&made).map_err(|e| problem_of(&e))?;
    if made.canonicalize().map_err(|e| problem_of(&e))?.parent() != Some(parent.as_path()) {
        return Err("The folder it goes in moved meanwhile. Press Refresh and look where the new one is.".into());
    }
    parts.push(name.to_owned());
    Ok(parts.join("/"))
}

/// The folder at `parts` under the canonical `root`, with no link on the way.
fn real_folder(root: &Path, parts: &[String]) -> Result<PathBuf, String> {
    let mut dir = root.to_path_buf();
    for part in parts {
        dir.push(part);
        // `is_symlink` is also true for a Windows junction.
        let kind = std::fs::symlink_metadata(&dir).map_err(|e| problem_of(&e))?.file_type();
        if kind.is_symlink() {
            return Err(LINKED.into());
        }
        if !kind.is_dir() {
            return Err(GONE.into());
        }
    }
    let dir = dir.canonicalize().map_err(|e| problem_of(&e))?;
    if dir.starts_with(root) { Ok(dir) } else { Err(OUTSIDE.into()) }
}

fn taken() -> String {
    "There is already something with this name here.".into()
}

fn problem_of(error: &std::io::Error) -> String {
    match error.kind() {
        ErrorKind::AlreadyExists => taken(),
        ErrorKind::NotFound => GONE.into(),
        ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => "dawsu! is not allowed to make a folder here. Choose another place.".into(),
        ErrorKind::StorageFull => "The disk is full.".into(),
        _ => format!("The folder could not be made: {error}"),
    }
}

#[cfg(test)]
mod tests {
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
}

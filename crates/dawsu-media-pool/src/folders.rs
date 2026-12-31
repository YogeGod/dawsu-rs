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
#[path = "../../../tests/crates/dawsu-media-pool/unit/folders.rs"]
mod tests;

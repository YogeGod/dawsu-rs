//! Keysound files that a Save must not write over: those of a newer dawsu!, and those that cannot
//! be read.

use dawsu_keysounding::{KeysoundProject, ProjectError};
use std::path::Path;

/// The difficulty's own keysounds are newer. Also the error when Save would write over them.
pub(super) const NEWER: &str = "The keysounds of this difficulty were saved by a newer dawsu!, so they stay as they are. Update dawsu! to open them. File > Save keysounds as… keeps what you draw here in another file.";
pub(super) const UNREADABLE_TARGET: &str = "could not be read, so it was not replaced. Choose another name.";

pub(super) enum Unreadable {
    Newer,
    Damaged(String),
}

pub(super) fn parse(bytes: &[u8]) -> Result<KeysoundProject, Unreadable> {
    let text = std::str::from_utf8(bytes).map_err(|e| Unreadable::Damaged(format!("Invalid UTF-8 in .dawsuks project: {e}")))?;
    KeysoundProject::from_json(text).map_err(|e| if ProjectError::is_newer(&e) { Unreadable::Newer } else { Unreadable::Damaged(e.to_string()) })
}

/// The content of the file that a save would replace, `None` when there is none. A file that cannot
/// be opened now stops the save.
pub(super) fn there(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{} could not be opened, so nothing was saved: {e}", dawsu_foundation::display_path(path))),
    }
}

/// Before the difficulty's own file is written. A damaged one may go, because Save keeps a backup.
pub(super) fn own_target(path: &Path) -> Result<Option<Vec<u8>>, String> {
    let bytes = there(path)?;
    if bytes.as_deref().is_some_and(|bytes| matches!(parse(bytes), Err(Unreadable::Newer))) {
        return Err(NEWER.into());
    }
    Ok(bytes)
}

/// Before a file that the mapper picked is written. An empty one can be of the file window.
pub(super) fn picked_target(path: &Path) -> Result<Option<Vec<u8>>, String> {
    let bytes = there(path)?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    match bytes.as_deref().filter(|bytes| !bytes.is_empty()).map(parse) {
        Some(Err(Unreadable::Newer)) => Err(format!("{name} was saved by a newer dawsu!. Choose another name.")),
        Some(Err(Unreadable::Damaged(_))) => Err(format!("{name} {UNREADABLE_TARGET}")),
        Some(Ok(_)) | None => Ok(bytes),
    }
}

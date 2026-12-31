//! Whether a path from somebody else's file may be opened here.

use std::path::Path;

/// Whether `path` is a full path to a file on a drive of this computer. A path into the network is
/// not even looked at, because Windows would sign in to the computer that it names.
pub(super) fn is_local_file(path: &Path) -> bool {
    is_on_local_drive(path) && path.is_file()
}

#[cfg(windows)]
fn is_on_local_drive(path: &Path) -> bool {
    use std::path::{Component, Prefix};
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else { return false };
    let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else { return false };
    parts.next() == Some(Component::RootDir) && is_local_drive(letter)
}

#[cfg(not(windows))]
fn is_on_local_drive(path: &Path) -> bool {
    path.is_absolute()
}

/// A drive letter can stand for a network folder.
#[cfg(windows)]
fn is_local_drive(letter: u8) -> bool {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDriveTypeW(root: *const u16) -> u32;
    }
    const REMOVABLE: u32 = 2;
    const FIXED: u32 = 3;
    const CD: u32 = 5;
    const RAM: u32 = 6;
    let root = [u16::from(letter), u16::from(b':'), u16::from(b'\\'), 0];
    // SAFETY: `root` ends with a zero and lives until the call is over. It only reads the string.
    matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, REMOVABLE | FIXED | CD | RAM)
}

#[cfg(test)]
#[path = "../../../../tests/crates/dawsu-application/unit/project_file/local_file.rs"]
mod tests;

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
mod tests {
    use super::is_local_file;
    use dawsu_test_support::Scratch;
    use std::path::Path;

    #[test]
    fn only_a_file_on_a_drive_of_this_computer_counts() {
        let scratch = Scratch::new("local-file");
        let file = scratch.path("Piano.sf2");
        std::fs::write(&file, b"sound").unwrap();
        assert!(is_local_file(&file) && is_local_file(&file.canonicalize().unwrap()));
        assert!(!is_local_file(&scratch.path("Gone.sf2")));
        assert!(!is_local_file(Path::new("Cargo.toml")), "a name alone says no place");
    }

    #[cfg(windows)]
    #[test]
    fn a_network_path_is_refused_before_anyone_looks() {
        let started = std::time::Instant::now();
        for path in [
            r"\\dawsu-no-such-server\share\Evil.sf2",
            r"//dawsu-no-such-server/share/Evil.sf2",
            r"\\?\UNC\dawsu-no-such-server\share\Evil.sf2",
            r"\\.\C:\Windows\win.ini",
            r"\\?\GLOBALROOT\Device\Mup\dawsu-no-such-server\share\Evil.sf2",
            r"C:Windows\win.ini",
            r"\Windows\win.ini",
        ] {
            assert!(!super::is_on_local_drive(Path::new(path)), "{path}");
            assert!(!is_local_file(Path::new(path)), "{path}");
        }
        assert!(started.elapsed() < std::time::Duration::from_secs(1), "nobody asked the network");
    }
}

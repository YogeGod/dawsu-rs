//! Path formatting helpers shared across crates.

use std::path::Path;

/// Formats a filesystem path for user-facing display by stripping Windows
/// extended-length prefixes (`\\?\` and `\\?\UNC\`, case-insensitive) that
/// `fs::canonicalize` produces on Windows.
pub fn display_path(path: impl AsRef<Path>) -> String {
    let raw = path.as_ref().to_string_lossy();
    if let Some(rest) = raw.strip_prefix(r"\\?\") {
        if rest.as_bytes().get(..4).is_some_and(|b| b.eq_ignore_ascii_case(br"UNC\")) {
            return format!(r"\\{}", &rest[4..]);
        }
        return rest.to_string();
    }
    raw.into_owned()
}

#[cfg(test)]
mod tests {
    use super::display_path;
    use std::path::Path;

    #[test]
    fn strips_windows_verbatim_and_unc_prefixes() {
        assert_eq!(display_path(r"\\?\E:\Maps\Song\diff.osu"), r"E:\Maps\Song\diff.osu");
        assert_eq!(
            display_path(r"\\?\UNC\server\share\Songs\diff.osu"),
            r"\\server\share\Songs\diff.osu"
        );
        assert_eq!(
            display_path(r"\\?\unc\server\share\diff.osu"),
            r"\\server\share\diff.osu"
        );
        assert_eq!(display_path(r"\\?\音楽\song.osu"), r"音楽\song.osu");
        assert_eq!(display_path(Path::new(r"\\?\C:\Tools\dawsu.exe")), r"C:\Tools\dawsu.exe");
        assert_eq!(display_path(r"E:\Maps\Song\diff.osu"), r"E:\Maps\Song\diff.osu");
        assert_eq!(display_path("/home/user/Songs/diff.osu"), "/home/user/Songs/diff.osu");
        assert_eq!(display_path(""), "");
    }
}

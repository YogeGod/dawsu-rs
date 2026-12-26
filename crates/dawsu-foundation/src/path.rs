//! Path formatting helpers shared across crates.

use std::ops::Range;
use std::path::{Path, PathBuf};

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

/// Strips the `\\?\` prefix only where the rest still names the same file for other programs
/// (`\\?\C:\…` and `\\?\UNC\server\…`, as `fs::canonicalize` gives them). Other verbatim paths
/// (`\\?\Volume{…}\…`) and non-UTF-8 paths come back unchanged, so they still open.
pub fn plain_os_path(path: &Path) -> PathBuf {
    let Some(rest) = path.to_str().and_then(|raw| raw.strip_prefix(r"\\?\")) else {
        return path.to_path_buf();
    };
    let bytes = rest.as_bytes();
    let unc = bytes.get(..4).is_some_and(|b| b.eq_ignore_ascii_case(br"UNC\"));
    if unc || bytes.get(1) == Some(&b':') { PathBuf::from(display_path(path)) } else { path.to_path_buf() }
}

/// Where the difficulty's name is in a file name or window title: between the last `]` and the `[`
/// that opens it. Without such a `[`, the last one counts.
pub fn difficulty_range(name: &str) -> Option<Range<usize>> {
    let close = name.rfind(']')?;
    let mut depth = 0;
    for (at, c) in name[..=close].char_indices().rev() {
        match c {
            ']' => depth += 1,
            '[' if depth == 1 => return Some(at + 1..close),
            '[' => depth -= 1,
            _ => {}
        }
    }
    name[..close].rfind('[').map(|open| open + 1..close)
}

#[cfg(test)]
mod tests {
    use super::{difficulty_range, display_path, plain_os_path};
    use std::path::{Path, PathBuf};

    #[test]
    fn plain_os_path_strips_only_drive_and_unc_verbatim_prefixes() {
        for (raw, expected) in [
            (r"\\?\E:\Map Set", r"E:\Map Set"),
            (r"\\?\UNC\server\share\Map Set", r"\\server\share\Map Set"),
            (r"\\?\unc\server\share\Map Set", r"\\server\share\Map Set"),
            (r"E:\Map Set", r"E:\Map Set"),
            (r"\\server\share\Map Set", r"\\server\share\Map Set"),
            (r"\\?\Volume{1234}\Map Set", r"\\?\Volume{1234}\Map Set"),
            (r"\\?\GLOBALROOT\Device\X", r"\\?\GLOBALROOT\Device\X"),
            ("/tmp/dawsu-practice", "/tmp/dawsu-practice"),
            ("", ""),
        ] {
            assert_eq!(plain_os_path(Path::new(raw)), PathBuf::from(expected), "{raw}");
        }
    }

    #[test]
    fn a_difficulty_name_keeps_its_own_brackets() {
        for (name, difficulty) in [
            ("Artist - Title (Mapper) [Hard].osu", Some("Hard")),
            ("Artist - Title (Mapper) [[4K] Hard].osu", Some("[4K] Hard")),
            ("Artist - Title (Mapper) [Hard [v2]].osu", Some("Hard [v2]")),
            ("map.osu", None),
        ] {
            assert_eq!(difficulty_range(name).map(|range| &name[range]), difficulty, "{name}");
        }
    }

    #[test]
    fn strips_windows_verbatim_and_unc_prefixes() {
        assert_eq!(display_path(r"\\?\E:\Maps\Song\diff.osu"), r"E:\Maps\Song\diff.osu");
        assert_eq!(display_path(r"\\?\UNC\server\share\Songs\diff.osu"), r"\\server\share\Songs\diff.osu");
        assert_eq!(display_path(r"\\?\unc\server\share\diff.osu"), r"\\server\share\diff.osu");
        assert_eq!(display_path(r"\\?\音楽\song.osu"), r"音楽\song.osu");
        assert_eq!(display_path(Path::new(r"\\?\C:\Tools\dawsu.exe")), r"C:\Tools\dawsu.exe");
        assert_eq!(display_path(r"E:\Maps\Song\diff.osu"), r"E:\Maps\Song\diff.osu");
        assert_eq!(display_path("/home/user/Songs/diff.osu"), "/home/user/Songs/diff.osu");
        assert_eq!(display_path(""), "");
    }
}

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
#[path = "../../../tests/crates/dawsu-foundation/unit/path.rs"]
mod tests;

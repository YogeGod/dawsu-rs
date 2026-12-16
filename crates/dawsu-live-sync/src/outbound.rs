//! Outbound `dawsu! -> osu!stable` seek URI builder and OS protocol-handler verification.
//!
//! OS shell execution and Windows registry queries live in `dawsu-application` (which already
//! owns `windows-sys` and `ShellExecuteW`); this module provides pure, auditable formatting and
//! validation helpers with zero arbitrary string interpolation.

/// Maximum timestamp accepted by [`format_osu_edit_uri`] (24 hours in milliseconds).
pub const MAX_OSU_EDIT_MS: u64 = 86_400_000;

/// Maximum combo numbers attached to a single `osu://edit/MM:SS:mmm%20(c1,c2,...)` URI.
/// Larger selections fall back to a plain timestamp seek to keep command-line length bounded.
pub const MAX_OSU_EDIT_SELECTION_COMBOS: usize = 64;

/// Default inbound echo-suppression window after an outbound seek command (250 ms).
pub const OUTBOUND_ECHO_SUPPRESS_NS: i64 = 250_000_000;

/// Inbound echo-suppression window after an outbound Play/Pause toggle (600 ms — covers focus
/// handoff + `tosu`'s default 150 ms `POLL_RATE` so a pre-toggle frame never bounces playback back).
pub const OUTBOUND_PLAY_SUPPRESS_NS: i64 = 600_000_000;

/// Formats a clamped song timestamp in milliseconds as an official `osu://edit/MM:SS:mmm` URI.
///
/// - Non-finite or negative values clamp to `0` (`osu://edit/00:00:000`).
/// - Values above [`MAX_OSU_EDIT_MS`] clamp to `86_400_000` (`osu://edit/1440:00:000`).
/// - Built strictly from integer arithmetic so no shell or URI arguments can be injected.
pub fn format_osu_edit_uri(ms: f64) -> String {
    let clamped_ms: u64 = if !ms.is_finite() || ms <= 0.0 {
        0
    } else if ms >= MAX_OSU_EDIT_MS as f64 {
        MAX_OSU_EDIT_MS
    } else {
        (ms.round() as u64).min(MAX_OSU_EDIT_MS)
    };
    let minutes = clamped_ms / 60_000;
    let seconds = (clamped_ms / 1_000) % 60;
    let millis = clamped_ms % 1_000;
    format!("osu://edit/{minutes:02}:{seconds:02}:{millis:03}")
}

/// Formats an `osu://edit/MM:SS:mmm%20(c1,c2,...)` selection URI when `combos` is non-empty,
/// within [`MAX_OSU_EDIT_SELECTION_COMBOS`], and contains only positive (`>= 1`) combo numbers.
///
/// Preserves the caller's exact combo order (object time order, e.g. `(4,1)` across a New Combo)
/// and percent-encodes the space as `%20` so unquoted Windows registry `%1` handlers never split
/// the argument. Falls back to [`format_osu_edit_uri`] whenever `combos` is empty, oversized, or
/// contains `0`.
pub fn format_osu_edit_selection_uri(ms: f64, combos: &[u32]) -> String {
    use std::fmt::Write as _;

    let base = format_osu_edit_uri(ms);
    if combos.is_empty() || combos.len() > MAX_OSU_EDIT_SELECTION_COMBOS || combos.contains(&0) {
        return base;
    }

    let mut out = String::with_capacity(base.len() + 5 + combos.len() * 4);
    out.push_str(&base);
    out.push_str("%20(");
    for (idx, combo) in combos.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        let _ = write!(&mut out, "{combo}");
    }
    out.push(')');
    out
}

/// Checks whether a Windows `HKCR\osu\shell\open\command` registry value points directly to
/// `osu!stable` (`osu!.exe`) and NOT `osu!lazer` or a wrapper shell.
pub fn command_targets_osu_stable(cmd_line: &str) -> bool {
    let trimmed = cmd_line.trim();
    if trimmed.is_empty() {
        return false;
    }

    let exe = extract_executable_path(trimmed);
    let lower = exe.to_ascii_lowercase();
    if lower.contains("lazer") {
        return false;
    }

    let file_name = lower.rsplit(['\\', '/']).next().unwrap_or("");
    file_name == "osu!.exe"
}

pub fn extract_executable_path(cmd_line: &str) -> &str {
    if let Some(after_quote) = cmd_line.strip_prefix('"') {
        if let Some(end_quote) = after_quote.find('"') {
            return &after_quote[..end_quote];
        }
        return after_quote;
    }

    // Unquoted command line: match up to the first `.exe` followed by end-of-string or whitespace,
    // handling unquoted Windows paths with spaces like `C:\Program Files\osu!\osu!.exe %1`.
    let lower = cmd_line.to_ascii_lowercase();
    let mut search_start = 0;
    while let Some(rel_pos) = lower[search_start..].find(".exe") {
        let end = search_start + rel_pos + 4;
        let next_ok = cmd_line.as_bytes().get(end).is_none_or(|b| b.is_ascii_whitespace());
        if next_ok {
            return &cmd_line[..end];
        }
        search_start = end;
    }

    cmd_line.split_whitespace().next().unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_osu_edit_uri_clamps_and_rounds_safely() {
        assert_eq!(format_osu_edit_uri(0.0), "osu://edit/00:00:000");
        assert_eq!(format_osu_edit_uri(-250.0), "osu://edit/00:00:000");
        assert_eq!(format_osu_edit_uri(f64::NAN), "osu://edit/00:00:000");
        assert_eq!(format_osu_edit_uri(f64::NEG_INFINITY), "osu://edit/00:00:000");
        assert_eq!(format_osu_edit_uri(f64::INFINITY), "osu://edit/00:00:000");
        assert_eq!(format_osu_edit_uri(62_345.6), "osu://edit/01:02:346");
        assert_eq!(format_osu_edit_uri(86_400_000.0), "osu://edit/1440:00:000");
        assert_eq!(format_osu_edit_uri(999_999_999.0), "osu://edit/1440:00:000");
    }

    #[test]
    fn format_osu_edit_selection_uri_preserves_time_order_and_percent_encodes_space() {
        assert_eq!(format_osu_edit_selection_uri(79_982.0, &[1]), "osu://edit/01:19:982%20(1)");
        assert_eq!(format_osu_edit_selection_uri(79_982.0, &[4, 1, 2]), "osu://edit/01:19:982%20(4,1,2)");
        assert_eq!(format_osu_edit_selection_uri(79_982.0, &[]), "osu://edit/01:19:982");
        assert_eq!(format_osu_edit_selection_uri(79_982.0, &[1, 0, 2]), "osu://edit/01:19:982");
        let too_many: Vec<u32> = (1..=(MAX_OSU_EDIT_SELECTION_COMBOS as u32 + 1)).collect();
        assert_eq!(format_osu_edit_selection_uri(79_982.0, &too_many), "osu://edit/01:19:982");
    }

    #[test]
    fn command_targets_osu_stable_accepts_stable_and_rejects_lazer_or_wrappers() {
        assert!(command_targets_osu_stable(r#""C:\Users\alice\AppData\Local\osu!\osu!.exe" "%1""#));
        assert!(command_targets_osu_stable(r#"C:\osu!\osu!.exe %1"#));
        assert!(command_targets_osu_stable(r#"C:\Program Files\osu!\osu!.exe "%1""#));
        assert!(command_targets_osu_stable(r#""D:\Games\OSU!\OSU!.EXE" "%1""#));

        assert!(!command_targets_osu_stable(""));
        assert!(!command_targets_osu_stable(r#""C:\Users\alice\AppData\Local\osulazer\current\osu!.exe" "%1""#));
        assert!(!command_targets_osu_stable(r#""C:\Games\osu!lazer\osu!.exe" "%1""#));
        assert!(!command_targets_osu_stable(r#""C:\Windows\System32\cmd.exe" /c osu!.exe "%1""#));
        assert!(!command_targets_osu_stable(r#""C:\Tools\fake_osu!.exe" "%1""#));
    }
}

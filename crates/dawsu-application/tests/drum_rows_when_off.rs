//! Gate (drum rows read through the Drums view switch): Drum Map Setup's sample preset code must
//! read drum rows through `DrumView::rows_even_when_off`, never through `build_view`,
//! `build_decorated_view` or `Application::drum_row_groups`.
//!
//! Why: Drum Map Setup works from Hitsounds mode too. `build_view` drops `drum_rows` when the
//! Drums view is off, and the app keeps no `drum_row_groups` then. A lookup that goes through
//! either one finds no rows in Hitsounds mode, so Save As, Export and Apply fail or skip lanes
//! (R-I129-S3S4: `drum_view_presets.rs:107` at the time; PR #249 review: Apply by
//! `drum_row_groups` missed merged lanes).
//!
//! The same holds for lane replacement: `Application::lane_members` and
//! `replace_lane_with_staged` must take the drum row groups from their caller, never read
//! `drum_row_groups` themselves. Apply from Hitsounds mode passes groups built by
//! `rows_even_when_off`; a helper that reads the app's (empty) groups replaces only the first
//! lane of an alias row and still reports "Applied 1 of 1" (R-S1:
//! `app_editing.rs:942`, fixed in R-I129-FU2).
//!
//! The check scans the non-test code of the preset modules and the bodies of the lane
//! replacement helpers as text, like `tests/busy_guard.rs`.

use dawsu_test_support::workspace_root;
use std::fs;

/// The Drum Map Setup sample preset modules the gate scans (code before the first `#[cfg(test)]`).
const SCANNED: &[&str] = &[
    "crates/dawsu-application/src/drum_view_presets.rs",
    "crates/dawsu-application/src/drum_preset_jobs.rs",
];

/// Calls that only see drum rows while the Drums view is on.
const FORBIDDEN: &[&str] = &["build_view(", "build_decorated_view(", "drum_row_groups"];

/// Allowed lines: (file, trimmed code of the line, reason). The test fails on an entry whose
/// line is gone, so the list stays honest.
const ALLOWED: &[(&str, &str, &str)] = &[(
    "crates/dawsu-application/src/drum_preset_jobs.rs",
    "let groups = self.drum_row_groups.clone().or(apply_groups);",
    "finish_apply falls back to apply_groups (from rows_even_when_off) when the Drums view is off",
)];

/// `row_lanes` as R-I129-S3S4 first wrote it: the reproduction the gate must catch.
const PRE_FIX_FIXTURE: &str = "    fn row_lanes(&self, app: &Application) -> Vec<RowLane> {\n        let Some(rows) = self.build_view(app, true).and_then(|view| view.drum_rows) else {\n            return Vec::new();\n        };\n    }\n";

/// Lane replacement helpers: (file, start of the signature). Their bodies may not contain any
/// `FORBIDDEN` call, with no exceptions: the drum row groups come in as a parameter.
/// (`replace_lane_sample` is not listed: it replaces the active lane the user sees, and with the
/// Drums view off no row is merged, so the app's groups are right there.)
const LANE_REPLACEMENT_FNS: &[(&str, &str)] = &[
    ("crates/dawsu-application/src/app_editing.rs", "fn lane_members("),
    ("crates/dawsu-application/src/app_editing.rs", "fn replace_lane_with_staged("),
];

/// `lane_members` before R-I129-FU2 (R-S1, `app_editing.rs:940` at `dd3eba6^`): the
/// reproduction the lane replacement scan must catch.
const PRE_FIX_LANE_MEMBERS: &str = "    fn lane_members(&self, lane_row: usize) -> Result<Vec<SampleIdentity>, String> {
        let d = self.document.as_ref().ok_or(\"Open a difficulty first.\")?;
        let lane = d.composer.lanes.get(lane_row).ok_or(\"That lane does not exist.\")?;
        let member_lanes: Vec<SampleIdentity> = self
            .drum_row_groups
            .as_ref()
            .and_then(|g| g.members_for_row(lane_row))
            .map(|rows| {
                rows.iter()
                    .filter_map(|&r| d.composer.lanes.get(r).cloned())
                    .collect::<Vec<_>>()
            })
            .filter(|v| v.len() > 1 && v.contains(lane))
            .unwrap_or_else(|| vec![lane.clone()]);
        if member_lanes
            .iter()
            .any(|l| matches!(l, SampleIdentity::Standard { sound: Sound::Slider(_), .. }))
        {
            return Err(\"Slider body samples are read-only here.\".into());
        }
        Ok(member_lanes)
    }
";

fn read(rel: &str) -> String {
    fs::read_to_string(workspace_root().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

/// The code before the first top-level `#[cfg(test)]`.
fn non_test(src: &str) -> &str {
    src.find("\n#[cfg(test)]").map_or(src, |end| &src[..end])
}

/// Forbidden calls in `src` (labelled `file`) that `ALLOWED` does not list, and the `ALLOWED`
/// entries for `file` that match no line.
fn violations(file: &str, src: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut used = vec![false; ALLOWED.len()];
    for (n, line) in non_test(src).lines().enumerate() {
        // Text in a `//` comment is not a call.
        let code = line.split_once("//").map_or(line, |(code, _)| code).trim();
        let Some(token) = FORBIDDEN.iter().find(|t| code.contains(**t)) else {
            continue;
        };
        match ALLOWED.iter().position(|(f, l, _)| *f == file && *l == code) {
            Some(i) => used[i] = true,
            None => out.push(format!(
                "{file}:{}: `{token}` only sees drum rows while the Drums view is on; use `rows_even_when_off`: {code}",
                n + 1
            )),
        }
    }
    for (i, (f, l, _)) in ALLOWED.iter().enumerate() {
        if *f == file && !used[i] {
            out.push(format!("ALLOWED lists `{l}` in {f}, which is gone: remove it"));
        }
    }
    out
}

/// Forbidden calls in the body of the function whose signature starts with `sig` in `src`
/// (labelled `file`). Panics when the function is gone, so the list stays honest.
fn fn_body_violations(file: &str, src: &str, sig: &str) -> Vec<String> {
    let start = src
        .find(sig)
        .unwrap_or_else(|| panic!("`{sig}` not found in {file}: update LANE_REPLACEMENT_FNS"));
    let end = start + src[start..].find("\n    }").expect("function end");
    let first_line = src[..start].lines().count().max(1);
    let mut out = Vec::new();
    for (n, line) in src[start..end].lines().enumerate() {
        let code = line.split_once("//").map_or(line, |(code, _)| code).trim();
        if let Some(token) = FORBIDDEN.iter().find(|t| code.contains(**t)) {
            out.push(format!(
                "{file}:{}: `{token}` in `{sig}..`: lane replacement must take the drum row groups as a parameter (empty while the Drums view is off): {code}",
                first_line + n
            ));
        }
    }
    out
}

#[test]
fn lane_replacement_takes_drum_row_groups_from_its_caller() {
    let found: Vec<String> = LANE_REPLACEMENT_FNS
        .iter()
        .flat_map(|(file, sig)| fn_body_violations(file, &read(file), sig))
        .collect();
    assert!(
        found.is_empty(),
        "Lane replacement reads drum rows only from app state:\n{}",
        found.join("\n")
    );
}

#[test]
fn the_gate_catches_the_r_s1_bug() {
    let found = fn_body_violations(
        "crates/dawsu-application/src/app_editing.rs",
        PRE_FIX_LANE_MEMBERS,
        "fn lane_members(",
    );
    assert!(
        found.iter().any(|v| v.contains("`drum_row_groups`")),
        "the pre-fix lane_members must be flagged: {found:?}"
    );
}

#[test]
fn drum_map_setup_reads_drum_rows_even_when_the_drums_view_is_off() {
    let found: Vec<String> = SCANNED.iter().flat_map(|file| violations(file, &read(file))).collect();
    assert!(
        found.is_empty(),
        "Drum Map Setup reads drum rows through the Drums view switch:\n{}",
        found.join("\n")
    );
}

#[test]
fn rows_even_when_off_builds_the_rows_with_the_view_forced_on() {
    let src = read("crates/dawsu-application/src/drum_view.rs");
    let start = src
        .find("fn rows_even_when_off(")
        .expect("`rows_even_when_off` not found in drum_view.rs: update the gate");
    let body = &src[start..start + src[start..].find("\n    }").expect("function end")];
    assert!(
        body.contains("build_view_with(app, true, true)"),
        "rows_even_when_off must build the view with even_when_off = true:\n{body}"
    );
}

#[test]
fn the_gate_catches_the_r_i129_s3s4_bug() {
    let found = violations("crates/dawsu-application/src/drum_view_presets.rs", PRE_FIX_FIXTURE);
    assert!(
        found.iter().any(|v| v.contains("`build_view(`")),
        "the pre-fix row_lanes must be flagged: {found:?}"
    );
}

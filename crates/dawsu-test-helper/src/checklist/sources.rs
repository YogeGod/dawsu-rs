//! The sources of the checklist as pure text parsers (plan 3.6): a diff of the plain test steps
//! file (`docs/testing/what-to-test.md`), a `CHANGELOG.md` diff, commit subjects, and agent
//! run-log entries. Git and the file system are in [`super::builder`].

use super::normalise;
use std::collections::HashSet;

/// One numbered step found in a run log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    /// The numbered line, without its number.
    pub text: String,
    /// The lines under it (sub-bullets and continuation lines), one per line.
    pub detail: String,
}

/// What one run-log entry gave.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunLog {
    pub steps: Vec<Step>,
    /// Headings that name "manual" but gave no numbered step (heading drift; shown in the tab).
    pub unmatched: Vec<String>,
}

/// The bullets a unified diff of `CHANGELOG.md` adds. A `+- ` line counts only when no `-- `
/// line with the same [`normalise`]d text is in the same diff, so a moved bullet is not new.
pub fn changelog_bullets(diff: &str) -> Vec<String> {
    let mut added = Vec::new();
    let mut removed = HashSet::new();
    for line in diff.lines().map(|l| l.trim_end_matches('\r')) {
        if line.starts_with("+++") || line.starts_with("---") {
            continue;
        }
        let (sign, rest) = match line.split_at_checked(1) {
            Some((s @ ("+" | "-"), rest)) => (s, rest),
            _ => continue,
        };
        let Some(text) = bullet(rest) else { continue };
        if sign == "+" {
            added.push(text.to_owned());
        } else {
            removed.insert(normalise(text));
        }
    }
    let mut seen = HashSet::new();
    added.into_iter().filter(|t| !removed.contains(&normalise(t)) && seen.insert(normalise(t))).collect()
}

/// The `## <Area>` heading text of a line, or `None` (`#` and `###` are not areas).
fn area_heading(line: &str) -> Option<&str> {
    heading(line).filter(|(level, _)| *level == 2).map(|(_, text)| text)
}

/// The steps a full-context diff of the steps file adds: `(area, text)` for every top-level
/// `- ` bullet on a `+` line, with the `## <Area>` heading it sits under (empty before the first
/// one). The diff must carry the whole file as context (`git diff --unified=<large>`) so every
/// added line sees its heading. A bullet whose exact text is also removed in the same diff moved
/// (another area, or another place in its area); it is not new. Every edited bullet is new.
pub fn added_steps(diff: &str) -> Vec<(String, String)> {
    let mut added = Vec::new();
    let mut removed = HashSet::new();
    let mut area = String::new();
    let mut in_hunk = false;
    for line in diff.lines().map(|l| l.trim_end_matches('\r')) {
        if line.starts_with("diff ") {
            in_hunk = false;
            area.clear();
            continue;
        }
        if line.starts_with("@@") {
            in_hunk = true;
            continue;
        }
        if !in_hunk {
            continue;
        }
        let (sign, rest) = match line.split_at_checked(1) {
            Some((s @ (" " | "+" | "-"), rest)) => (s, rest),
            _ => continue,
        };
        if sign != "-"
            && let Some(title) = area_heading(rest)
        {
            title.clone_into(&mut area);
            continue;
        }
        let Some(text) = rest.strip_prefix("- ").map(str::trim).filter(|t| !t.is_empty()) else { continue };
        match sign {
            "+" => added.push((area.clone(), text.to_owned())),
            "-" => {
                removed.insert(text.to_owned());
            }
            _ => {}
        }
    }
    // Only the exact text counts as moved: an edit, even one that only changes case or a full
    // stop, is a new step in its new wording.
    let mut seen = HashSet::new();
    added.into_iter().filter(|(_, t)| !removed.contains(t) && seen.insert(normalise(t))).collect()
}

/// The `## <Area>` headings of the steps file, in file order, each once.
pub fn step_areas(text: &str) -> Vec<String> {
    let mut areas: Vec<String> = Vec::new();
    for title in text.lines().map(|l| l.trim_end_matches('\r')).filter_map(area_heading) {
        if !title.is_empty() && !areas.iter().any(|a| a == title) {
            areas.push(title.to_owned());
        }
    }
    areas
}

/// The text of a Markdown bullet line (`- x` or `* x`, any indent), or `None`.
fn bullet(line: &str) -> Option<&str> {
    let trimmed = line.trim_start();
    let text = trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix("* "))?.trim();
    (!text.is_empty()).then_some(text)
}

/// True for a `feat` or `fix` subject: `feat: x`, `fix(scope): x`, `feat!: x`.
pub fn is_feat_or_fix(subject: &str) -> bool {
    let Some((head, _)) = subject.split_once(':') else { return false };
    let head = head.trim_end_matches('!');
    let kind = match head.split_once('(') {
        Some((kind, scope)) if scope.ends_with(')') => kind,
        Some(_) => return false,
        None => head,
    };
    kind.eq_ignore_ascii_case("feat") || kind.eq_ignore_ascii_case("fix")
}

/// True for a heading that holds manual test steps: it names "manual test" or "manual check".
pub fn is_manual_heading(heading: &str) -> bool {
    let lower = heading.to_lowercase();
    lower.contains("manual test") || lower.contains("manual check")
}

/// A Markdown heading: `(level, text)`.
fn heading(line: &str) -> Option<(usize, &str)> {
    let level = line.bytes().take_while(|b| *b == b'#').count();
    let rest = &line[level..];
    (level > 0 && (rest.is_empty() || rest.starts_with(' '))).then(|| (level, rest.trim()))
}

/// A numbered list line (`1. x` or `1) x`, up to 3 spaces of indent): its text.
fn numbered(line: &str) -> Option<&str> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    if indent > 3 {
        return None;
    }
    let rest = &line[indent..];
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 {
        return None;
    }
    let rest = rest[digits..].strip_prefix('.').or_else(|| rest[digits..].strip_prefix(')'))?;
    rest.starts_with([' ', '\t']).then(|| rest.trim())
}

/// The numbered steps under every `##`/`###` heading that names "manual test" or "manual check"
/// (case-insensitive). A section ends at the next heading of the same or a higher level. Lines
/// indented under a step, or bullets right under it, become its detail; a plain paragraph ends it.
pub fn parse_run_log(text: &str) -> RunLog {
    let mut out = RunLog::default();
    // The open section: its level, heading and how many steps it gave.
    let mut section: Option<(usize, String, usize)> = None;
    let mut in_step = false;
    let mut in_fence = false;
    let close = |section: &mut Option<(usize, String, usize)>, out: &mut RunLog| {
        if let Some((_, heading, 0)) = section.take() {
            out.unmatched.push(heading);
        }
    };
    for line in text.lines().map(|l| l.trim_end_matches('\r')) {
        if line.trim_start().starts_with("```") {
            in_fence = !in_fence;
        }
        if !in_fence && let Some((level, title)) = heading(line) {
            if section.as_ref().is_some_and(|(open, _, _)| level <= *open) {
                close(&mut section, &mut out);
            }
            in_step = false;
            if section.is_none() && (2..=3).contains(&level) {
                if is_manual_heading(title) {
                    section = Some((level, title.to_owned(), 0));
                } else if title.to_lowercase().contains("manual") {
                    out.unmatched.push(title.to_owned());
                }
            }
            continue;
        }
        let Some((_, _, count)) = section.as_mut() else { continue };
        if let Some(step) = numbered(line).filter(|_| !in_fence) {
            out.steps.push(Step { text: step.to_owned(), detail: String::new() });
            *count += 1;
            in_step = true;
        } else if line.trim().is_empty() {
            // A blank line inside a step's sub-list keeps the step open.
        } else if in_step && (line.starts_with([' ', '\t']) || bullet(line).is_some() || in_fence) {
            let step = out.steps.last_mut().expect("in a step");
            if !step.detail.is_empty() {
                step.detail.push('\n');
            }
            step.detail.push_str(line.trim());
        } else {
            in_step = false;
        }
    }
    close(&mut section, &mut out);
    out
}

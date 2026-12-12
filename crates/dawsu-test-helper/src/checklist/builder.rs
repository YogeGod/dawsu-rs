//! `dawsu-helper checklist build` (plan 3.6): reads git and the run-log folder, merges with the
//! current list and the owner's ticks, writes `checklist.json`, then appends to `builds.json`.
//!
//! The anchor is the last `builds.json` entry. Commits come from `git log <prev>..HEAD`, or,
//! when `<prev>` is not an ancestor of HEAD (a branch switch, a squash merge, a deleted
//! branch), from `git log --since=<prev time>`. The first build has no anchor and uses the last
//! [`FIRST_BUILD_COMMITS`] commits.
//!
//! The plain test steps come from [`STEPS_FILE`]: the bullets added since the last build's
//! commit, or every bullet on the first build and when that commit is gone.

use super::sources::{added_steps, changelog_bullets, is_feat_or_fix, parse_run_log, step_areas};
use super::{BuildEntry, Builds, Checklist, Item, Source, Ticks, build_key, merge};
use crate::mailbox::HelperDirs;
use dawsu_foundation::digest::sha256_hex;
use std::fs;
use std::path::Path;
use std::process::Command;

/// Commits looked at when there is no earlier test build.
pub const FIRST_BUILD_COMMITS: usize = 20;
/// Git's empty tree: the CHANGELOG base when no older commit is known.
const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
const CHANGELOG: &str = "CHANGELOG.md";
/// The plain test steps file (repo-relative): `## <Area>` headings, one `- ` bullet per step.
pub const STEPS_FILE: &str = "docs/testing/what-to-test.md";
/// Context lines asked of `git diff` for the steps file, so every added line sees its heading.
const WHOLE_FILE_CONTEXT: &str = "--unified=1000000";

/// What `checklist build` needs.
pub struct BuildInput<'a> {
    pub repo: &'a Path,
    /// `<vault>\agents\runs`; `None` skips run logs.
    pub runs: Option<&'a Path>,
    pub dirs: &'a HelperDirs,
    /// The build id the script embedded (`<sha>` or `<sha>-dirty`); `None`: worked out here.
    pub build: Option<String>,
    pub now_ms: u64,
}

/// What `checklist build` did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BuildReport {
    pub key: String,
    /// Same commit and working tree as the last build: the list was kept, `builds.json` not touched.
    pub same_build: bool,
    /// `<prev>` was not an ancestor of HEAD, so commits came from `--since`.
    pub since_fallback: bool,
    /// New plain test steps.
    pub steps: usize,
    pub changelog: usize,
    pub commits: usize,
    pub run_logs: usize,
    /// Items from an earlier build in the new list.
    pub carried: usize,
    pub total: usize,
    pub unmatched: usize,
}

/// The working tree as git sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tree {
    pub head: String,
    pub short: String,
    pub dirty: bool,
    /// Empty for a clean tree.
    pub fingerprint: String,
}

impl Tree {
    /// The build id as `tools/make-test-build.ps1` sets it: `<short>` or `<short>-dirty`.
    pub fn build_id(&self) -> String {
        if self.dirty { format!("{}-dirty", self.short) } else { self.short.clone() }
    }
}

fn git_raw(repo: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let out = Command::new("git")
        .arg("--no-pager")
        .arg("-C")
        .arg(repo)
        .args(["-c", "core.quotepath=off"])
        .args(args)
        .output()
        .map_err(|e| format!("git could not be started: {e}"))?;
    if out.status.success() { Ok(out.stdout) } else { Err(format!("git {} failed: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim())) }
}

fn git(repo: &Path, args: &[&str]) -> Result<String, String> {
    git_raw(repo, args).map(|b| String::from_utf8_lossy(&b).into_owned())
}

fn git_ok(repo: &Path, args: &[&str]) -> bool {
    git_raw(repo, args).is_ok()
}

/// HEAD, dirty or not, and the working-tree fingerprint of a dirty tree: the SHA-256 of
/// `git diff HEAD --binary` plus the names and sizes of untracked files.
pub fn tree(repo: &Path) -> Result<Tree, String> {
    let head = git(repo, &["rev-parse", "HEAD"])?.trim().to_owned();
    let short = git(repo, &["rev-parse", "--short", "HEAD"])?.trim().to_owned();
    let dirty = !git(repo, &["status", "--porcelain"])?.trim().is_empty();
    let fingerprint = if dirty { fingerprint(repo)? } else { String::new() };
    Ok(Tree { head, short, dirty, fingerprint })
}

fn fingerprint(repo: &Path) -> Result<String, String> {
    let mut bytes = git_raw(repo, &["diff", "HEAD", "--binary", "--no-color", "--no-ext-diff"])?;
    let untracked = git_raw(repo, &["ls-files", "--others", "--exclude-standard", "-z"])?;
    for name in untracked.split(|b| *b == 0).filter(|n| !n.is_empty()) {
        let size = fs::metadata(repo.join(String::from_utf8_lossy(name).as_ref())).map_or(0, |m| m.len());
        bytes.extend_from_slice(b"\n?? ");
        bytes.extend_from_slice(name);
        bytes.extend_from_slice(format!(" {size}").as_bytes());
    }
    Ok(sha256_hex(&bytes))
}

/// `--since` / `--before` value for a Unix time (git reads `@<secs> +0000`).
fn git_time(secs: u64) -> String {
    format!("@{secs} +0000")
}

/// One commit: `(short id, subject)` of a `feat`/`fix` commit.
fn commits(repo: &Path, range: &[&str]) -> Result<Vec<(String, String)>, String> {
    let mut args = vec!["log", "--no-merges", "--no-color", "--format=%h%x09%s"];
    args.extend_from_slice(range);
    let text = git(repo, &args)?;
    Ok(text.lines().filter_map(|l| l.split_once('\t')).filter(|(_, s)| is_feat_or_fix(s)).map(|(h, s)| (h.to_owned(), s.to_owned())).collect())
}

/// Where the new items start.
struct Anchor {
    /// The last build's commit; `None` on the first build.
    commit: Option<String>,
    /// The last build's time (or, on the first build, the oldest looked-at commit's), Unix seconds.
    secs: u64,
}

/// The `feat`/`fix` commits since the anchor, and whether `--since` was used.
fn new_commits(repo: &Path, anchor: &Anchor) -> Result<(Vec<(String, String)>, bool), String> {
    match &anchor.commit {
        Some(prev) if git_ok(repo, &["merge-base", "--is-ancestor", prev, "HEAD"]) => Ok((commits(repo, &[&format!("{prev}..HEAD")])?, false)),
        Some(_) => Ok((commits(repo, &[&format!("--since={}", git_time(anchor.secs)), "HEAD"])?, true)),
        None => Ok((commits(repo, &["-n", &FIRST_BUILD_COMMITS.to_string(), "HEAD"])?, false)),
    }
}

/// The first build: the parent of the oldest of the last [`FIRST_BUILD_COMMITS`] commits (or
/// none when the history is shorter) and that oldest commit's time.
fn first_anchor(repo: &Path) -> Result<Anchor, String> {
    let text = git(repo, &["log", "--no-merges", "-n", &FIRST_BUILD_COMMITS.to_string(), "--format=%H%x09%ct", "HEAD"])?;
    let Some((oldest, secs)) = text.lines().last().and_then(|l| l.split_once('\t')) else {
        return Ok(Anchor { commit: None, secs: 0 });
    };
    let parent = format!("{oldest}^");
    let commit = git_ok(repo, &["rev-parse", "--verify", "-q", &parent]).then_some(parent);
    Ok(Anchor { commit, secs: secs.trim().parse().unwrap_or(0) })
}

/// The CHANGELOG bullets added since the anchor; for a dirty build, against the working tree.
fn new_bullets(repo: &Path, anchor: &Anchor, dirty: bool) -> Result<Vec<String>, String> {
    let base = match &anchor.commit {
        // A first build with a short history: every bullet is new.
        None => EMPTY_TREE.to_owned(),
        Some(c) if git_ok(repo, &["cat-file", "-e", &format!("{c}^{{commit}}")]) => c.clone(),
        // The old commit is gone (a deleted branch): the newest commit before that build.
        Some(_) => {
            let before = git(repo, &["rev-list", "-1", &format!("--before={}", git_time(anchor.secs)), "HEAD"])?.trim().to_owned();
            if before.is_empty() { EMPTY_TREE.to_owned() } else { before }
        }
    };
    let mut args = vec!["diff", "-U0", "--no-color", "--no-ext-diff", base.as_str()];
    if !dirty {
        args.push("HEAD");
    }
    args.extend(["--", CHANGELOG]);
    Ok(changelog_bullets(&git(repo, &args)?))
}

/// The plain steps added to [`STEPS_FILE`] since `prev` (the last build's commit); every step
/// when there is no last build, or its commit is gone or not an ancestor of HEAD (a sibling
/// branch: a diff against it would also count that branch's differences). For a dirty build,
/// against the working tree.
fn new_steps(repo: &Path, prev: Option<&str>, dirty: bool, build: &str) -> Result<Vec<Item>, String> {
    let base = match prev {
        Some(c) if git_ok(repo, &["merge-base", "--is-ancestor", c, "HEAD"]) => c,
        _ => EMPTY_TREE,
    };
    let mut args = vec!["diff", WHOLE_FILE_CONTEXT, "--no-color", "--no-ext-diff", base];
    if !dirty {
        args.push("HEAD");
    }
    args.extend(["--", STEPS_FILE]);
    Ok(added_steps(&git(repo, &args)?).iter().map(|(area, text)| Item::step(area, text, build)).collect())
}

/// The `## <Area>` headings of [`STEPS_FILE`] as it is now (the working tree is HEAD for a clean
/// build); none when there is no such file.
fn areas_now(repo: &Path) -> Vec<String> {
    fs::read_to_string(repo.join(STEPS_FILE)).map(|t| step_areas(&t)).unwrap_or_default()
}

/// The numbered steps of every run-log entry changed after `since_secs` (file time), or in a
/// folder dated after that day. Each step is labelled with its folder name.
pub fn run_log_items(runs: &Path, since_secs: u64, build: &str) -> Result<(Vec<Item>, Vec<String>), String> {
    let mut items = Vec::new();
    let mut unmatched = Vec::new();
    let since_day = since_secs / 86_400;
    let mut folders = Vec::new();
    for entry in fs::read_dir(runs).map_err(|e| format!("{} could not be read: {e}", dawsu_foundation::display_path(runs)))?.flatten() {
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            folders.push(entry.path());
        }
    }
    folders.sort();
    for folder in folders {
        let name = folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let later_day = folder_day(&name).is_some_and(|d| d > since_day);
        let Ok(entries) = fs::read_dir(&folder) else { continue };
        let mut files: Vec<_> = entries.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_file())).map(|e| e.path()).collect();
        files.retain(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("md")));
        files.sort();
        for file in files {
            // Live metadata, never `DirEntry::metadata()` (NTFS `$I30` cache, repo rule).
            let changed = fs::metadata(&file).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs());
            if !later_day && changed.is_none_or(|secs| secs <= since_secs) {
                continue;
            }
            let Ok(text) = fs::read_to_string(&file) else { continue };
            let log = parse_run_log(&text);
            items.extend(log.steps.iter().map(|s| Item::new(Source::RunLog, &name, &s.text, &s.detail, build)));
            let file_name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            unmatched.extend(log.unmatched.into_iter().map(|h| format!("{name}/{file_name}: {h}")));
        }
    }
    Ok((items, unmatched))
}

/// Days since 1970-01-01 of a folder named `YYYY-MM-DD-...`.
fn folder_day(name: &str) -> Option<u64> {
    let date = name.get(..10)?;
    let mut parts = date.split('-');
    let (y, m, d): (i64, i64, i64) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Howard Hinnant's days-from-civil.
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    u64::try_from(era * 146_097 + doe - 719_468).ok()
}

/// Builds the list, writes `checklist.json`, then (for a new build) appends to `builds.json`.
pub fn build(input: &BuildInput<'_>) -> Result<BuildReport, String> {
    let tree = tree(input.repo)?;
    let id = input.build.clone().unwrap_or_else(|| tree.build_id());
    let key = build_key(&id, &tree.fingerprint);
    let builds = Builds::load(&input.dirs.builds())?;
    let current = Checklist::load(&input.dirs.checklist())?;
    let ticks = Ticks::load(&input.dirs.ticks());
    let prev = builds.last().cloned();
    let same_build = prev.as_ref().is_some_and(|p| p.commit == tree.head && p.build == id && p.fingerprint == tree.fingerprint)
        && current.as_ref().is_some_and(|c| c.build == key);
    let anchor = match &prev {
        Some(p) => Anchor { commit: Some(p.commit.clone()), secs: p.time_ms / 1000 },
        None => first_anchor(input.repo)?,
    };
    let mut report = BuildReport { key: key.clone(), same_build, ..BuildReport::default() };
    let mut fresh = Vec::new();
    if !same_build {
        let steps = new_steps(input.repo, prev.as_ref().map(|p| p.commit.as_str()), tree.dirty, &key)?;
        report.steps = steps.len();
        fresh.extend(steps);
        let bullets = new_bullets(input.repo, &anchor, tree.dirty)?;
        report.changelog = bullets.len();
        fresh.extend(bullets.iter().map(|b| Item::new(Source::Changelog, CHANGELOG, b, "", &key)));
        let (commits, since) = new_commits(input.repo, &anchor)?;
        report.since_fallback = since;
        report.commits = commits.len();
        fresh.extend(commits.iter().map(|(h, s)| Item::new(Source::Commit, h.as_str(), s, "", &key)));
    }
    let mut unmatched = Vec::new();
    if let Some(runs) = input.runs {
        let (steps, headings) = run_log_items(runs, anchor.secs, &key)?;
        report.run_logs = steps.len();
        fresh.extend(steps);
        unmatched = headings;
    }
    let mut list = merge(current.as_ref(), &ticks, fresh, &key, same_build, unmatched, input.now_ms);
    list.areas = areas_now(input.repo);
    report.carried = list.items.iter().filter(|i| list.is_earlier(i)).count();
    report.total = list.items.len();
    report.unmatched = list.unmatched.len();
    // The list first: a rerun after a failure between the two writes gives the same list.
    list.save(&input.dirs.checklist()).map_err(|e| e.to_string())?;
    if !same_build {
        let entry = BuildEntry { build: id, commit: tree.head, fingerprint: tree.fingerprint, time_ms: input.now_ms };
        builds.append(entry, &input.dirs.builds()).map_err(|e| e.to_string())?;
    }
    Ok(report)
}

#[cfg(test)]
mod tests;

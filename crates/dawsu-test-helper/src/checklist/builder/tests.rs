//! `checklist build` against real git repos in scratch folders (git must be on PATH).

use super::*;
use crate::checklist::{Checklist, Mark, Source, Ticks};
use dawsu_test_support::Scratch;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, UNIX_EPOCH};

const FIXTURES: &str = "tests/fixtures/run-logs/2026-11-27-main-enduser-review";
/// A fixed "now" well after the fixture commits, in Unix seconds.
const NOW: u64 = 1_800_000_000;

struct Repo {
    _scratch: Scratch,
    dir: PathBuf,
    runs: PathBuf,
    dirs: HelperDirs,
}

fn run_git(dir: &Path, args: &[&str], secs: u64) {
    let date = format!("@{secs} +0000");
    let out = Command::new("git").arg("-C").arg(dir).args(args).env("GIT_AUTHOR_DATE", &date).env("GIT_COMMITTER_DATE", &date).output().expect("git on PATH");
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

fn repo(name: &str) -> Repo {
    let scratch = Scratch::new(name);
    let dir = scratch.path("repo");
    fs::create_dir_all(&dir).unwrap();
    run_git(&dir, &["init", "-q", "-b", "main"], NOW);
    for (k, v) in [("user.name", "t"), ("user.email", "t@example.invalid"), ("commit.gpgsign", "false"), ("core.autocrlf", "false")] {
        run_git(&dir, &["config", k, v], NOW);
    }
    let runs = scratch.path("runs");
    fs::create_dir_all(&runs).unwrap();
    let dirs = HelperDirs::new(scratch.path("test-helper"));
    dirs.ensure().unwrap();
    Repo { _scratch: scratch, dir, runs, dirs }
}

impl Repo {
    fn commit(&self, file: &str, text: &str, subject: &str, secs: u64) {
        fs::write(self.dir.join(file), text).unwrap();
        run_git(&self.dir, &["add", "-A"], secs);
        run_git(&self.dir, &["commit", "-q", "-m", subject], secs);
    }

    /// Commits `docs/testing/what-to-test.md` with `text`.
    fn commit_steps(&self, text: &str, subject: &str, secs: u64) {
        fs::create_dir_all(self.dir.join("docs/testing")).unwrap();
        self.commit(STEPS_FILE, text, subject, secs);
    }

    fn build(&self, now: u64) -> BuildReport {
        let input = BuildInput { repo: &self.dir, runs: Some(&self.runs), dirs: &self.dirs, build: None, now_ms: now * 1000 };
        build(&input).unwrap()
    }

    fn list(&self) -> Checklist {
        Checklist::load(&self.dirs.checklist()).unwrap().expect("checklist.json written")
    }

    fn builds(&self) -> Vec<BuildEntry> {
        Builds::load(&self.dirs.builds()).unwrap().builds
    }

    fn head(&self) -> String {
        git(&self.dir, &["rev-parse", "HEAD"]).unwrap().trim().to_owned()
    }

    /// Copies one fixture run log into `runs\<folder>\` with its file time set to `secs`.
    fn run_log(&self, folder: &str, fixture: &str, secs: u64) {
        let text = fs::read(dawsu_test_support::workspace_root().join("crates/dawsu-test-helper").join(FIXTURES).join(fixture)).unwrap();
        self.write_run_log(folder, fixture, &text, secs);
    }

    fn write_run_log(&self, folder: &str, file: &str, text: &[u8], secs: u64) {
        let dir = self.runs.join(folder);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(file);
        fs::write(&path, text).unwrap();
        fs::File::options().write(true).open(&path).unwrap().set_modified(UNIX_EPOCH + Duration::from_secs(secs)).unwrap();
    }
}

fn texts(list: &Checklist, source: Source) -> Vec<String> {
    list.items.iter().filter(|i| i.source == source).map(|i| i.text.clone()).collect()
}

/// Only the items new in this build (not carried over from an earlier one).
fn new_texts(list: &Checklist, source: Source) -> Vec<String> {
    list.items.iter().filter(|i| i.source == source && !list.is_earlier(i)).map(|i| i.text.clone()).collect()
}

#[test]
fn the_first_build_takes_all_three_sources_and_records_the_build_after_the_list() {
    let r = repo("checklist-first");
    r.commit("CHANGELOG.md", "# Changelog\n\n## Unreleased\n\n- **Old:** first bullet.\n", "feat: first feature", NOW - 7200);
    r.commit("a.txt", "a", "docs: not a feature", NOW - 7000);
    r.commit(
        "CHANGELOG.md",
        "# Changelog\n\n## Unreleased\n\n- **New:** W toggles whistle.\n- **Old:** first bullet.\n",
        "fix(app): keep the playhead",
        NOW - 6800,
    );
    r.run_log("2026-11-27-main-enduser-review", "010137-ready-review-plan1-slice7-gemini-pro-orchestrator-neon.md", NOW - 3600);
    r.run_log("2026-11-27-main-enduser-review", "014740-plan1-slice11-claude-opus-5-5.md", NOW - 3600);
    r.run_log("2026-11-28-old", "011726-ready-review-plan1-slice8-gemini-pro-orchestrator-neon.md", NOW - 90_000);

    let report = r.build(NOW);
    let list = r.list();
    assert_eq!(texts(&list, Source::Changelog), ["New: W toggles whistle.", "Old: first bullet."], "a short history has no older base");
    assert_eq!(texts(&list, Source::Commit), ["fix(app): keep the playhead", "feat: first feature"]);
    let steps: Vec<&crate::checklist::Item> = list.items.iter().filter(|i| i.source == Source::RunLog).collect();
    assert_eq!(steps.len(), 3, "only run logs changed after the oldest looked-at commit");
    assert!(steps.iter().all(|i| i.label == "2026-11-27-main-enduser-review"), "each step shows its folder");
    assert_eq!(list.unmatched.len(), 1, "{:?}", list.unmatched);
    assert!(list.unmatched[0].starts_with("2026-11-27-main-enduser-review/014740-plan1-slice11-claude-opus-5-5.md: Handoff: manual check"));
    assert_eq!((report.changelog, report.commits, report.run_logs, report.carried), (2, 2, 3, 0));
    assert!(list.items.iter().all(|i| i.build == list.build));
    let builds = r.builds();
    assert_eq!(builds.len(), 1);
    assert_eq!(builds[0].commit, r.head());
    assert_eq!(builds[0].time_ms, NOW * 1000);
    assert!(builds[0].fingerprint.is_empty() && !builds[0].build.ends_with("-dirty"));
}

#[test]
fn dedupe_keeps_one_step_when_a_review_entry_repeats_the_builder_entry() {
    let r = repo("checklist-dedupe");
    r.commit("a.txt", "a", "feat: a", NOW - 7200);
    let builder = b"## Manual test\n\n1. Open a copied map.\n2. Press W on a selected hit.\n";
    let review = b"## Manual Test Scenarios\n\n1. **Open a copied map**\n2. Save and reopen\n";
    r.write_run_log("2026-12-11-x", "100000-builder-opus.md", builder, NOW - 60);
    r.write_run_log("2026-12-11-x", "110000-reviewer-opus.md", review, NOW - 60);
    r.build(NOW);
    assert_eq!(texts(&r.list(), Source::RunLog), ["Open a copied map.", "Press W on a selected hit.", "Save and reopen"]);
}

#[test]
fn a_same_commit_rebuild_keeps_the_list_adds_new_run_log_steps_and_writes_no_build_entry() {
    let r = repo("checklist-same");
    r.commit("a.txt", "a", "feat: a", NOW - 7200);
    r.write_run_log("2026-12-11-x", "100000-a.md", b"## Manual test\n\n1. Open a map\n2. Save it\n", NOW - 60);
    r.build(NOW);
    let first = r.list();
    let mut ticks = Ticks::default();
    ticks.set_mark(first.items.iter().find(|i| i.text == "Save it").unwrap(), Some(Mark::Passed), "", "");
    ticks.save(&r.dirs.ticks()).unwrap();
    r.write_run_log("2026-12-11-x", "120000-b.md", b"## Manual test\n\n1. Undo twice\n", NOW + 60);

    let report = r.build(NOW + 120);
    assert!(report.same_build);
    let list = r.list();
    assert_eq!(list.items.iter().map(|i| i.text.as_str()).collect::<Vec<_>>(), ["feat: a", "Open a map", "Save it", "Undo twice"]);
    assert_eq!(list.build, first.build);
    assert_eq!(r.builds().len(), 1, "no new builds.json entry for the same build");
}

#[test]
fn a_new_commit_carries_unticked_items_as_earlier_and_drops_ticked_ones() {
    let r = repo("checklist-carry");
    r.commit("a.txt", "a", "feat: first", NOW - 7200);
    r.write_run_log("2026-12-11-x", "100000-a.md", b"## Manual test\n\n1. Open a map\n2. Save it\n", NOW - 60);
    r.build(NOW);
    let first = r.list();
    let mut ticks = Ticks::default();
    ticks.set_mark(first.items.iter().find(|i| i.text == "Save it").unwrap(), Some(Mark::Passed), "", "");
    ticks.save(&r.dirs.ticks()).unwrap();
    r.commit("b.txt", "b", "fix: second", NOW + 100);

    let report = r.build(NOW + 200);
    assert!(!report.same_build);
    let list = r.list();
    let shown: Vec<(&str, bool)> = list.items.iter().map(|i| (i.text.as_str(), list.is_earlier(i))).collect();
    assert_eq!(shown, [("fix: second", false), ("feat: first", true), ("Open a map", true)]);
    assert_eq!(report.carried, 2);
    assert_eq!(r.builds().len(), 2);
}

#[test]
fn a_previous_build_that_is_not_an_ancestor_falls_back_to_since() {
    let r = repo("checklist-since");
    r.commit("a.txt", "a", "feat: on main 1", NOW - 7200);
    let a = r.head();
    r.commit("b.txt", "b", "feat: on main 2", NOW - 7000);
    r.build(NOW - 6000);
    run_git(&r.dir, &["checkout", "-q", "-b", "other", &a], NOW);
    r.commit("c.txt", "c", "feat: on other, before that build", NOW - 6500);
    r.commit("d.txt", "d", "fix: on other, after that build", NOW - 5000);

    let report = r.build(NOW);
    assert!(report.since_fallback);
    assert_eq!(new_texts(&r.list(), Source::Commit), ["fix: on other, after that build"], "`prev..HEAD` would also list the older commit");
    assert_eq!(report.commits, 1);
}

#[test]
fn a_previous_commit_that_no_longer_exists_falls_back_to_since_for_commits_and_changelog() {
    let r = repo("checklist-gone");
    r.commit("CHANGELOG.md", "- Old bullet\n", "feat: old", NOW - 7200);
    r.commit("CHANGELOG.md", "- Old bullet\n- New bullet\n", "fix: new", NOW - 5000);
    let gone = BuildEntry {
        build: "1234567".into(),
        commit: "1234567890abcdef1234567890abcdef12345678".into(),
        fingerprint: String::new(),
        time_ms: (NOW - 6000) * 1000,
    };
    Builds::default().append(gone, &r.dirs.builds()).unwrap();

    let report = r.build(NOW);
    assert!(report.since_fallback);
    let list = r.list();
    assert_eq!(texts(&list, Source::Commit), ["fix: new"]);
    assert_eq!(texts(&list, Source::Changelog), ["New bullet"], "diffed against the newest commit before that build");
}

#[test]
fn two_different_dirty_states_get_different_fingerprints() {
    let r = repo("checklist-fingerprint");
    r.commit("a.txt", "a", "feat: a", NOW - 7200);
    let clean = tree(&r.dir).unwrap();
    assert!(!clean.dirty && clean.fingerprint.is_empty());
    assert_eq!(clean.build_id(), clean.short);
    let mut seen = Vec::new();
    for change in [("a.txt", "b"), ("a.txt", "c"), ("new.txt", "x"), ("new.txt", "xy")] {
        fs::write(r.dir.join(change.0), change.1).unwrap();
        let t = tree(&r.dir).unwrap();
        assert!(t.dirty);
        assert_eq!(t.build_id(), format!("{}-dirty", t.short));
        assert!(!seen.contains(&t.fingerprint), "{change:?} gave a fingerprint seen before");
        seen.push(t.fingerprint);
    }
}

/// `(area, text, earlier)` of the plain steps, in list order.
fn steps(list: &Checklist) -> Vec<(String, String, bool)> {
    list.items.iter().filter(|i| i.source == Source::Steps).map(|i| (i.area.clone(), i.text.clone(), list.is_earlier(i))).collect()
}

fn step(area: &str, text: &str, earlier: bool) -> (String, String, bool) {
    (area.to_owned(), text.to_owned(), earlier)
}

#[test]
fn the_first_build_takes_every_step_even_when_the_history_is_longer_than_the_commit_window() {
    let r = repo("checklist-steps-first");
    r.commit_steps("# What to test\n\n## Mascot\n- Click it — it jumps.\n", "docs: steps", NOW - 9000);
    for n in 0..FIRST_BUILD_COMMITS + 2 {
        r.commit("a.txt", &n.to_string(), &format!("feat: change {n}"), NOW - 8000 + n as u64);
    }
    r.commit_steps("# What to test\n\n## Mascot\n- Click it — it jumps.\n\n## Chat\n- Press Send — an answer appears.\n", "docs: more steps", NOW - 7000);

    let report = r.build(NOW);
    let list = r.list();
    assert_eq!(
        steps(&list),
        [step("Mascot", "Click it — it jumps.", false), step("Chat", "Press Send — an answer appears.", false)],
        "the first build takes all bullets"
    );
    assert_eq!(list.areas, ["Mascot", "Chat"]);
    assert_eq!(report.steps, 2);
}

#[test]
fn an_edited_step_shows_its_new_wording_as_a_new_step() {
    let r = repo("checklist-steps-edited");
    r.commit_steps("## Mascot\n- Click it — it jumps.\n- Hover it — it perks up.\n- Drag it — it swings.\n", "docs: steps", NOW - 7200);
    r.build(NOW - 7000);
    let mut ticks = Ticks::default();
    ticks.set_mark(r.list().items.iter().find(|i| i.text == "Click it — it jumps.").unwrap(), Some(Mark::Passed), "", "");
    ticks.save(&r.dirs.ticks()).unwrap();
    // One real rewording, one change only in case and full stop (same hash), one untouched.
    r.commit_steps("## Mascot\n- Click it — it jumps high.\n- hover it — it perks up\n- Drag it — it swings.\n", "docs: reword", NOW - 5000);

    let report = r.build(NOW);
    assert_eq!(
        steps(&r.list()),
        [step("Mascot", "Click it — it jumps high.", false), step("Mascot", "hover it — it perks up", false), step("Mascot", "Drag it — it swings.", true)],
        "every edited bullet is new in the new wording; the untouched one carries over"
    );
    assert_eq!(report.steps, 2);
}

#[test]
fn a_last_build_on_a_sibling_branch_takes_every_step_of_this_branch() {
    let r = repo("checklist-steps-sibling");
    r.commit_steps("## Mascot\n- Click it — it jumps.\n", "docs: steps", NOW - 7200);
    let base = r.head();
    r.commit_steps("## Mascot\n- Click it — it jumps.\n- Only on branch A — a.\n", "docs: a", NOW - 7000);
    r.build(NOW - 6900);
    run_git(&r.dir, &["checkout", "-q", "-b", "b", &base], NOW - 6800);
    r.commit_steps("## Mascot\n- Click it — it jumps.\n- Only on branch B — b.\n", "docs: b", NOW - 6700);

    let report = r.build(NOW);
    let fresh: Vec<(String, String, bool)> = steps(&r.list()).into_iter().filter(|s| !s.2).collect();
    assert_eq!(
        fresh,
        [step("Mascot", "Click it — it jumps.", false), step("Mascot", "Only on branch B — b.", false)],
        "the last build is not an ancestor of HEAD, so every step of this branch is new"
    );
    assert_eq!(report.steps, 2);
}

#[test]
fn a_later_build_takes_only_the_steps_added_since_the_last_build_and_carries_unticked_ones() {
    let r = repo("checklist-steps-later");
    r.commit_steps("## Mascot\n- Click it — it jumps.\n- Hover it — it perks up.\n", "docs: steps", NOW - 7200);
    r.build(NOW - 7000);
    let first = r.list();
    let mut ticks = Ticks::default();
    ticks.set_mark(first.items.iter().find(|i| i.text == "Hover it — it perks up.").unwrap(), Some(Mark::Passed), "", "");
    ticks.save(&r.dirs.ticks()).unwrap();
    r.commit_steps(
        "## Chat\n- Press Send — an answer appears.\n\n## Mascot\n- Click it — it jumps.\n- Hover it — it perks up.\n- Drag it — it swings.\n",
        "docs: more steps",
        NOW - 5000,
    );

    let report = r.build(NOW);
    let list = r.list();
    assert_eq!(
        steps(&list),
        [step("Chat", "Press Send — an answer appears.", false), step("Mascot", "Drag it — it swings.", false), step("Mascot", "Click it — it jumps.", true)],
        "only added lines are new; the unticked old step carries over, the ticked one drops off"
    );
    assert_eq!(list.areas, ["Chat", "Mascot"], "the order of the headings in the file now");
    assert_eq!(report.steps, 2);
    assert!(list.items.iter().filter(|i| i.source == Source::Commit).all(crate::checklist::Item::is_developer_note));
}

#[test]
fn an_unknown_last_commit_takes_every_step_and_a_dirty_build_reads_the_working_tree() {
    let r = repo("checklist-steps-gone");
    r.commit_steps("## Mascot\n- Click it — it jumps.\n", "docs: steps", NOW - 7200);
    let gone = BuildEntry {
        build: "1234567".into(),
        commit: "1234567890abcdef1234567890abcdef12345678".into(),
        fingerprint: String::new(),
        time_ms: (NOW - 6000) * 1000,
    };
    Builds::default().append(gone, &r.dirs.builds()).unwrap();
    r.build(NOW - 5000);
    assert_eq!(steps(&r.list()), [step("Mascot", "Click it — it jumps.", false)]);

    fs::write(r.dir.join(STEPS_FILE), "## Mascot\n- Click it — it jumps.\n- Not committed yet — still listed.\n").unwrap();
    r.build(NOW);
    let list = r.list();
    assert_eq!(steps(&list), [step("Mascot", "Not committed yet — still listed.", false), step("Mascot", "Click it — it jumps.", true)]);
}

#[test]
fn a_dirty_build_reads_new_changelog_bullets_from_the_working_tree() {
    let r = repo("checklist-dirty");
    r.commit("CHANGELOG.md", "- Old bullet\n", "feat: old", NOW - 7200);
    r.build(NOW - 6000);
    fs::write(r.dir.join("CHANGELOG.md"), "- Not committed yet\n- Old bullet\n").unwrap();

    let report = r.build(NOW);
    let list = r.list();
    assert_eq!(new_texts(&list, Source::Changelog), ["Not committed yet"]);
    let builds = r.builds();
    assert!(builds[1].build.ends_with("-dirty"));
    assert_eq!(report.key, builds[1].key());
    assert_ne!(report.key, builds[1].build, "a dirty key carries the fingerprint");
    assert!(new_texts(&list, Source::Commit).is_empty());
}

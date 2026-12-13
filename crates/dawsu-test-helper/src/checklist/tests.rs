use super::sources::{added_steps, changelog_bullets, is_feat_or_fix, parse_run_log, step_areas};
use super::*;
use dawsu_test_support::Scratch;

const SLICE7: &str =
    include_str!("../../tests/fixtures/run-logs/2026-11-27-main-enduser-review/010137-ready-review-plan1-slice7-gemini-pro-orchestrator-neon.md");
const SLICE8: &str =
    include_str!("../../tests/fixtures/run-logs/2026-11-27-main-enduser-review/011726-ready-review-plan1-slice8-gemini-pro-orchestrator-neon.md");
const SLICE11_REVIEW: &str =
    include_str!("../../tests/fixtures/run-logs/2026-11-27-main-enduser-review/020331-ready-review-plan1-slice11-gemini-pro-orchestrator-neon.md");
const SLICE11_BUILDER: &str = include_str!("../../tests/fixtures/run-logs/2026-11-27-main-enduser-review/014740-plan1-slice11-claude-opus-5-5.md");

fn item(text: &str, build: &str) -> Item {
    Item::new(Source::RunLog, "2026-12-11-x", text, "", build)
}

fn list(build: &str, items: Vec<Item>) -> Checklist {
    Checklist { v: VERSION, build: build.into(), made_ms: 1, items, unmatched: Vec::new(), areas: Vec::new() }
}

/// A full-context diff of the steps file, as `git diff --unified=<large>` gives it.
const STEPS_DIFF: &str = "diff --git a/docs/testing/what-to-test.md b/docs/testing/what-to-test.md\r
index 1111111..2222222 100644\r
--- a/docs/testing/what-to-test.md\r
+++ b/docs/testing/what-to-test.md\r
@@ -1,9 +1,13 @@\r
 # What to test\r
 \r
+- A step before any area heading — it has no area.\r
 ## Mascot\r
 - Hover it — it perks up.\r
+- Click it — it jumps.\r
 \r
 ## Chat\r
-- An old step that moved — x.\r
+- Write to Claude and press Send — an answer appears.\r
+  - an indented line is not a step\r
+### A sub heading keeps the area\r
+- Press Send twice — two answers.\r
 ## Drum Map Setup\r
+- An old step that moved — x.\r
+- **Open** Drum Map Setup — no row says Unassigned.\r
";

#[test]
fn added_steps_are_only_the_added_bullets_each_with_the_area_heading_it_sits_under() {
    let steps = added_steps(STEPS_DIFF);
    let got: Vec<(&str, &str)> = steps.iter().map(|(a, t)| (a.as_str(), t.as_str())).collect();
    assert_eq!(
        got,
        [
            ("", "A step before any area heading — it has no area."),
            ("Mascot", "Click it — it jumps."),
            ("Chat", "Write to Claude and press Send — an answer appears."),
            ("Chat", "Press Send twice — two answers."),
            ("Drum Map Setup", "**Open** Drum Map Setup — no row says Unassigned."),
        ],
        "context bullets, indented lines and a moved bullet are not new"
    );
    assert!(added_steps("").is_empty(), "no change, no steps");
}

#[test]
fn step_areas_are_the_level_two_headings_in_file_order_once_each() {
    let text = "# What to test\n\n## Mascot\n- a — b\n### Not an area\n## Chat\n- c — d\n## Mascot\n##NoSpace\n";
    assert_eq!(step_areas(text), ["Mascot", "Chat"]);
}

#[test]
fn developer_only_text_is_found_by_tool_words_and_backticks() {
    for dev in [
        "In GitHub Actions after a push: \"GUI Test Helper lints/tests\" green on all three OSes",
        "Run `pwsh tools/make-test-build.ps1` for real: it passes the marker check and copies the exes.",
        "Ask to queue an idea: `ravenseat add` runs once",
        "cargo nextest run passes",
        "Run the make-test-build.ps1 script",
        "Actions tab is green",
    ] {
        assert!(developer_only(dev), "{dev}");
    }
    for plain in ["Click the mascot — it jumps.", "Undo two actions — both come back.", "Open Drum Map Setup — no row says Unassigned."] {
        assert!(!developer_only(plain), "{plain}");
    }
}

#[test]
fn only_plain_steps_are_normal_items_and_everything_else_is_a_developer_note() {
    let plain = Item::step("Mascot", "Click it — it jumps.", "b1");
    assert_eq!((plain.source, plain.area.as_str()), (Source::Steps, "Mascot"));
    assert_eq!(plain.hash, item_hash("Click it — it jumps."), "the area is not part of the hash");
    assert!(!plain.is_developer_note());
    assert!(Item::step("Chat", "Run `cargo test` — green.", "b1").is_developer_note(), "a developer-only step in the steps file");
    for source in [Source::Changelog, Source::Commit, Source::RunLog] {
        assert!(Item::new(source, "x", "Open a map", "", "b1").is_developer_note(), "{source:?}");
    }
}

#[test]
fn plain_groups_follow_the_file_order_with_unknown_areas_last_and_notes_apart() {
    let mut l = list(
        "b2",
        vec![
            Item::new(Source::Commit, "abc1234", "fix(app): keep the playhead", "", "b2"),
            Item::step("Chat", "Press Send — an answer appears.", "b2"),
            Item::step("Old area", "A carried step — still here.", "b1"),
            Item::step("Mascot", "Click it — it jumps.", "b2"),
            Item::step("", "No area — first.", "b2"),
            Item::step("Mascot", "Run `pwsh x.ps1` — ok.", "b2"),
            Item::step("Chat", "Write twice — two answers.", "b2"),
        ],
    );
    l.areas = vec!["Mascot".into(), "Chat".into(), "Empty area".into()];
    let groups: Vec<(&str, Vec<&str>)> = l.plain_groups().into_iter().map(|(a, items)| (a, items.iter().map(|i| i.text.as_str()).collect())).collect();
    assert_eq!(
        groups,
        [
            ("", vec!["No area — first."]),
            ("Mascot", vec!["Click it — it jumps."]),
            ("Chat", vec!["Press Send — an answer appears.", "Write twice — two answers."]),
            ("Old area", vec!["A carried step — still here."]),
        ]
    );
    let notes: Vec<&str> = l.developer_notes().iter().map(|i| i.text.as_str()).collect();
    assert_eq!(notes, ["fix(app): keep the playhead", "Run `pwsh x.ps1` — ok."]);
}

#[test]
fn an_old_checklist_json_without_area_or_areas_still_loads() {
    let scratch = Scratch::new("checklist-old-format");
    let path = scratch.path("checklist.json");
    let old = r#"{"v":1,"build":"17fd2c11","made_ms":1,"items":[{"hash":"0123456789abcdef","text":"fix(x): y","source":"commit","label":"17fd2c1","build":"17fd2c11"}],"unmatched":[]}"#;
    std::fs::write(&path, old).unwrap();
    let list = Checklist::load(&path).unwrap().expect("loads");
    assert_eq!(list.items[0].area, "");
    assert!(list.areas.is_empty());
    assert!(list.items[0].is_developer_note());
    let json = String::from_utf8(serde_json::to_vec(&list.items[0]).unwrap()).unwrap();
    assert!(!json.contains("area"), "an empty area is not written: {json}");
}

#[test]
fn heading_variant_manual_test_scenarios_gives_its_numbered_steps_with_their_bullets() {
    let log = parse_run_log(SLICE7);
    let texts: Vec<&str> = log.steps.iter().map(|s| s.text.as_str()).collect();
    assert_eq!(
        texts,
        [
            "**Preferences › Audio output error isolation and ASIO guard:**",
            "**Playback › Speed menu and Status bar sync:**",
            "**Tap record and Transport Record button symmetry:**"
        ],
        "only the steps under `## Manual Test Scenarios`, not the other numbered lists"
    );
    assert_eq!(log.steps[0].detail.lines().count(), 4, "{}", log.steps[0].detail);
    assert!(log.steps[0].detail.starts_with("- Open `Edit › Preferences… › Audio output`."));
    assert_eq!(log.steps[2].detail.lines().count(), 3);
    assert!(log.unmatched.is_empty(), "{:?}", log.unmatched);
}

#[test]
fn heading_variant_manual_test_scenarios_for_the_user_gives_one_line_steps() {
    let log = parse_run_log(SLICE8);
    assert_eq!(log.steps.len(), 4);
    assert!(log.steps[0].text.starts_with("**Unloaded `+ Stem` menu"));
    assert!(log.steps[3].text.starts_with("**Model deletion confirmation:**"));
    assert!(log.steps.iter().all(|s| s.detail.is_empty()));
}

#[test]
fn heading_variant_with_a_name_and_a_dash_in_brackets_is_matched() {
    let log = parse_run_log(SLICE11_REVIEW);
    assert_eq!(log.steps.len(), 3);
    assert!(log.steps[0].text.starts_with("**Bright scheme chrome"));
    assert!(log.steps[2].text.starts_with("**Toasts, Start Screen recent maps"));
}

#[test]
fn a_manual_heading_with_bullets_only_is_counted_as_unmatched() {
    let log = parse_run_log(SLICE11_BUILDER);
    assert!(log.steps.is_empty(), "{:?}", log.steps);
    assert_eq!(log.unmatched, ["Handoff: manual check 11.4 (Yoge)"]);
    let drift = parse_run_log("## Manual steps\n\n1. Open a map\n\n## Next\n");
    assert!(drift.steps.is_empty());
    assert_eq!(drift.unmatched, ["Manual steps"], "a heading that names manual but not test/check is drift");
}

#[test]
fn the_parser_reads_crlf_and_ends_a_section_at_the_next_heading_of_its_level() {
    let text = "## Manual test steps\r\n\r\n1. Open a map\r\n   - check the title\r\n### Sub part\r\n2) Save it\r\n\r\nA paragraph.\r\n   indented after a paragraph\r\n## Other\r\n3. not a step\r\n";
    let log = parse_run_log(text);
    let texts: Vec<&str> = log.steps.iter().map(|s| s.text.as_str()).collect();
    assert_eq!(texts, ["Open a map", "Save it"]);
    assert_eq!(log.steps[0].detail, "- check the title");
    assert!(log.steps[1].detail.is_empty(), "a paragraph ends the step: {:?}", log.steps[1].detail);
    let fenced = parse_run_log("## Manual test\n```\n## not a heading\n1. inside a fence\n```\n1. real\n");
    assert_eq!(fenced.steps.iter().map(|s| s.text.as_str()).collect::<Vec<_>>(), ["real"]);
}

#[test]
fn a_moved_changelog_bullet_is_not_new_but_an_added_one_is() {
    let diff = "diff --git a/CHANGELOG.md b/CHANGELOG.md\n--- a/CHANGELOG.md\n+++ b/CHANGELOG.md\n@@ -5,1 +5,0 @@\n-- **Old bullet:** moved down.\n@@ -20,0 +19,3 @@\n+- **Old bullet:**  moved down\n+- **New bullet:** W toggles whistle.\n+  - nested detail\n+Plain text line\n";
    assert_eq!(changelog_bullets(diff), ["**New bullet:** W toggles whistle.", "nested detail"]);
    let crlf = "+- One\r\n+- one.\r\n";
    assert_eq!(changelog_bullets(crlf), ["One"], "the same normalised bullet twice is one item");
}

#[test]
fn only_feat_and_fix_subjects_count() {
    for yes in ["feat: a", "fix(test-helper): b", "feat!: c", "FIX(x)!: d"] {
        assert!(is_feat_or_fix(yes), "{yes}");
    }
    for no in ["docs: a", "test(app): b", "feature: c", "Merge branch 'x'", "fix without colon", "fix(oops: x"] {
        assert!(!is_feat_or_fix(no), "{no}");
    }
}

#[test]
fn the_item_hash_ignores_case_marks_spaces_and_a_trailing_full_stop() {
    assert_eq!(item_hash("**Open** a `map`  and save."), item_hash("open a map and save"));
    assert_ne!(item_hash("open a map and save"), item_hash("open a map and close"));
    assert_eq!(item_hash("x").len(), 16);
    assert_eq!(Item::new(Source::Changelog, "CHANGELOG.md", "**Bold:** text", "", "b1").text, "Bold: text", "display text loses the bold marks");
}

#[test]
fn unticked_items_carry_over_marked_earlier_and_ticked_ones_drop_off() {
    let old = list("b1", vec![item("Open a map", "b1"), item("Save it", "b1"), item("Undo twice", "b0")]);
    let mut ticks = Ticks::default();
    ticks.set_mark(&old.items[1], Some(Mark::Passed), "", "b1");
    let next = merge(Some(&old), &ticks, vec![item("Press W", "b2")], "b2", false, Vec::new(), 2);
    let texts: Vec<&str> = next.items.iter().map(|i| i.text.as_str()).collect();
    assert_eq!(texts, ["Press W", "Open a map", "Undo twice"]);
    assert!(!next.is_earlier(&next.items[0]));
    assert!(next.is_earlier(&next.items[1]) && next.is_earlier(&next.items[2]), "carried items are from an earlier build");
    assert_eq!(next.items[1].build, "b1", "a carried item keeps its own key");
    assert_eq!(next.items[2].build, "b0");
}

#[test]
fn a_recurring_step_is_not_pre_ticked_on_a_later_build() {
    let old = list("b1", vec![item("Open a map and save", "b1")]);
    let mut ticks = Ticks::default();
    ticks.set_mark(&old.items[0], Some(Mark::Passed), "", "b1");
    let next = merge(Some(&old), &ticks, vec![item("open a map and save.", "b2")], "b2", false, Vec::new(), 2);
    assert_eq!(next.items.len(), 1);
    assert_eq!(next.items[0].build, "b2");
    assert_eq!(ticks.mark(&next.items[0], "b2"), None, "the same step in a new build starts unticked");
}

#[test]
fn a_new_item_wins_over_the_same_unticked_carried_item_and_dedupes_by_hash() {
    let old = list("b1", vec![item("Open a map", "b1")]);
    let fresh = vec![item("Open a map.", "b2"), item("**open** a map", "b2"), item("Press E", "b2")];
    let next = merge(Some(&old), &Ticks::default(), fresh, "b2", false, Vec::new(), 2);
    assert_eq!(next.items.iter().map(|i| (i.text.as_str(), i.build.as_str())).collect::<Vec<_>>(), [("Open a map.", "b2"), ("Press E", "b2")]);
}

#[test]
fn the_same_build_keeps_its_list_with_ticked_items_and_adds_only_new_ones() {
    let mut old = list("b1", vec![item("Open a map", "b1"), item("Save it", "b1")]);
    old.unmatched = vec!["a/b.md: Manual steps".into()];
    let mut ticks = Ticks::default();
    ticks.set_mark(&old.items[1], Some(Mark::Passed), "", "b1");
    let next = merge(Some(&old), &ticks, vec![item("Save it", "b1"), item("New run-log step", "b1")], "b1", true, vec!["a/b.md: Manual steps".into()], 2);
    assert_eq!(next.items.iter().map(|i| i.text.as_str()).collect::<Vec<_>>(), ["Open a map", "Save it", "New run-log step"]);
    assert_eq!(ticks.mark(&next.items[1], "b1"), Some(Mark::Passed), "a tick on the same build stays");
    assert_eq!(next.unmatched.len(), 1);
}

#[test]
fn ticks_and_builds_round_trip_and_a_dirty_key_carries_the_fingerprint() {
    let scratch = Scratch::new("checklist-stores");
    let path = scratch.path("ticks.json");
    let a = item("Open a map", "b1");
    let mut ticks = Ticks::load(&path);
    assert!(ticks.set_mark(&a, Some(Mark::Passed), "", "b1"));
    assert!(!ticks.set_mark(&a, Some(Mark::Passed), "", "b1"), "ticking twice changes nothing");
    ticks.save(&path).unwrap();
    assert_eq!(Ticks::load(&path).mark(&a, "b1"), Some(Mark::Passed));
    assert!(ticks.set_mark(&a, None, "", "b1"));
    assert_eq!(ticks.mark(&a, "b1"), None);

    let builds_path = scratch.path("builds.json");
    let entry = BuildEntry { build: "abc1234-dirty".into(), commit: "abc1234ffff".into(), fingerprint: "0123456789abcdef".into(), time_ms: 5 };
    assert_eq!(entry.key(), "abc1234-dirty-01234567");
    assert_eq!(BuildEntry { fingerprint: String::new(), ..entry.clone() }.key(), "abc1234-dirty");
    Builds::load(&builds_path).unwrap().append(entry.clone(), &builds_path).unwrap();
    assert_eq!(Builds::load(&builds_path).unwrap().last(), Some(&entry));

    let list_path = scratch.path("checklist.json");
    assert_eq!(Checklist::load(&list_path).unwrap(), None);
    let saved = list("b1", vec![a]);
    saved.save(&list_path).unwrap();
    assert_eq!(Checklist::load(&list_path).unwrap(), Some(saved));
}

#[test]
fn an_old_ticks_file_without_a_state_loads_every_tick_as_passed() {
    let scratch = Scratch::new("checklist-old-ticks");
    let path = scratch.path("ticks.json");
    let a = item("Open a map", "b1");
    std::fs::write(&path, format!(r#"{{"v":1,"ticks":[{{"build":"b1","hash":"{}"}}]}}"#, a.hash)).unwrap();
    let ticks = Ticks::load(&path);
    assert_eq!(ticks.ticks.len(), 1, "the old file loads");
    assert_eq!(ticks.mark(&a, "b1"), Some(Mark::Passed));
    assert_eq!(ticks.mark(&a, "b2"), Some(Mark::Passed), "a pass counts in every list");
    assert_eq!(ticks.ticks[0].note, "", "an old tick has no note");
    assert_eq!(ticks.failed_earlier(&a, "b2"), None);
}

#[test]
fn a_fail_with_a_note_round_trips_and_clearing_or_passing_drops_the_note() {
    let scratch = Scratch::new("checklist-fail-ticks");
    let path = scratch.path("ticks.json");
    let a = item("Open a map", "b1");
    let mut ticks = Ticks::load(&path);
    assert!(ticks.set_mark(&a, Some(Mark::Failed), "", "b1"));
    assert!(ticks.set_mark(&a, Some(Mark::Failed), "  The title is empty.\nTwice.  ", "b1"), "a new note is a change");
    assert!(!ticks.set_mark(&a, Some(Mark::Failed), "The title is empty.\nTwice.", "b1"), "the same note changes nothing");
    ticks.save(&path).unwrap();
    let loaded = Ticks::load(&path);
    assert_eq!(loaded.mark(&a, "b1"), Some(Mark::Failed));
    assert_eq!(loaded.get(&a).map(|t| t.note.as_str()), Some("The title is empty.\nTwice."));
    assert_eq!(loaded.ticks.len(), 1, "one tick per item");

    assert!(ticks.set_mark(&a, None, "", "b1"), "clearing the fail");
    assert_eq!(ticks.mark(&a, "b1"), None);
    assert!(ticks.get(&a).is_none(), "the note goes with the fail");
    ticks.save(&path).unwrap();
    assert!(Ticks::load(&path).ticks.is_empty());

    assert!(ticks.set_mark(&a, Some(Mark::Failed), "broken", "b1"));
    assert!(ticks.set_mark(&a, Some(Mark::Passed), "ignored", "b1"), "a pass replaces the fail");
    assert_eq!(ticks.mark(&a, "b1"), Some(Mark::Passed));
    assert_eq!(ticks.get(&a).map(|t| t.note.as_str()), Some(""), "a pass has no note");
    assert_eq!(ticks.ticks.len(), 1);
    ticks.save(&path).unwrap();
    let json = std::fs::read_to_string(&path).unwrap();
    assert!(!json.contains("\"note\""), "an empty note is not written: {json}");
}

#[test]
fn a_failed_item_carries_over_with_its_note_and_is_retested() {
    let old = list("b1", vec![item("Open a map", "b1"), item("Save it", "b1"), item("Undo twice", "b1")]);
    let mut ticks = Ticks::default();
    ticks.set_mark(&old.items[0], Some(Mark::Failed), "The title is empty", "b1");
    ticks.set_mark(&old.items[1], Some(Mark::Passed), "", "b1");
    let next = merge(Some(&old), &ticks, Vec::new(), "b2", false, Vec::new(), 2);
    assert_eq!(next.items.iter().map(|i| i.text.as_str()).collect::<Vec<_>>(), ["Open a map", "Undo twice"], "a fail carries over, a pass drops off");
    let failed = &next.items[0];
    assert!(next.is_earlier(failed));
    assert_eq!(ticks.mark(failed, "b2"), None, "the next build retests it");
    assert_eq!(ticks.failed_earlier(failed, "b2"), Some("The title is empty"), "with its mark and note");
    assert_eq!(ticks.mark(failed, "b1"), Some(Mark::Failed), "the build it failed in still shows the cross");
    assert_eq!(ticks.failed_earlier(failed, "b1"), None, "not earlier in its own build");
    assert_eq!(ticks.failed_earlier(&next.items[1], "b2"), None, "an untested step did not fail");

    // Failing a carried step in this build is a fail now, not an earlier one.
    let mut now = Ticks::default();
    now.set_mark(&next.items[1], Some(Mark::Failed), "", "b2");
    assert_eq!(now.mark(&next.items[1], "b2"), Some(Mark::Failed));
    assert_eq!(now.failed_earlier(&next.items[1], "b2"), None);
    // Still failed in b2: it carries again.
    let third = merge(Some(&next), &now, Vec::new(), "b3", false, Vec::new(), 3);
    assert!(third.items.iter().any(|i| i.hash == next.items[1].hash));
}

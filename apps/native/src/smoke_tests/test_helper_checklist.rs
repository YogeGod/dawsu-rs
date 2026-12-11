//! GUI Test Helper (plan S5, test builds only): the "What to test" tab in the real app loop. The
//! plain steps show by area with carried-over steps marked, developer notes (commits, CHANGELOG,
//! run logs) stay hidden until "Show developer notes", a tick is saved under the item's own
//! `(build, hash)` and is still there after a restart, Claude's `checklist_reload` rereads the
//! list, and the panel keeps one height whatever the tab and the list.

use super::DEFAULT_SIZE;
use super::test_helper::{build_helper_harness, open_panel, step_until_helper, wait_for_hello, with_helper};
use crate::Native;
use crate::debug_drawer::test_helper::{CHAT_TAB, CHECKLIST_TAB, EARLIER, NO_LIST, Tab, panel_area_id};
use dawsu_test_helper::checklist::{Checklist, Item, Source, Ticks, VERSION};
use dawsu_test_helper::{Envelope, HelperDirs, Message, Sender};
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(5);

const CLICK_STEP: &str = "Click the mascot — it jumps.";
const SEND_STEP: &str = "Write to Claude and press Send — an answer appears.";
const COMMIT: &str = "fix(app): keep the playhead on Save";

/// Two plain steps (the second carried from build `b1`) and three developer notes.
fn items() -> Vec<Item> {
    vec![
        Item::step("Mascot", CLICK_STEP, "b2"),
        Item::new(Source::Changelog, "CHANGELOG.md", "**W / E / R:** Press W to toggle whistle.", "", "b2"),
        Item::new(Source::Commit, "abc1234", COMMIT, "", "b2"),
        Item::new(Source::RunLog, "2026-12-11-gui-test-helper-s4", "Open a copied map", "- check the title\n- press Save", "b1"),
        Item::step("Slider ticks", SEND_STEP, "b1"),
    ]
}

fn write_list(scratch: &Scratch, items: Vec<Item>) -> HelperDirs {
    let dirs = HelperDirs::new(scratch.path("data").join("test-helper"));
    std::fs::create_dir_all(dirs.root()).unwrap();
    let unmatched = vec!["2026-12-10-x/a.md: Manual steps".into()];
    Checklist { v: VERSION, build: "b2".into(), made_ms: 1, items, unmatched, areas: vec!["Slider ticks".into(), "Mascot".into()] }
        .save(&dirs.checklist())
        .unwrap();
    dirs
}

/// The y of the first widget whose label is `text`.
fn top_of(h: &Harness<'_, Native>, text: &str) -> f32 {
    h.get_by_label(text).rect().min.y
}

fn panel_rect(h: &Harness<'_, Native>) -> egui::Rect {
    h.ctx.memory(|m| m.area_rect(panel_area_id())).expect("panel shown")
}

fn open_tab(h: &mut Harness<'_, Native>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(2);
}

#[test]
fn checklist_tab_shows_plain_steps_by_area_hides_developer_notes_and_a_tick_survives_a_restart() {
    let scratch = Scratch::new("helper-checklist");
    let dirs = write_list(&scratch, items());
    let earlier = items().pop().unwrap();
    {
        let (mut h, root) = build_helper_harness(&scratch, DEFAULT_SIZE);
        assert_eq!(root, dirs.root());
        wait_for_hello(&mut h, &root);
        open_panel(&mut h);
        let chat = panel_rect(&h);
        open_tab(&mut h, CHECKLIST_TAB);
        assert!(with_helper(&h, |p| p.panel.tab == Tab::Checklist));
        for text in [CLICK_STEP, SEND_STEP, "Mascot", "Slider ticks"] {
            assert!(h.query_by_label(text).is_some(), "{text} is listed");
        }
        assert!(top_of(&h, SEND_STEP) < top_of(&h, CLICK_STEP), "areas follow the order of the steps file");
        assert!(h.query_by_label_contains(EARLIER).is_some(), "the carried step is marked");
        assert!(h.query_by_label_contains("0 of 2 ticked").is_some(), "only plain steps count");
        for hidden in [COMMIT, "W / E / R: Press W to toggle whistle.", "Open a copied map", "From commits", "1 run-log heading"] {
            assert!(h.query_by_label_contains(hidden).is_none(), "{hidden} is a developer note, hidden by default");
        }
        assert_eq!(panel_rect(&h), chat, "the tabs keep one panel height");

        h.get_by_label_contains("Show developer notes (3)").click();
        h.run_steps(2);
        for text in [COMMIT, "W / E / R: Press W to toggle whistle.", "Open a copied map"] {
            assert!(h.query_by_label(text).is_some(), "{text} shows under developer notes");
        }
        for group in ["From CHANGELOG", "From commits", "From agent run logs"] {
            assert!(h.query_by_label(group).is_some(), "{group} heading");
        }
        assert!(h.query_by_label_contains("2026-12-11-gui-test-helper-s4").is_some(), "a run-log note shows its folder");
        assert!(h.query_by_label_contains("1 run-log heading").is_some(), "the unmatched count shows with the notes");
        assert_eq!(panel_rect(&h), chat, "open notes keep the panel height");
        h.get_by_label_contains("Hide developer notes (3)").click();
        h.run_steps(2);
        assert!(h.query_by_label(COMMIT).is_none(), "the notes close again");

        h.get_by_label(SEND_STEP).click();
        h.run_steps(2);
        let deadline = Instant::now() + WAIT;
        while !Ticks::load(&dirs.ticks()).is_ticked(&earlier) {
            assert!(Instant::now() < deadline, "the tick is saved in ticks.json");
            h.step();
            std::thread::sleep(Duration::from_millis(10));
        }
        let saved = Ticks::load(&dirs.ticks());
        assert_eq!(saved.ticks.len(), 1);
        assert_eq!((saved.ticks[0].build.as_str(), saved.ticks[0].hash.as_str()), ("b1", earlier.hash.as_str()), "keyed by the item's own build");
        assert!(h.query_by_label_contains("1 of 2 ticked").is_some());
        assert_eq!(panel_rect(&h), chat, "a tick keeps the panel height");
        open_tab(&mut h, CHAT_TAB);
        assert_eq!(panel_rect(&h), chat);
    }
    let (mut h, root) = build_helper_harness(&scratch, DEFAULT_SIZE);
    wait_for_hello(&mut h, &root);
    step_until_helper(&mut h, WAIT, "the list is read again", |p| p.panel.checklist.list.is_some());
    assert!(with_helper(&h, |p| p.panel.checklist.ticks.is_ticked(&earlier)), "the tick is still there after a restart");
    open_panel(&mut h);
    open_tab(&mut h, CHECKLIST_TAB);
    assert!(h.query_by_label_contains("1 of 2 ticked").is_some());
}

#[test]
fn checklist_reload_from_any_session_rereads_the_list_and_a_long_list_keeps_the_panel_height() {
    let scratch = Scratch::new("helper-checklist-reload");
    let (mut h, root) = build_helper_harness(&scratch, DEFAULT_SIZE);
    wait_for_hello(&mut h, &root);
    open_panel(&mut h);
    open_tab(&mut h, CHECKLIST_TAB);
    assert!(h.query_by_label(NO_LIST).is_some(), "no list yet");
    let empty = panel_rect(&h);

    let long: Vec<Item> =
        (0..40).map(|i| Item::step("Mascot", &format!("Step number {i} with a long text that wraps onto a second line in the panel"), "b2")).collect();
    let dirs = write_list(&scratch, long);
    Sender::new(dirs.inbox(), None).send(&Envelope::new("an-earlier-app-session", Message::ChecklistReload)).unwrap();
    step_until_helper(&mut h, WAIT, "checklist_reload reads the new list", |p| p.panel.checklist.list.as_ref().is_some_and(|l| l.items.len() == 40));
    h.run_steps(2);
    assert!(h.query_by_label_contains("0 of 40 ticked").is_some());
    assert_eq!(panel_rect(&h), empty, "a long list scrolls inside the same height");
}

//! GUI Test Helper (plan S5, test builds only): the "What to test" tab in the real app loop. The
//! list shows by source with carried-over items marked, a tick is saved under the item's own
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

fn items() -> Vec<Item> {
    vec![
        Item::new(Source::Changelog, "CHANGELOG.md", "**W / E / R:** Press W to toggle whistle.", "", "b2"),
        Item::new(Source::Commit, "abc1234", "fix(app): keep the playhead on Save", "", "b2"),
        Item::new(Source::RunLog, "2026-12-11-gui-test-helper-s4", "Open a copied map", "- check the title\n- press Save", "b1"),
    ]
}

fn write_list(scratch: &Scratch, items: Vec<Item>) -> HelperDirs {
    let dirs = HelperDirs::new(scratch.path("data").join("test-helper"));
    std::fs::create_dir_all(dirs.root()).unwrap();
    Checklist { v: VERSION, build: "b2".into(), made_ms: 1, items, unmatched: vec!["2026-12-10-x/a.md: Manual steps".into()] }.save(&dirs.checklist()).unwrap();
    dirs
}

fn panel_rect(h: &Harness<'_, Native>) -> egui::Rect {
    h.ctx.memory(|m| m.area_rect(panel_area_id())).expect("panel shown")
}

fn open_tab(h: &mut Harness<'_, Native>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(2);
}

#[test]
fn checklist_tab_shows_the_list_by_source_and_a_tick_survives_a_restart() {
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
        for text in ["W / E / R: Press W to toggle whistle.", "fix(app): keep the playhead on Save", "Open a copied map"] {
            assert!(h.query_by_label(text).is_some(), "{text} is listed");
        }
        for group in ["From CHANGELOG", "From commits", "From agent run logs"] {
            assert!(h.query_by_label(group).is_some(), "{group} heading");
        }
        assert!(h.query_by_label_contains(EARLIER).is_some(), "the carried item is marked");
        assert!(h.query_by_label_contains("2026-12-11-gui-test-helper-s4").is_some(), "a run-log step shows its folder");
        assert!(h.query_by_label_contains("1 run-log heading").is_some(), "the unmatched count shows");
        assert_eq!(panel_rect(&h), chat, "the tabs keep one panel height");

        h.get_by_label("Open a copied map").click();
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
        assert!(h.query_by_label_contains("1 of 3 ticked").is_some());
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
    assert!(h.query_by_label_contains("1 of 3 ticked").is_some());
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

    let long: Vec<Item> = (0..40)
        .map(|i| Item::new(Source::RunLog, "2026-12-11-x", &format!("Step number {i} with a long text that wraps onto a second line in the panel"), "", "b2"))
        .collect();
    let dirs = write_list(&scratch, long);
    Sender::new(dirs.inbox(), None).send(&Envelope::new("an-earlier-app-session", Message::ChecklistReload)).unwrap();
    step_until_helper(&mut h, WAIT, "checklist_reload reads the new list", |p| p.panel.checklist.list.as_ref().is_some_and(|l| l.items.len() == 40));
    h.run_steps(2);
    assert!(h.query_by_label_contains("0 of 40 ticked").is_some());
    assert_eq!(panel_rect(&h), empty, "a long list scrolls inside the same height");
}

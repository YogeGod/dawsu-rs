//! GUI Test Helper (plan S5, test builds only): the "What to test" tab in the real app loop. The
//! plain steps show by area with carried-over steps marked, developer notes (commits, CHANGELOG,
//! run logs) stay hidden until "Show developer notes", a tick is saved under the item's own
//! `(build, hash)` and is still there after a restart, a ✗ opens a "what is broken" box whose note
//! is saved with the fail, Claude's `checklist_reload` rereads the list, and the panel keeps one
//! height whatever the tab and the list.

use super::DEFAULT_SIZE;
use super::test_helper::{build_helper_harness, build_helper_harness_at, open_panel, step_until_helper, type_text, wait_for_hello, with_helper};
use crate::Native;
use crate::debug_drawer::test_helper::{
    BROKEN_HINT, CHAT_TAB, CHECKLIST_TAB, EARLIER, FAILED_EARLIER, FAILED_PREFIX, MORE_LABEL, MascotReaction, NO_LIST, PASSED_PREFIX, POINT_LABEL, QuipEvent,
    QuipLineSet, SAVE_NOTE_LABEL, Tab, panel_area_id,
};
use dawsu_test_helper::checklist::{Checklist, Item, Mark, Source, Tick, Ticks, VERSION};
use dawsu_test_helper::{Envelope, HelperDirs, Message, Sender};
use dawsu_test_support::Scratch;
use eframe::egui::{self, Event, Modifiers, MouseWheelUnit};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(60);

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
        assert!(h.query_by_label_contains("0 of 2 passed").is_some(), "only plain steps count");
        for hidden in [COMMIT, "W / E / R: Press W to toggle whistle.", "Open a copied map", "From commits", "1 run-log heading"] {
            assert!(h.query_by_label_contains(hidden).is_none(), "{hidden} is a developer note, hidden by default");
        }
        assert_eq!(panel_rect(&h), chat, "the tabs keep one panel height");

        h.get_by_label_contains("Show developer notes (3)").click();
        h.run_steps(2);
        // The notes sit under the steps; steps out of view have no screen-reader box (finding 97).
        scroll_list(&mut h, -2000.0);
        for text in [COMMIT, "W / E / R: Press W to toggle whistle.", "Open a copied map"] {
            assert!(h.query_by_label(text).is_some(), "{text} shows under developer notes");
        }
        for group in ["From CHANGELOG", "From commits", "From agent run logs"] {
            assert!(h.query_by_label(group).is_some(), "{group} heading");
        }
        assert!(h.query_by_label_contains("2026-12-11-gui-test-helper-s4").is_some(), "a run-log note shows its folder");
        assert!(h.query_by_label_contains("1 run-log heading").is_some(), "the unmatched count shows with the notes");
        assert_eq!(panel_rect(&h), chat, "open notes keep the panel height");
        scroll_list(&mut h, 2000.0);
        h.get_by_label_contains("Hide developer notes (3)").click();
        h.run_steps(2);
        assert!(h.query_by_label(COMMIT).is_none(), "the notes close again");

        h.get_by_label(SEND_STEP).click();
        h.run_steps(2);
        let deadline = Instant::now() + WAIT;
        while Ticks::load(&dirs.ticks()).mark(&earlier, "b2") != Some(Mark::Passed) {
            assert!(Instant::now() < deadline, "the tick is saved in ticks.json");
            h.step();
            std::thread::sleep(Duration::from_millis(10));
        }
        let saved = Ticks::load(&dirs.ticks());
        assert_eq!(saved.ticks.len(), 1);
        assert_eq!((saved.ticks[0].build.as_str(), saved.ticks[0].hash.as_str()), ("b1", earlier.hash.as_str()), "keyed by the item's own build");
        assert_eq!(saved.ticks[0].state, Mark::Passed);
        assert!(h.query_by_label_contains("1 of 2 passed").is_some());
        assert_eq!(with_helper(&h, |p| p.panel.react.map(|r| r.kind)), Some(MascotReaction::StepPassed), "a passed step makes the mascot grin");
        assert_eq!(panel_rect(&h), chat, "a tick keeps the panel height");
        open_tab(&mut h, CHAT_TAB);
        assert_eq!(panel_rect(&h), chat);
    }
    let (mut h, root) = build_helper_harness(&scratch, DEFAULT_SIZE);
    wait_for_hello(&mut h, &root);
    step_until_helper(&mut h, WAIT, "the list is read again", |p| p.panel.checklist.list.is_some());
    assert!(with_helper(&h, |p| p.panel.checklist.ticks.mark(&earlier, "b2") == Some(Mark::Passed)), "the tick is still there after a restart");
    // T9: the panel was open at exit, so it comes back open (`panel.json`); no click needed.
    step_until_helper(&mut h, WAIT, "the panel restored open", |p| p.panel.open);
    open_tab(&mut h, CHECKLIST_TAB);
    assert!(h.query_by_label_contains("1 of 2 passed").is_some());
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
    assert!(h.query_by_label_contains("0 of 40 passed").is_some());
    assert_eq!(panel_rect(&h), empty, "a long list scrolls inside the same height");
}

/// Steps until `ticks.json` holds what `ready` wants.
fn wait_for_ticks(h: &mut Harness<'_, Native>, dirs: &HelperDirs, what: &str, ready: impl Fn(&Ticks) -> bool) {
    let deadline = Instant::now() + WAIT;
    while !ready(&Ticks::load(&dirs.ticks())) {
        assert!(Instant::now() < deadline, "timed out waiting for ticks.json: {what}");
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn press_enter(h: &mut Harness<'_, Native>, modifiers: Modifiers) {
    for pressed in [true, false] {
        h.input_mut().events.push(Event::Key { key: egui::Key::Enter, physical_key: None, pressed, repeat: false, modifiers });
    }
    h.run_steps(2);
}

#[test]
fn a_failed_step_shows_a_cross_takes_a_note_of_what_is_broken_and_clears_again() {
    let scratch = Scratch::new("helper-checklist-fail");
    let dirs = write_list(&scratch, items());
    let click = items().remove(0);
    let send = items().pop().unwrap();
    // SEND_STEP failed in build b1 with a note: here it is tested again.
    let old = Tick { build: "b1".into(), hash: send.hash.clone(), state: Mark::Failed, note: "No answer came".into(), at: "b1".into() };
    Ticks { v: VERSION, ticks: vec![old] }.save(&dirs.ticks()).unwrap();
    let (mut h, root) = build_helper_harness(&scratch, DEFAULT_SIZE);
    wait_for_hello(&mut h, &root);
    open_panel(&mut h);
    let chat = panel_rect(&h);
    open_tab(&mut h, CHECKLIST_TAB);
    step_until_helper(&mut h, WAIT, "the list is read", |p| p.panel.checklist.list.is_some());
    h.run_steps(2);
    assert!(h.query_by_label_contains(&format!("{FAILED_EARLIER}: No answer came")).is_some(), "an earlier fail shows with its note");
    assert!(h.query_by_label_contains("0 of 2 passed").is_some(), "an earlier fail is not a fail in this build");
    let row_top = top_of(&h, SEND_STEP);

    h.get_by_label(&format!("{FAILED_PREFIX}{CLICK_STEP}")).click();
    h.run_steps(2);
    wait_for_ticks(&mut h, &dirs, "the fail", |t| t.mark(&click, "b2") == Some(Mark::Failed));
    // Finding 48: a cross gets its own mascot line, and never the grin of a passed step.
    let said = with_helper(&h, |p| p.panel.bubble.as_ref().map(|b| (b.event, b.text)));
    assert!(
        said.is_some_and(|(e, text)| e == QuipEvent::StepFailed && QuipEvent::StepFailed.lines(QuipLineSet::Test).contains(&text)),
        "a cross makes the mascot say a fail line: {said:?}"
    );
    assert_ne!(with_helper(&h, |p| p.panel.react.map(|r| r.kind)), Some(MascotReaction::StepPassed), "a cross is not a pass");
    assert!(h.query_by_label_contains("0 passed, 1 failed, of 2").is_some());
    assert!(h.query_by_label(BROKEN_HINT).is_some(), "a cross opens the box");
    assert_eq!(panel_rect(&h), chat, "the open box keeps the panel height");
    assert_eq!(top_of(&h, SEND_STEP), row_top, "the step above the open box does not move");

    type_text(&mut h, "The mascot does not jump");
    press_enter(&mut h, Modifiers::SHIFT);
    type_text(&mut h, "at all");
    h.get_by_label(SAVE_NOTE_LABEL).click();
    h.run_steps(2);
    wait_for_ticks(&mut h, &dirs, "the note", |t| t.get(&click).is_some_and(|t| t.note == "The mascot does not jump\nat all"));
    assert!(h.query_by_label(BROKEN_HINT).is_none(), "Save closes the box");
    let note = "The mascot does not jump\nat all";
    assert!(h.query_by_label(note).is_some(), "the note shows under the step");
    assert_eq!(panel_rect(&h), chat);

    h.get_by_label(note).click();
    h.run_steps(2);
    assert!(h.query_by_label(BROKEN_HINT).is_some(), "clicking the note opens the box again");
    assert!(with_helper(&h, |p| p.panel.checklist.draft.as_ref().is_some_and(|d| d.text == note)), "with the note in it");
    type_text(&mut h, ", twice");
    press_enter(&mut h, Modifiers::NONE);
    wait_for_ticks(&mut h, &dirs, "Enter saves", |t| t.get(&click).is_some_and(|t| t.note.ends_with("at all, twice")));
    assert!(h.query_by_label(BROKEN_HINT).is_none(), "Enter closes the box");

    h.get_by_label(&format!("{FAILED_PREFIX}{CLICK_STEP}")).click();
    h.run_steps(2);
    wait_for_ticks(&mut h, &dirs, "the cleared fail", |t| t.get(&click).is_none());
    assert!(h.query_by_label_contains("at all, twice").is_none(), "clearing the cross drops the note");
    assert!(h.query_by_label_contains("0 of 2 passed").is_some());
    assert_eq!(panel_rect(&h), chat);
}

/// Turns the mouse wheel over the panel's list by `dy` points (negative: down) and waits for it.
fn scroll_list(h: &mut Harness<'_, Native>, dy: f32) {
    let over = egui::pos2(panel_rect(h).center().x, (h.get_by_label(MORE_LABEL).rect().bottom() + h.get_by_label(POINT_LABEL).rect().top()) / 2.0);
    h.input_mut().events.push(Event::PointerMoved(over));
    let steps = (dy.abs() / 400.0).ceil() as usize;
    for _ in 0..steps {
        h.input_mut().events.push(Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: egui::vec2(0.0, dy / steps as f32),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: Modifiers::NONE,
        });
        h.run_steps(1);
    }
    h.run_steps(30);
}

/// The ✓ boxes of the steps the screen reader can reach, top to bottom.
fn mark_boxes(h: &Harness<'_, Native>) -> Vec<(String, egui::Rect)> {
    let mut boxes: Vec<_> =
        h.query_all_by_label_contains(PASSED_PREFIX).map(|n| (n.accesskit_node().label().map(|l| l.to_string()).unwrap_or_default(), n.rect())).collect();
    boxes.sort_by(|a, b| a.1.top().total_cmp(&b.1.top()));
    boxes
}

/// Finding 97: a step scrolled out of the list kept its screen-reader box, over the "More"
/// button, so a screen-reader click there toggled the step. Only steps inside the list's
/// visible part are there; scrolling brings the others in, at the same places.
#[test]
fn checklist_rows_scrolled_out_of_view_have_no_screen_reader_box() {
    let scratch = Scratch::new("helper-checklist-a11y");
    let long: Vec<Item> = (0..40).map(|i| Item::step("Mascot", &format!("Step {i:02} with a long text that wraps onto a second line"), "b2")).collect();
    write_list(&scratch, long);
    let (mut h, root) = build_helper_harness(&scratch, DEFAULT_SIZE);
    wait_for_hello(&mut h, &root);
    open_panel(&mut h);
    open_tab(&mut h, CHECKLIST_TAB);
    step_until_helper(&mut h, WAIT, "the list is read", |p| p.panel.checklist.list.is_some());
    h.run_steps(3);
    let panel = panel_rect(&h);
    // The list sits between the "More" header row and the "Point at it" row.
    let (top, bottom) = (h.get_by_label(MORE_LABEL).rect().bottom(), h.get_by_label(POINT_LABEL).rect().top());
    let check = |h: &Harness<'_, Native>, when: &str| {
        let boxes = mark_boxes(h);
        assert!(!boxes.is_empty() && boxes.len() < 40, "{when}: some steps, not all 40: {}", boxes.len());
        for (label, rect) in &boxes {
            assert!(rect.bottom() > top && rect.top() < bottom, "{when}: {label} at {rect:?} is outside the list ({top}..{bottom})");
        }
        boxes
    };
    let first = check(&h, "at the top");
    assert!(first[0].0.contains("Step 00"), "the first step shows first: {first:?}");

    scroll_list(&mut h, -16_000.0);
    let last = check(&h, "at the bottom");
    assert!(last.last().is_some_and(|(label, _)| label.contains("Step 39")), "scrolling reaches the last step: {last:?}");
    assert!(last.iter().all(|(label, _)| !label.contains("Step 00")), "the first step is gone at the bottom");
    assert_eq!(panel_rect(&h), panel, "the panel keeps its height");
}

/// Finding 45 (queue idea R-HELPER-LIST-HEIGHT): the list showed about 2 steps. The page above
/// the tools takes up to 440 points when the window has room (about 12 one-line steps), the
/// same height on every tab, and shrinks so the panel stays inside a small window.
#[test]
fn the_list_is_taller_when_the_window_has_room_and_the_panel_stays_inside_a_small_one() {
    for (size, min_steps) in [(DEFAULT_SIZE, 14), (egui::vec2(1000.0, 600.0), 1)] {
        let scratch = Scratch::new("helper-list-height");
        let short: Vec<Item> = (0..40).map(|i| Item::step("Mascot", &format!("Step {i:02}"), "b2")).collect();
        write_list(&scratch, short);
        let (mut h, root) = build_helper_harness_at(&scratch, size, 1.0);
        wait_for_hello(&mut h, &root);
        open_panel(&mut h);
        let chat = panel_rect(&h);
        h.run_steps(3);
        assert_eq!(panel_rect(&h), chat, "{size:?}: the panel does not move after it opens");
        open_tab(&mut h, CHECKLIST_TAB);
        step_until_helper(&mut h, WAIT, "the list is read", |p| p.panel.checklist.list.is_some());
        h.run_steps(3);
        let shown = mark_boxes(&h).len();
        assert!(shown >= min_steps, "{size:?}: {shown} steps in view, want {min_steps} or more");
        let panel = panel_rect(&h);
        assert_eq!(panel, chat, "{size:?}: the tabs keep one panel height");
        assert!(panel.top() >= 0.0 && panel.bottom() <= size.y, "{size:?}: the panel {panel:?} stays inside the window");
    }
}

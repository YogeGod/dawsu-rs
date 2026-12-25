//! GUI Test Helper (plan S6, test builds only): the "UI ideas" tab in the real app loop. An idea
//! is saved with its text and box picture, "Create HTML/PNG mockup" writes exactly one request,
//! "Send to queue" writes nothing before the confirm click and then one `queue_request`, Claude's
//! answers move the status and an id outside `ideas\` changes nothing, the thumbnail cache stays
//! at 24 textures, a thumbnail click shows the picture bigger, and the panel keeps one height
//! on every tab.

use super::test_helper::{build_helper_harness, click_at, open_panel, outbox_files, press, step_until_helper, type_text, wait_for_hello, with_helper};
use super::{CTRL, DEFAULT_SIZE, copy_fixture_map, open_copied_map, selection_count, total_hits};
use crate::Native;
use crate::debug_drawer::test_helper::{
    BoxShot, BoxTool, CHAT_TAB, FakeFrames, IDEA_BOX_LABEL, IDEA_TEXT_LABEL, IDEAS_TAB, MESSAGE_LABEL, MOCKUP_LABEL, NO_IDEAS, QUEUE_CONFIRM, QUEUE_LABEL,
    QUEUE_NO_LABEL, QUEUE_YES_LABEL, SAVE_IDEA_LABEL, THUMB_CACHE_CAP, Tab, ZOOM_CLOSE_LABEL, ZOOM_PREFIX, panel_area_id, zoom_area_id,
};
use dawsu_test_helper::ideas::store::{self, Event, NewIdea, Stage, load_status};
use dawsu_test_helper::{Envelope, HelperDirs, Message, Sender};
use dawsu_test_support::Scratch;
use eframe::egui::{self, Event as InputEvent, Modifiers, MouseWheelUnit};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(60);

fn panel_rect(h: &Harness<'_, Native>) -> egui::Rect {
    h.ctx.memory(|m| m.area_rect(panel_area_id())).expect("panel shown")
}

fn open_tab(h: &mut Harness<'_, Native>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(2);
}

/// Clicks `label`, then lets the tab scroll what it opened into view (one pass to draw it, one
/// to scroll, one to draw it there).
fn click(h: &mut Harness<'_, Native>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(4);
}

/// Lets the worker run for about half a second (two inbox polls).
fn settle(h: &mut Harness<'_, Native>) {
    for _ in 0..20 {
        h.step();
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn wait_for_files(h: &mut Harness<'_, Native>, root: &Path, kind: &str, n: usize) -> Vec<PathBuf> {
    let deadline = Instant::now() + WAIT;
    loop {
        let files = outbox_files(root, kind);
        if files.len() >= n {
            return files;
        }
        assert!(Instant::now() < deadline, "no {kind} within {WAIT:?}");
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn message(path: &Path) -> Message {
    serde_json::from_slice::<Envelope>(&fs::read(path).unwrap()).unwrap().message
}

/// An idea saved on disk before the app starts.
fn idea_on_disk(root: &Path, now_ms: u64, text: &str, png: Option<Vec<u8>>) -> String {
    let new = NewIdea { text, element: None, box_points: None, context_png: png };
    store::save_idea(&HelperDirs::new(root).ideas(), now_ms, &new).unwrap().id
}

fn stage_of(h: &Harness<'_, Native>, id: &str) -> Option<Stage> {
    with_helper(h, |p| p.panel.ideas.list.iter().find(|i| i.id == id).map(|i| i.status.status))
}

fn inbound(root: &Path, message: Message) {
    Sender::new(HelperDirs::new(root).inbox(), None).send(&Envelope::new("an-earlier-app-session", message)).unwrap();
}

#[test]
fn helper_ideas_tab_saves_an_idea_and_create_mockup_writes_exactly_one_request() {
    let scratch = Scratch::new("helper-ideas-mockup");
    let (mut h, root) = build_helper_harness(&scratch, DEFAULT_SIZE);
    wait_for_hello(&mut h, &root);
    open_panel(&mut h);
    let chat = panel_rect(&h);
    open_tab(&mut h, IDEAS_TAB);
    assert!(with_helper(&h, |p| p.panel.tab == Tab::Ideas));
    assert!(h.query_by_label(NO_IDEAS).is_some(), "no ideas yet");
    assert_eq!(panel_rect(&h), chat, "the ideas tab keeps the panel height");

    click(&mut h, IDEA_TEXT_LABEL);
    type_text(&mut h, "Make the play button bigger");
    click(&mut h, SAVE_IDEA_LABEL);
    step_until_helper(&mut h, WAIT, "the saved idea is listed", |p| p.panel.ideas.list.len() == 1);
    h.run_steps(2);
    let id = with_helper(&h, |p| p.panel.ideas.list[0].id.clone());
    let dir = HelperDirs::new(&root).ideas().join(&id);
    assert_eq!(fs::read_to_string(dir.join("idea.md")).unwrap(), "Make the play button bigger\n");
    assert!(!dir.join("context.png").exists() && !dir.join("element.json").exists(), "no context was given");
    assert_eq!(load_status(&dir).unwrap().status, Stage::New);
    assert!(with_helper(&h, |p| p.panel.ideas.draft.is_empty()), "the text box is empty again");
    assert!(h.query_by_label("Make the play button bigger").is_some(), "the first line is listed");
    assert_eq!(panel_rect(&h), chat, "a listed idea keeps the panel height");

    click(&mut h, MOCKUP_LABEL);
    let requests = wait_for_files(&mut h, &root, "mockup_request", 1);
    assert_eq!(message(&requests[0]), Message::MockupRequest { idea_id: id.clone(), dir: dawsu_foundation::display_path(&dir) });
    step_until_helper(&mut h, WAIT, "the list shows mockup asked", |p| p.panel.ideas.list[0].status.status == Stage::MockupAsked);
    h.run_steps(2);
    // The button is off now: a second click and more time write nothing more.
    h.get_by_label(MOCKUP_LABEL).click();
    settle(&mut h);
    assert_eq!(outbox_files(&root, "mockup_request").len(), 1, "exactly one request");
    let raw = fs::read_to_string(dir.join("status.json")).unwrap();
    assert!(raw.contains("\"status\": \"mockup asked\"") || raw.contains("\"status\":\"mockup asked\""), "{raw}");
    assert!(h.query_by_label("mockup asked").is_some(), "the status shows in the list");
    assert!(outbox_files(&root, "queue_request").is_empty());
    open_tab(&mut h, CHAT_TAB);
    assert_eq!(panel_rect(&h), chat);
}

#[test]
fn helper_send_to_queue_waits_for_the_confirm_click_and_writes_one_queue_request() {
    let scratch = Scratch::new("helper-ideas-queue");
    let root = scratch.path("data").join("test-helper");
    let id = idea_on_disk(&root, 1_796_965_020_123, "Show the BPM next to the title", None);
    let dir = HelperDirs::new(&root).ideas().join(&id);
    let (mut h, _) = build_helper_harness(&scratch, DEFAULT_SIZE);
    wait_for_hello(&mut h, &root);
    step_until_helper(&mut h, WAIT, "the idea on disk is listed", |p| p.panel.ideas.list.len() == 1);
    open_panel(&mut h);
    open_tab(&mut h, IDEAS_TAB);
    assert!(h.query_by_label(QUEUE_LABEL).is_none(), "no buttons before an idea is selected");
    click(&mut h, "Show the BPM next to the title");

    click(&mut h, QUEUE_LABEL);
    assert!(h.query_by_label(QUEUE_CONFIRM).is_some(), "Send to queue asks first");
    settle(&mut h);
    assert!(outbox_files(&root, "queue_request").is_empty(), "nothing is written before the confirm click");
    assert_eq!(load_status(&dir).unwrap().status, Stage::New);
    click(&mut h, QUEUE_NO_LABEL);
    assert!(h.query_by_label(QUEUE_CONFIRM).is_none());
    settle(&mut h);
    assert!(outbox_files(&root, "queue_request").is_empty(), "Not now writes nothing");

    click(&mut h, QUEUE_LABEL);
    click(&mut h, QUEUE_YES_LABEL);
    let requests = wait_for_files(&mut h, &root, "queue_request", 1);
    assert_eq!(message(&requests[0]), Message::QueueRequest { idea_id: id.clone(), dir: dawsu_foundation::display_path(&dir) });
    step_until_helper(&mut h, WAIT, "the list shows queue asked", |p| p.panel.ideas.list[0].status.status == Stage::QueueAsked);
    settle(&mut h);
    assert_eq!(outbox_files(&root, "queue_request").len(), 1, "exactly one queue_request");
    assert!(outbox_files(&root, "mockup_request").is_empty());
    assert_eq!(load_status(&dir).unwrap().status, Stage::QueueAsked);
    assert!(fs::read_to_string(dir.join("status.json")).unwrap().contains("queue asked"));
    assert!(h.query_by_label("queue asked").is_some());

    // Claude's skill added the proposal (from another app session: the status is on disk).
    inbound(&root, Message::Queued { idea_id: id.clone(), task_id: "T-7".into() });
    step_until_helper(&mut h, WAIT, "queued moves the idea on", |p| p.panel.ideas.list[0].status.status == Stage::SentToQueue);
    h.run_steps(2);
    assert!(h.query_by_label("sent to queue (T-7)").is_some());
    assert_eq!(load_status(&dir).unwrap().task_id.as_deref(), Some("T-7"));
}

#[test]
fn helper_an_inbound_idea_id_outside_ideas_is_rejected_and_changes_nothing() {
    let scratch = Scratch::new("helper-ideas-inbound");
    let root = scratch.path("data").join("test-helper");
    let ideas = HelperDirs::new(&root).ideas();
    let id = idea_on_disk(&root, 1_796_965_020_123, "Darker timeline", None);
    store::update_status(&ideas, &id, &Event::AskMockup, 1).unwrap();
    fs::create_dir_all(root.join("bugs")).unwrap();
    let (mut h, _) = build_helper_harness(&scratch, DEFAULT_SIZE);
    wait_for_hello(&mut h, &root);
    step_until_helper(&mut h, WAIT, "the idea is listed", |p| p.panel.ideas.list.len() == 1);

    for bad in ["..\\bugs\\evil", "../bugs/evil", "C:\\Windows\\evil"] {
        inbound(&root, Message::MockupReady { idea_id: bad.into(), html_only: false });
        inbound(&root, Message::Queued { idea_id: bad.into(), task_id: "T-1".into() });
    }
    // Well formed, but no such idea: nothing is made for it.
    inbound(&root, Message::Queued { idea_id: "20261211T045700999Z".into(), task_id: "T-2".into() });
    // The real one, last: once it shows, every message before it was read.
    inbound(&root, Message::MockupReady { idea_id: id.clone(), html_only: true });
    step_until_helper(&mut h, WAIT, "mockup_ready moves the real idea", |p| p.panel.ideas.list.first().is_some_and(|i| i.status.status == Stage::MockupReady));
    settle(&mut h);

    let names: Vec<String> = fs::read_dir(&ideas).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    assert_eq!(names, vec![id.clone()], "no idea folder was made");
    assert_eq!(fs::read_dir(root.join("bugs")).unwrap().count(), 0, "nothing was made outside ideas");
    assert!(!scratch.path("data").join("evil").exists());
    let status = load_status(&ideas.join(&id)).unwrap();
    assert_eq!((status.status, status.html_only, status.task_id), (Stage::MockupReady, true, None), "no stranger's task id");
    assert_eq!(stage_of(&h, &id), Some(Stage::MockupReady));
    open_panel(&mut h);
    open_tab(&mut h, IDEAS_TAB);
    assert!(h.query_by_label("mockup ready (HTML only)").is_some());
}

#[test]
fn helper_thirty_ideas_scrolled_end_to_end_keep_at_most_24_thumbnails() {
    let scratch = Scratch::new("helper-ideas-thumbs");
    let root = scratch.path("data").join("test-helper");
    let png = dawsu_test_helper::recording::encode_png(&[90u8; 32 * 18 * 4], 32, 18).unwrap();
    let ids: Vec<String> = (0..30).map(|i| idea_on_disk(&root, 1_796_965_020_000 + i * 1000, &format!("Idea number {i}"), Some(png.clone()))).collect();
    let (mut h, _) = build_helper_harness(&scratch, DEFAULT_SIZE);
    wait_for_hello(&mut h, &root);
    step_until_helper(&mut h, WAIT, "all 30 are listed", |p| p.panel.ideas.list.len() == 30);
    open_panel(&mut h);
    let chat = panel_rect(&h);
    open_tab(&mut h, IDEAS_TAB);
    settle(&mut h);
    let first = with_helper(&h, |p| p.panel.ideas.thumbs.len());
    assert!((1..=4).contains(&first), "only the rows on screen ask for a thumbnail: {first}");

    let over_list = panel_rect(&h).center();
    let mut most = 0;
    for _ in 0..80 {
        h.input_mut().events.push(InputEvent::PointerMoved(over_list));
        h.input_mut().events.push(InputEvent::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -60.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: Modifiers::NONE,
        });
        for _ in 0..3 {
            h.step();
            std::thread::sleep(Duration::from_millis(5));
            let now = with_helper(&h, |p| p.panel.ideas.thumbs.len());
            assert!(now <= THUMB_CACHE_CAP, "{now} thumbnails kept");
            most = most.max(now);
        }
    }
    step_until_helper(&mut h, WAIT, "the cache is full", |p| p.panel.ideas.thumbs.len() == THUMB_CACHE_CAP);
    assert_eq!(most, THUMB_CACHE_CAP);
    let (oldest, newest) = (ids[0].clone(), ids[29].clone());
    let key = |p: &crate::debug_drawer::test_helper::Helper, id: &str| p.panel.ideas.list.iter().find(|i| i.id == id).unwrap().thumb.as_ref().unwrap().key(id);
    let (oldest_key, newest_key) = with_helper(&h, |p| (key(p, &oldest), key(p, &newest)));
    assert!(with_helper(&h, |p| p.panel.ideas.thumbs.get(&oldest_key).is_some()), "the last row (the oldest idea) is drawn");
    assert!(with_helper(&h, |p| p.panel.ideas.thumbs.get(&newest_key).is_none()), "the first rows were dropped");
    assert_eq!(panel_rect(&h), chat, "a long list scrolls inside the same height");
}

#[test]
fn helper_drag_a_box_saves_its_picture_and_never_shoots_the_panel() {
    let scratch = Scratch::new("helper-ideas-box");
    let (mut h, root) = build_helper_harness(&scratch, DEFAULT_SIZE);
    wait_for_hello(&mut h, &root);
    let (fake, log) = FakeFrames::new(true);
    with_helper(&h, |p| p.recorder.source = Box::new(fake));
    open_panel(&mut h);
    open_tab(&mut h, IDEAS_TAB);
    click(&mut h, IDEA_BOX_LABEL);
    assert_eq!(with_helper(&h, |p| p.tools.boxes), BoxTool::Armed, "the box tool is out");
    assert!(with_helper(&h, |p| matches!(p.panel.ideas.shot, BoxShot::Boxing)));

    let (from, to) = (egui::pos2(60.0, 120.0), egui::pos2(260.0, 220.0));
    h.input_mut().events.push(InputEvent::PointerMoved(from));
    press(&mut h, from, true);
    h.run_steps(1);
    for t in [0.25, 0.5, 1.0] {
        h.input_mut().events.push(InputEvent::PointerMoved(from.lerp(to, t)));
        h.run_steps(1);
    }
    press(&mut h, to, false);
    // Step by step: the picture is asked for in a pass that drew no part of the helper.
    for _ in 0..20 {
        let before = h.ctx.cumulative_pass_nr();
        h.step();
        let after = h.ctx.cumulative_pass_nr();
        let asked_here = log.lock().unwrap().passes.iter().any(|p| (before..after).contains(p));
        assert!(!(asked_here && h.query_by_label(MESSAGE_LABEL).is_some()), "a picture was asked for in a pass that drew the panel");
        std::thread::sleep(Duration::from_millis(5));
    }
    step_until_helper(&mut h, WAIT, "the box picture arrives", |p| p.panel.ideas.picture.is_some());
    assert_eq!(log.lock().unwrap().passes.len(), 1, "one picture for one box");
    assert_eq!(log.lock().unwrap().warm_ups, 0);
    assert_eq!(with_helper(&h, |p| p.tools.boxes), BoxTool::Off, "the box tool is put away");
    assert_eq!(with_helper(&h, |p| p.panel.ideas.picture.as_ref().unwrap().size), [200, 100]);
    h.run_steps(2);
    assert!(h.query_by_label_contains("Box picture: 200x100").is_some(), "the panel is back and says what goes with the idea");

    click(&mut h, IDEA_TEXT_LABEL);
    type_text(&mut h, "Less space here");
    click(&mut h, SAVE_IDEA_LABEL);
    step_until_helper(&mut h, WAIT, "the idea is saved", |p| p.panel.ideas.list.len() == 1);
    let id = with_helper(&h, |p| p.panel.ideas.list[0].id.clone());
    let dir = HelperDirs::new(&root).ideas().join(&id);
    let picture = image::open(dir.join("context.png")).unwrap();
    assert_eq!((picture.width(), picture.height()), (200, 100));
    let element: serde_json::Value = serde_json::from_slice(&fs::read(dir.join("element.json")).unwrap()).unwrap();
    assert_eq!(element["box_points"]["min"], serde_json::json!([60.0, 120.0]), "{element}");
    assert!(with_helper(&h, |p| p.panel.ideas.picture.is_none()), "the context goes with one idea only");
}

/// Clicks the idea's thumbnail and waits until its picture is shown bigger.
fn zoom_in(h: &mut Harness<'_, Native>, text: &str) -> egui::Rect {
    h.get_by_label(&format!("{ZOOM_PREFIX}{text}")).click();
    step_until_helper(h, WAIT, "the bigger picture arrives", |p| p.panel.ideas.zoom.has_picture());
    h.run_steps(2);
    assert!(h.query_by_label(ZOOM_CLOSE_LABEL).is_some(), "the bigger picture has its Close button");
    h.ctx.memory(|m| m.area_rect(zoom_area_id())).expect("the bigger picture is drawn")
}

fn zoomed(h: &Harness<'_, Native>) -> bool {
    with_helper(h, |p| p.panel.ideas.zoom.is_open()) || h.query_by_label(ZOOM_CLOSE_LABEL).is_some()
}

#[test]
fn helper_a_thumbnail_click_shows_the_picture_bigger_and_close_esc_or_a_click_outside_put_it_away() {
    let scratch = Scratch::new("helper-ideas-zoom");
    let root = scratch.path("data").join("test-helper");
    let png = dawsu_test_helper::recording::encode_png(&[120u8; 640 * 360 * 4], 640, 360).unwrap();
    idea_on_disk(&root, 1_796_965_020_000, "Wider meter", Some(png));
    let (mut h, _) = build_helper_harness(&scratch, DEFAULT_SIZE);
    wait_for_hello(&mut h, &root);
    step_until_helper(&mut h, WAIT, "the idea is listed", |p| p.panel.ideas.list.len() == 1);
    open_panel(&mut h);
    open_tab(&mut h, IDEAS_TAB);
    step_until_helper(&mut h, WAIT, "the thumbnail arrives", |p| p.panel.ideas.thumbs.len() == 1);
    h.run_steps(2);

    let big = zoom_in(&mut h, "Wider meter");
    assert!(big.width() >= 640.0 && big.height() >= 360.0, "the picture is shown at its own size, not 160x90: {big:?}");
    assert!(h.ctx.content_rect().contains_rect(big), "it stays inside the window: {big:?}");
    h.get_by_label(ZOOM_CLOSE_LABEL).click();
    h.run_steps(2);
    assert!(!zoomed(&h), "Close puts it away");

    zoom_in(&mut h, "Wider meter");
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(!zoomed(&h), "Esc puts it away");

    let big = zoom_in(&mut h, "Wider meter");
    click_at(&mut h, egui::pos2(big.left() / 2.0, big.top() / 2.0));
    assert!(!zoomed(&h), "a click outside puts it away");

    // The picture may cover the tab buttons, so the tab is changed in the state.
    zoom_in(&mut h, "Wider meter");
    with_helper(&h, |p| p.panel.tab = Tab::Chat);
    h.run_steps(2);
    assert!(!zoomed(&h), "leaving the tab puts it away");
    with_helper(&h, |p| p.panel.tab = Tab::Ideas);
    h.run_steps(2);
    assert!(!zoomed(&h), "and it does not come back by itself");
}

#[test]
fn helper_a_click_outside_the_bigger_picture_closes_it_and_never_reaches_the_timeline() {
    let scratch = Scratch::new("helper-ideas-zoom-click");
    let root = scratch.path("data").join("test-helper");
    // A small picture (drawn at most 2x, so 320x180 points), so the timeline has room around it.
    let png = dawsu_test_helper::recording::encode_png(&[120u8; 160 * 90 * 4], 160, 90).unwrap();
    idea_on_disk(&root, 1_796_965_020_000, "Wider meter", Some(png));
    let map = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Save Pack (dawsu! tests) [Test].osu");
    let (mut h, _) = build_helper_harness(&scratch, DEFAULT_SIZE);
    wait_for_hello(&mut h, &root);
    open_copied_map(&mut h, map);
    h.state_mut().app.reset_fresh_open_for_tests();
    h.run_steps(2);
    let timeline = h.state().view.drop_geom.timeline;
    // Select before the panel opens: the open chat box takes the keyboard.
    h.key_press_modifiers(CTRL, egui::Key::A);
    h.run_steps(2);
    let (hits, selected) = (total_hits(h.state()), selection_count(h.state()));
    assert!(selected > 0, "Ctrl+A selected the hits");
    // Control first: find a spot in the lanes where a click changes the map or the selection,
    // then undo that change. Spots where the picture or the panel will be are skipped.
    let picture_zone = egui::Rect::from_center_size(h.ctx.content_rect().center(), egui::vec2(420.0, 300.0));
    let candidates = (1..12)
        .flat_map(|i| [0.3, 0.4, 0.5].map(|x| (x, i)))
        .map(|(x, i)| egui::pos2(timeline.left() + timeline.width() * x, timeline.top() + timeline.height() * i as f32 / 12.0));
    let mut spot = None;
    for at in candidates.filter(|at| !picture_zone.contains(*at)) {
        click_at(&mut h, at);
        if (total_hits(h.state()), selection_count(h.state())) != (hits, selected) {
            if total_hits(h.state()) != hits {
                h.key_press_modifiers(CTRL, egui::Key::Z);
            }
            h.key_press_modifiers(CTRL, egui::Key::A);
            h.run_steps(2);
            spot = Some(at);
            break;
        }
    }
    let spot = spot.expect("control: a click somewhere in the timeline lanes changes the map or the selection");
    assert_eq!((total_hits(h.state()), selection_count(h.state())), (hits, selected), "the control click was undone");
    step_until_helper(&mut h, WAIT, "the idea is listed", |p| p.panel.ideas.list.len() == 1);
    open_panel(&mut h);
    open_tab(&mut h, IDEAS_TAB);
    step_until_helper(&mut h, WAIT, "the thumbnail arrives", |p| p.panel.ideas.thumbs.len() == 1);
    h.run_steps(2);

    let big = zoom_in(&mut h, "Wider meter");
    assert!(!big.contains(spot) && !panel_rect(&h).contains(spot), "the spot {spot:?} is on the timeline {timeline:?}, outside the picture {big:?}");
    click_at(&mut h, spot);
    assert!(!zoomed(&h), "a click outside puts the picture away");
    assert_eq!(total_hits(h.state()), hits, "no hit added by the closing click");
    assert_eq!(selection_count(h.state()), selected, "selection unchanged by the closing click");
}

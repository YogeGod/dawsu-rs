//! GUI Test Helper (plan S4, test builds only): "Record a bug" in the real app loop, with a fake
//! picture source (kittest answers a real screenshot request with a GPU render). The panel is
//! never in a picture, a saved bug holds the box pictures and the map's path only, Record is
//! refused in a window larger than 1920x1080 pixels, and the helper's Enter and Esc never reach
//! the app. `render_helper_capture_*` checks the real screenshot path and is off by default:
//! `cargo test -p dawsu-native --features test-helper --lib render_helper_capture -- --ignored`

use super::test_helper::{build_helper_harness, build_helper_harness_at, open_panel, outbox_files, step_until_helper, type_text, wait_for_hello, with_helper};
use super::test_helper_pick::{drag, editor_with_map, small_app};
use super::{DEFAULT_SIZE, press, selection_count, total_hits};
use crate::debug_drawer::test_helper::{
    self as helper, BoxTool, DISCARD_LABEL, EguiFrames, FakeFrames, FrameLog, MASCOT_LABEL, MESSAGE_LABEL, NOTE_LABEL, POINT_LABEL, RECORD_LABEL,
    RECORD_NOW_LABEL, RecAction, SAVE_LABEL, STOP_LABEL, Stage,
};
use dawsu_application::HelperPreferences;
use dawsu_test_helper::bug::{AppState, BugMeta};
use dawsu_test_helper::recording::{EndReason, TOO_LARGE};
use dawsu_test_helper::{Envelope, Message};
use dawsu_test_support::Scratch;
use eframe::egui::{self, Event, Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const WAIT: Duration = Duration::from_secs(60);

/// Puts a fake picture source in the recorder; returns its log.
fn install_fake<S>(h: &Harness<'_, S>, auto: bool) -> Arc<Mutex<FrameLog>> {
    let (fake, log) = FakeFrames::new(auto);
    with_helper(h, |p| p.recorder.source = Box::new(fake));
    log
}

fn stage_name<S>(h: &Harness<'_, S>) -> &'static str {
    with_helper(h, |p| match p.recorder.stage {
        Stage::Off => "off",
        Stage::Boxing => "boxing",
        Stage::Recording(_) => "recording",
        Stage::Review(_) => "review",
    })
}

fn recording_line<S>(h: &Harness<'_, S>) -> Option<&'static str> {
    with_helper(h, |p| p.panel.bubble.as_ref().filter(|b| b.event == helper::QuipEvent::RecordBegun).map(|b| b.text))
}

/// Opens the panel, presses "Record a bug" and checks the box tool is out.
fn begin<S>(h: &mut Harness<'_, S>) {
    open_panel(h);
    // The third button fits in the tools row (a wrap would break the panel's fixed height).
    let (record, point) = (h.get_by_label(RECORD_LABEL).rect(), h.get_by_label(POINT_LABEL).rect());
    assert!((record.center().y - point.center().y).abs() < 1.0, "one row: {record:?} and {point:?}");
    h.get_by_label(RECORD_LABEL).click();
    h.run_steps(2);
    assert_eq!(stage_name(h), "boxing");
    assert_eq!(with_helper(h, |p| p.tools.boxes), BoxTool::Armed, "the box tool is out");
}

fn key<S>(h: &mut Harness<'_, S>, key: Key) {
    for pressed in [true, false] {
        h.input_mut().events.push(Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE });
    }
    h.run_steps(1);
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> T {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

/// The one bug folder under `root\bugs`.
fn only_bug(root: &Path) -> PathBuf {
    let dirs: Vec<PathBuf> = fs::read_dir(root.join("bugs")).unwrap().map(|e| e.unwrap().path()).collect();
    assert_eq!(dirs.len(), 1, "{dirs:?}");
    dirs.into_iter().next().unwrap()
}

#[test]
fn helper_record_a_bug_collapses_the_panel_and_saves_the_box_and_the_map_path_only() {
    let scratch = Scratch::new("helper-record");
    let (mut h, root) = editor_with_map(&scratch);
    let map = h.state().app.document().expect("map open").path.clone();
    let log = install_fake(&h, true);
    let timeline = h.state().view.drop_geom.timeline;
    let (from, to) = (timeline.center() - egui::vec2(120.0, 40.0), timeline.center() + egui::vec2(80.0, 30.0));
    let (hits, selected) = (total_hits(h.state()), selection_count(h.state()));
    begin(&mut h);
    assert_eq!(log.lock().unwrap().warm_ups, 1, "one warm-up shot when the box tool opens");
    assert_eq!(recording_line(&h), None, "opening the box tool is not recording");
    drag(&mut h, from, to);
    let box_points = egui::Rect::from_two_pos(from, to);
    assert_eq!(with_helper(&h, |p| p.tools.boxes), BoxTool::Done(box_points));
    assert!(h.query_by_label(RECORD_NOW_LABEL).is_some(), "the Record bar is next to the box");
    assert!(log.lock().unwrap().passes.is_empty(), "nothing is recorded before Record");
    assert_eq!(recording_line(&h), None, "a selected box still needs Record");

    h.get_by_label(RECORD_NOW_LABEL).click();
    // Step by step: no picture is asked for in a pass that drew the panel.
    let mut recording_passes = 0;
    for _ in 0..90 {
        let before = h.ctx.cumulative_pass_nr();
        h.step();
        let after = h.ctx.cumulative_pass_nr();
        let panel_shown = h.query_by_label(MESSAGE_LABEL).is_some();
        let asked_here = log.lock().unwrap().passes.iter().any(|p| (before..after).contains(p));
        assert!(!(asked_here && panel_shown), "a picture was asked for in a pass that drew the panel (passes {before}..{after})");
        if asked_here {
            // Simulated time can outrun the real encoder and fill its four-picture queue.
            let picture = log.lock().unwrap().last_frame.clone();
            let deadline = std::time::Instant::now() + WAIT;
            while picture.strong_count() != 0 {
                assert!(std::time::Instant::now() < deadline, "the encoder did not release the requested picture");
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        if stage_name(&h) == "recording" {
            recording_passes += 1;
            if recording_passes > 1 {
                assert!(h.query_by_label(MESSAGE_LABEL).is_none() && h.query_by_label(MASCOT_LABEL).is_none(), "the panel is collapsed");
            }
            // egui hides a new area for its first (sizing) pass.
            if recording_passes > 2 {
                assert!(h.query_by_label(STOP_LABEL).is_some(), "the collapsed mascot is shown away from the box");
                let line = recording_line(&h).expect("Record triggered a line");
                assert!(!h.get_by_label(line).rect().intersects(box_points), "the bubble stays outside the recording");
            }
        }
    }
    let asked = log.lock().unwrap().passes.len();
    assert!((5..=7).contains(&asked), "about 1.5 s of pictures at 4 per second: {asked}");
    assert_eq!(with_helper(&h, |p| p.tools.boxes), BoxTool::Off, "Record used up the box");
    assert!(recording_line(&h).is_some(), "Record replaced the previous bubble with the recording line");
    // A click on the collapsed mascot stops the recording.
    h.get_by_label(STOP_LABEL).click();
    step_until_helper(&mut h, WAIT, "the review", |p| matches!(&p.recorder.stage, Stage::Review(r) if r.frames.is_some()));
    let asked = log.lock().unwrap().passes.len() as u32;
    let frames = with_helper(&h, |p| match &p.recorder.stage {
        Stage::Review(r) => r.frames,
        _ => None,
    });
    assert_eq!(frames, Some((asked, EndReason::Stopped)), "every picture asked for was kept");

    h.get_by_role_and_label(egui::accesskit::Role::MultilineTextInput, NOTE_LABEL).click();
    h.run_steps(1);
    type_text(&mut h, "The hit flickers.");
    h.get_by_label(SAVE_LABEL).click();
    step_until_helper(&mut h, WAIT, "the bug saved", |p| matches!(p.recorder.stage, Stage::Off));
    assert_eq!((total_hits(h.state()), selection_count(h.state())), (hits, selected), "recording changed nothing in the editor");

    let bug = only_bug(&root);
    let id = bug.file_name().unwrap().to_string_lossy().into_owned();
    let files: BTreeSet<String> = fs::read_dir(&bug).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    let mut expected: BTreeSet<String> = ["clip.gif", "note.md", "state.json", "meta.json"].map(String::from).into();
    expected.extend((0..asked as usize).map(dawsu_test_helper::bug::frame_file));
    assert_eq!(files, expected);
    let meta: BugMeta = read_json(&bug.join("meta.json"));
    let size = [box_points.width().round() as u32, box_points.height().round() as u32];
    assert!(meta.frames.iter().all(|f| [f.width, f.height] == size && !f.clamped), "every frame is the box at ppp 1: {:?}", meta.frames);
    assert_eq!((meta.frame_count, meta.dropped, meta.end_reason), (asked, 0, Some(EndReason::Stopped)));
    let state: AppState = read_json(&bug.join("state.json"));
    assert_eq!(state.map_path, Some(dawsu_foundation::display_path(&map)));
    assert_eq!((state.screen.as_str(), state.mode.as_str()), ("Editor", "Hitsounds"));
    assert!(fs::read_to_string(bug.join("note.md")).unwrap().contains("The hit flickers."));
    // The map is named, never copied: no file holds a piece of it.
    let osu = fs::read(&map).unwrap();
    let hit_objects = &osu[osu.windows(13).position(|w| w == b"[HitObjects]\n" || w == b"[HitObjects]\r").expect("map has hit objects")..][..40];
    for file in &files {
        let bytes = fs::read(bug.join(file)).unwrap();
        assert!(!contains(&bytes, b"osu file format") && !contains(&bytes, hit_objects), "{file} holds map bytes");
    }
    let saved = outbox_files(&root, "bug_saved");
    assert_eq!(saved.len(), 1);
    let envelope: Envelope = read_json(&saved[0]);
    assert_eq!(envelope.message, Message::BugSaved { bug_id: id.clone(), dir: dawsu_foundation::display_path(&bug) });
    assert_eq!(state.session, envelope.session);
    assert!(with_helper(&h, |p| p.panel.lines.iter().any(|l| l.text.contains(&id))), "the chat says where the bug is");
}

#[test]
fn helper_record_keeps_the_recording_after_a_failed_save_so_save_can_be_pressed_again() {
    let scratch = Scratch::new("helper-record-save-fails");
    let (mut h, root) = editor_with_map(&scratch);
    install_fake(&h, true);
    let timeline = h.state().view.drop_geom.timeline;
    begin(&mut h);
    drag(&mut h, timeline.center() - egui::vec2(60.0, 20.0), timeline.center() + egui::vec2(60.0, 20.0));
    h.get_by_label(RECORD_NOW_LABEL).click();
    h.run_steps(30);
    h.get_by_label(STOP_LABEL).click();
    step_until_helper(&mut h, WAIT, "the review", |p| matches!(&p.recorder.stage, Stage::Review(r) if r.frames.is_some()));
    // A file where the bugs folder goes: the save fails.
    let bugs = root.join("bugs");
    fs::remove_dir(&bugs).unwrap();
    fs::write(&bugs, b"").unwrap();
    h.get_by_label(SAVE_LABEL).click();
    step_until_helper(&mut h, WAIT, "the failure told", |p| p.panel.lines.iter().any(|l| l.text.contains("could not be saved")));
    h.run_steps(2);
    assert!(with_helper(&h, |p| matches!(&p.recorder.stage, Stage::Review(r) if r.frames.is_some() && !r.saving)), "the review stays after a failed save");
    fs::remove_file(&bugs).unwrap();
    fs::create_dir(&bugs).unwrap();
    h.get_by_label(SAVE_LABEL).click();
    step_until_helper(&mut h, WAIT, "the bug saved", |p| matches!(p.recorder.stage, Stage::Off));
    let bug = only_bug(&root);
    let meta: BugMeta = read_json(&bug.join("meta.json"));
    assert!(meta.frame_count > 0 && bug.join(dawsu_test_helper::bug::frame_file(0)).is_file(), "the second Save wrote the kept frames");
    let state: AppState = read_json(&bug.join("state.json"));
    assert!(state.map_path.is_some(), "the state was kept for the second Save");
}

#[test]
fn helper_record_is_refused_in_a_window_larger_than_1920x1080_pixels() {
    let scratch = Scratch::new("helper-record-large");
    // 1600x900 points = 2000x1125 pixels at 125 %.
    let (mut h, _) = build_helper_harness_at(&scratch, DEFAULT_SIZE, 1.25);
    let log = install_fake(&h, true);
    open_panel(&mut h);
    h.get_by_label(RECORD_LABEL).click();
    h.run_steps(2);
    assert_eq!(stage_name(&h), "off");
    assert_eq!(with_helper(&h, |p| p.tools.boxes), BoxTool::Off);
    // The whole sentence is on screen: it wraps inside the panel, never cut to one line.
    let said = h.get_by_label(TOO_LARGE).rect();
    let panel = h.ctx.memory(|m| m.area_rect(helper::panel_area_id())).expect("panel shown");
    assert!(panel.contains_rect(said) && said.height() > 20.0, "the refusal wraps inside the panel: {said:?} in {panel:?}");
    assert_eq!(log.lock().unwrap().warm_ups, 0);
    // Said once: closing the panel puts the refusal away.
    with_helper(&h, |p| p.panel.open = false);
    h.run_steps(2);
    open_panel(&mut h);
    assert!(h.query_by_label(TOO_LARGE).is_none(), "the refusal is gone after the panel closed");
}

/// A small app that keeps every key it sees, with the helper drawn at the end of the pass.
#[derive(Default)]
struct Keys {
    seen: Vec<Key>,
}

fn keys_harness(scratch: &Scratch) -> (Harness<'static, Keys>, PathBuf) {
    small_app(scratch, |ui, keys: &mut Keys| {
        ui.input(|i| {
            for event in &i.events {
                if let Event::Key { key, pressed: true, .. } = event {
                    keys.seen.push(*key);
                }
            }
        });
        ui.label("app");
    })
}

fn drag_any<S>(h: &mut Harness<'_, S>, from: egui::Pos2, to: egui::Pos2) {
    h.input_mut().events.push(Event::PointerMoved(from));
    press(h, from, true);
    h.input_mut().events.push(Event::PointerMoved(to));
    h.run_steps(1);
    press(h, to, false);
    h.step();
}

#[test]
fn helper_record_keeps_the_bubble_out_of_the_crop_when_only_the_mascot_fits() {
    let scratch = Scratch::new("helper-record-bubble");
    let (mut h, root) = keys_harness(&scratch);
    wait_for_hello(&mut h, &root);
    install_fake(&h, true);
    begin(&mut h);
    let screen = h.ctx.content_rect();
    with_helper(&h, |p| {
        let home = p.panel.mascot_rect(screen);
        let crop = egui::Rect::from_min_max(screen.min, egui::pos2(home.left() - 10.0, screen.bottom()));
        p.tools.boxes = BoxTool::Done(crop);
        p.act_for_test(&h.ctx, RecAction::Record);
    });
    h.run_steps(4);
    assert!(h.query_by_label(STOP_LABEL).is_some());
    let line = recording_line(&h).expect("recording started");
    assert!(h.query_by_label(line).is_none(), "the bubble would be in the clip");
}

#[test]
fn helper_record_takes_enter_and_esc_and_the_app_never_sees_them() {
    let scratch = Scratch::new("helper-record-keys");
    let (mut h, root) = keys_harness(&scratch);
    wait_for_hello(&mut h, &root);
    install_fake(&h, true);
    begin(&mut h);
    drag_any(&mut h, egui::pos2(100.0, 100.0), egui::pos2(400.0, 300.0));
    assert!(h.ctx.memory(|m| m.focused()).is_none(), "no text box has the keyboard");
    key(&mut h, Key::Enter);
    h.run_steps(3);
    assert_eq!(stage_name(&h), "recording", "Enter pressed Record");
    assert!(recording_line(&h).is_some());
    key(&mut h, Key::Escape);
    step_until_helper(&mut h, WAIT, "the review", |p| matches!(&p.recorder.stage, Stage::Review(r) if r.frames.is_some()));
    assert_eq!(recording_line(&h), None, "no recording line during review");
    assert!(with_helper(&h, |p| matches!(&p.recorder.stage, Stage::Review(r) if r.frames.is_some_and(|f| f.1 == EndReason::Stopped))), "Esc stopped it");
    assert!(!h.state().seen.contains(&Key::Enter) && !h.state().seen.contains(&Key::Escape), "the app saw {:?}", h.state().seen);
    h.get_by_label(DISCARD_LABEL).click();
    h.run_steps(2);
    assert_eq!(stage_name(&h), "off");
    let bugs = fs::read_dir(root.join("bugs")).map_or(0, |d| d.count());
    assert_eq!(bugs, 0, "Discard writes nothing");
    // Control: with the helper idle, the same keys reach the app.
    key(&mut h, Key::Enter);
    key(&mut h, Key::Escape);
    assert!(h.state().seen.contains(&Key::Enter) && h.state().seen.contains(&Key::Escape), "control: {:?}", h.state().seen);
}

/// The real screenshot path (GPU group by name; the command is at the top of this file): a recording
/// filled through egui's screenshot callback keeps opaque pictures of the box at the box's pixel size.
#[test]
#[ignore = "needs a real render, about 0.4 s for each picture"]
fn render_helper_capture_fills_a_recording_through_the_real_callback() {
    let scratch = Scratch::new("helper-capture");
    let (mut h, root) = build_helper_harness(&scratch, DEFAULT_SIZE);
    wait_for_hello(&mut h, &root);
    with_helper(&h, |p| p.recorder.source = Box::new(EguiFrames));
    let ctx = h.ctx.clone();
    let box_points = egui::Rect::from_min_size(egui::pos2(40.0, 30.0), egui::vec2(300.0, 160.0));
    with_helper(&h, |p| {
        p.recorder.stage = Stage::Boxing;
        p.tools.boxes = BoxTool::Done(box_points);
        p.act_for_test(&ctx, RecAction::Record);
    });
    // A software (WARP) render takes about 0.4 s per picture here, against egui's fake 1/60 s
    // per step, so 20 pictures would pass the worker's 7 s wall-clock timeout: stop after 4.
    let delivered = |p: &helper::Helper| match &p.recorder.stage {
        Stage::Recording(r) => r.counters.delivered.load(std::sync::atomic::Ordering::SeqCst),
        _ => 0,
    };
    step_until_helper(&mut h, Duration::from_secs(30), "4 real pictures", |p| delivered(p) >= 4);
    with_helper(&h, |p| p.act_for_test(&ctx, RecAction::Stop));
    step_until_helper(&mut h, Duration::from_secs(30), "the review", |p| matches!(&p.recorder.stage, Stage::Review(r) if r.frames.is_some()));
    h.run_steps(2); // the panel opens for the review
    h.get_by_label(SAVE_LABEL).click();
    step_until_helper(&mut h, Duration::from_secs(30), "the bug saved", |p| matches!(p.recorder.stage, Stage::Off));
    let bug = only_bug(&root);
    let meta: BugMeta = read_json(&bug.join("meta.json"));
    // `Stopped` (not `Hidden`): every picture asked for came back through the callback.
    assert_eq!((meta.end_reason, meta.dropped, meta.unusable), (Some(EndReason::Stopped), 0, 0), "{meta:?}");
    assert!(meta.frame_count >= 4, "{meta:?}");
    for frame in &meta.frames {
        let img = image::open(bug.join(&frame.file)).unwrap().to_rgba8();
        assert_eq!([img.width(), img.height()], [300, 160], "{}", frame.file);
        assert!(img.pixels().all(|p| p[3] == 255), "{} is opaque", frame.file);
    }
}

#[test]
fn turning_the_helper_off_and_on_puts_the_recording_under_review_away() {
    let switches: [fn(&mut HelperPreferences, bool); 2] = [|p, on| p.enabled = on, |p, on| p.developer = on];
    for switch in switches {
        let scratch = Scratch::new("helper-record-turned-off");
        let (mut h, root) = build_helper_harness(&scratch, DEFAULT_SIZE);
        wait_for_hello(&mut h, &root);
        install_fake(&h, true);
        begin(&mut h);
        with_helper(&h, |p| {
            p.tools.boxes = BoxTool::Done(egui::Rect::from_min_size(egui::pos2(100.0, 100.0), egui::vec2(200.0, 100.0)));
            p.act_for_test(&h.ctx, RecAction::Record);
        });
        h.run_steps(20);
        with_helper(&h, |p| p.act_for_test(&h.ctx, RecAction::Stop));
        step_until_helper(&mut h, WAIT, "the review", |p| matches!(&p.recorder.stage, Stage::Review(r) if r.frames.is_some()));
        for on in [false, true] {
            h.state_mut().app.update_preferences(|p| switch(&mut p.helper, on));
            h.run_steps(2);
        }
        assert_eq!(stage_name(&h), "off", "the pictures went with the helper thread");
        if !with_helper(&h, |p| p.panel.open) {
            open_panel(&mut h);
        }
        assert!(h.query_by_label(MESSAGE_LABEL).is_some(), "the panel opens as usual");
        assert!(h.query_by_label(SAVE_LABEL).is_none(), "nothing is left to save");
    }
}

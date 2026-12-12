use super::fake::{FakeFrames, Log};
use super::*;
use eframe::egui::{Event, Modifiers, pos2};
use std::sync::Mutex;

fn screen() -> Rect {
    Rect::from_min_size(egui::Pos2::ZERO, vec2(1600.0, 900.0))
}

fn boxed(rect: Rect) -> BoxTool {
    BoxTool::Done(rect)
}

/// A recorder with a fake source, already in the box stage.
fn recorder(auto: bool) -> (Recorder, Arc<Mutex<Log>>) {
    let (fake, log) = FakeFrames::new(auto);
    let rec = Recorder { stage: Stage::Boxing, source: Box::new(fake), ..Recorder::default() };
    (rec, log)
}

/// A context whose window is 1600x900 points at `ppp` (one pass run, so `content_rect` is set).
fn context(ppp: f32) -> egui::Context {
    let ctx = egui::Context::default();
    ctx.set_pixels_per_point(ppp);
    let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(screen()), ..Default::default() }, |_| {});
    out.textures_delta.clear();
    ctx
}

#[test]
fn record_is_refused_without_a_box() {
    let (mut rec, _) = recorder(true);
    let mut tool = BoxTool::Armed;
    assert_eq!(rec.start(screen(), 1.0, &mut tool).err(), Some(Refused::NoBox));
    let mut tool = boxed(Rect::from_min_size(pos2(2000.0, 1000.0), vec2(50.0, 50.0)));
    assert_eq!(rec.start(screen(), 1.0, &mut tool).err(), Some(Refused::NoBox), "a box outside the window is no box");
    assert!(matches!(rec.stage, Stage::Boxing));
}

#[test]
fn record_is_refused_in_a_window_larger_than_1920x1080_pixels() {
    let ctx = context(1.25); // 2000x1125 pixels
    let (mut rec, log) = recorder(true);
    rec.stage = Stage::Off;
    let mut tool = BoxTool::Off;
    assert_eq!(rec.begin(&ctx, &mut tool), Err(Refused::TooLarge));
    assert_eq!(tool, BoxTool::Off, "the box tool stays away");
    assert_eq!(log.lock().unwrap().warm_ups, 0, "no warm-up shot in a window too large to record");
    assert_eq!(rec.message.as_deref(), Some(TOO_LARGE));
    // The same window at 100 % may record.
    let ctx = context(1.0);
    assert_eq!(rec.begin(&ctx, &mut tool), Ok(()));
    assert_eq!(tool, BoxTool::Armed);
    assert_eq!(log.lock().unwrap().warm_ups, 1, "one warm-up shot when the box tool opens");
    assert!(log.lock().unwrap().passes.is_empty(), "the warm-up is not a picture of the bug");
    // Record checks again (the window may have grown since the drag).
    let mut tool = boxed(Rect::from_min_size(pos2(10.0, 10.0), vec2(100.0, 100.0)));
    assert_eq!(rec.start(screen(), 1.25, &mut tool).err(), Some(Refused::TooLarge));
}

#[test]
fn the_box_is_clamped_to_the_window_and_taken_from_the_box_tool() {
    let (mut rec, _) = recorder(true);
    let mut tool = boxed(Rect::from_min_max(pos2(1500.0, 800.0), pos2(1700.0, 1000.0)));
    let started = rec.start(screen(), 1.0, &mut tool).unwrap();
    assert_eq!(started.box_points.min, [1500.0, 800.0]);
    assert_eq!(started.box_points.max, [1600.0, 900.0]);
    assert_eq!(tool, BoxTool::Off, "the Done box is used up");
    assert!(rec.wants_state, "the app state is taken on the next pass");
}

/// Starts a recording and runs `step` at the given egui times; returns the finish and the
/// last wake.
fn run(rec: &mut Recorder, ctx: &egui::Context, times: impl IntoIterator<Item = f64>) -> (Option<Finished>, Wake) {
    let mut finished = None;
    let mut wake = Wake::None;
    for now in times {
        let (f, w) = rec.step(ctx, now);
        finished = finished.or(f);
        wake = w;
    }
    (finished, wake)
}

fn recording(auto: bool) -> (Recorder, Arc<Mutex<Log>>, Started) {
    let (mut rec, log) = recorder(auto);
    let mut tool = boxed(Rect::from_min_size(pos2(100.0, 100.0), vec2(200.0, 100.0)));
    let started = rec.start(screen(), 1.0, &mut tool).unwrap();
    (rec, log, started)
}

#[test]
fn the_first_picture_comes_one_pass_after_record_and_none_in_that_pass() {
    let ctx = context(1.0);
    let (mut rec, log, _started) = recording(true);
    assert_eq!(rec.step(&ctx, 10.0), (None, Wake::Now), "the Record pass still drew the panel");
    assert!(log.lock().unwrap().passes.is_empty());
    let _ = rec.step(&ctx, 10.02);
    assert_eq!(log.lock().unwrap().passes.len(), 1, "picture 0 on the first collapsed pass");
}

#[test]
fn recording_stops_asking_after_20_pictures() {
    let ctx = context(1.0);
    let (mut rec, log, started) = recording(true);
    // Fast frames: 50 ms apart for 6 s. The worker side reads the channel as it fills.
    let mut taken = 0;
    let mut finished = None;
    let mut finished_at = None;
    for i in 0..120 {
        let now = f64::from(i) * 0.05;
        let (f, _) = rec.step(&ctx, now);
        if f.is_some() && finished.is_none() {
            finished_at = Some(now);
        }
        finished = finished.or(f);
        taken += started.shots.try_iter().count();
    }
    assert_eq!(finished, Some(Finished { asked: MAX_FRAMES, stopped: false }));
    // Picture 19 is asked for at 4.75 s after picture 0 (pass 1 at 0.05 s): the worker hears at once, not at 5 s.
    assert!(finished_at.is_some_and(|t| (t - 4.8).abs() < 1e-9), "the stop comes with the 20th picture: {finished_at:?}");
    assert_eq!(log.lock().unwrap().passes.len(), MAX_FRAMES as usize);
    assert_eq!(taken, MAX_FRAMES as usize);
    assert_eq!(started.counters.dropped.load(Ordering::SeqCst), 0);
}

#[test]
fn recording_stops_asking_at_5_seconds_with_slow_frames() {
    let ctx = context(1.0);
    let (mut rec, log, started) = recording(true);
    // 600 ms per frame: one picture per pass, and 5 s pass before 20 pictures.
    let mut finished = None;
    for i in 0..12 {
        let (f, _) = rec.step(&ctx, f64::from(i) * 0.6);
        finished = finished.or(f);
        let _ = started.shots.try_iter().count();
    }
    // Pass 0 is the Record pass; pictures at 0.6 .. 5.4 s from pass 1 at 0.6 s: start 0.6 s, so
    // pictures at 0.0 .. 4.8 s elapsed = 9, then 5.4 s elapsed ends it.
    assert_eq!(finished, Some(Finished { asked: 9, stopped: false }));
    assert_eq!(log.lock().unwrap().passes.len(), 9);
}

#[test]
fn a_stop_ends_the_asking_at_once() {
    let ctx = context(1.0);
    let (mut rec, _, _started) = recording(true);
    let (finished, _) = run(&mut rec, &ctx, [0.0, 0.02, 0.3]);
    assert_eq!(finished, None);
    rec.stop();
    let (finished, wake) = rec.step(&ctx, 0.32);
    assert_eq!(finished, Some(Finished { asked: 2, stopped: true }));
    assert_eq!(wake, Wake::None, "nothing on its way: the worker's answer wakes the panel");
    assert!(rec.is_recording(), "collapsed until the worker says what it kept");
    rec.ended(2, EndReason::Stopped);
    assert!(matches!(rec.stage, Stage::Review(Review { frames: Some((2, EndReason::Stopped)), .. })));
}

#[test]
fn every_frame_is_asked_for_while_a_picture_is_on_its_way() {
    let ctx = context(1.0);
    let (mut rec, log, _started) = recording(false);
    let _ = rec.step(&ctx, 0.0);
    assert_eq!(rec.step(&ctx, 0.016).1, Wake::Now, "picture 0 asked, not here yet");
    assert_eq!(rec.step(&ctx, 0.032).1, Wake::Now);
    let held = std::mem::take(&mut log.lock().unwrap().held);
    for deliver in held {
        deliver.deliver(super::fake::window_picture(&ctx));
    }
    match rec.step(&ctx, 0.048).1 {
        Wake::After(d) => assert!(d <= Duration::from_millis(250) && d > Duration::ZERO, "{d:?}"),
        other => panic!("waits for the next picture, got {other:?}"),
    }
}

#[test]
fn a_full_channel_drops_pictures_and_counts_them() {
    let ctx = context(1.0);
    let (tx, rx) = sync_channel(CHANNEL_SLOTS);
    let counters = Arc::new(Counters::default());
    for _ in 0..6 {
        Deliver { tx: Some(tx.clone()), pixels_per_point: 1.0, counters: Arc::clone(&counters) }.deliver(super::fake::window_picture(&ctx));
    }
    assert_eq!(counters.dropped.load(Ordering::SeqCst), 2);
    assert_eq!(counters.delivered.load(Ordering::SeqCst), 6);
    assert_eq!(rx.try_iter().count(), CHANNEL_SLOTS);
}

#[test]
fn the_outline_never_touches_the_box() {
    for b in [Rect::from_min_size(pos2(100.0, 100.0), vec2(200.0, 100.0)), Rect::from_min_size(pos2(0.0, 0.0), vec2(1600.0, 900.0))] {
        let inner_edge = outline_rect(b);
        // The stroke is drawn outside `inner_edge`; 1 pt of the gap is left for anti-aliasing.
        assert!(inner_edge.shrink(1.0).contains_rect(b), "{inner_edge:?} around {b:?}");
    }
}

#[test]
fn the_collapsed_mascot_stays_clear_of_the_box_and_hides_for_a_whole_window_box() {
    let s = screen();
    // The mascot in its usual bottom-right corner.
    let home = Rect::from_min_size(s.right_bottom() - super::super::mascot::SIZE - vec2(12.0, 12.0), super::super::mascot::SIZE);
    let boxes = [
        Rect::from_min_size(pos2(1300.0, 600.0), vec2(280.0, 280.0)), // over the usual bottom-right corner
        Rect::from_min_size(pos2(10.0, 10.0), vec2(300.0, 300.0)),
        Rect::from_min_size(pos2(0.0, 300.0), vec2(1600.0, 300.0)), // a band across the middle
        Rect::from_min_size(pos2(700.0, 0.0), vec2(200.0, 900.0)),
    ];
    for b in boxes {
        let mascot = collapsed_rect(s, b, home).unwrap_or_else(|| panic!("a corner is free for {b:?}"));
        assert!(!mascot.intersects(outline_rect(b).expand(OUTLINE_WIDTH)), "{mascot:?} touches {b:?}");
        assert!(s.contains_rect(mascot));
    }
    // T9: a box over the mascot moves it to the free corner nearest to it, not the farthest one.
    let moved = collapsed_rect(s, boxes[0], home).unwrap();
    assert!(moved.center().x > 800.0 && moved.center().y < 450.0, "the free corner nearest a bottom-right mascot is top-right: {moved:?}");
    // T9: a box away from the mascot leaves it where it is.
    for b in &boxes[1..] {
        let stay = collapsed_rect(s, *b, home).unwrap();
        assert!(home.contains_rect(stay), "{b:?} is clear of the mascot, so it stays at {home:?}: {stay:?}");
    }
    assert_eq!(collapsed_rect(s, s, home), None, "a whole-window box hides the mascot");
}

#[test]
fn esc_stops_a_recording_and_enter_records_only_when_no_text_box_has_the_keyboard() {
    let key = |key: Key| Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
    let (mut rec, _) = recorder(true);
    let done = boxed(Rect::from_min_size(pos2(10.0, 10.0), vec2(100.0, 100.0)));
    let mut input = egui::RawInput { events: vec![key(Key::Enter), key(Key::A)], ..Default::default() };
    rec.input(&mut input, &done, false);
    assert_eq!(input.events.len(), 2, "the chat has the keyboard: its Enter stays");
    assert!(!rec.take_enter());
    rec.input(&mut input, &done, true);
    assert_eq!(input.events, vec![key(Key::A)], "Enter is taken, other keys stay");
    assert!(rec.take_enter());
    let mut input = egui::RawInput { events: vec![key(Key::Escape)], ..Default::default() };
    let mut tool = done;
    rec.input(&mut input, &tool, true);
    assert!(input.events.is_empty(), "Esc is taken");
    rec.sync(&mut tool);
    assert!(matches!(rec.stage, Stage::Off) && tool == BoxTool::Off, "Esc puts the waiting box away");

    let (mut rec, _, _started) = recording(true);
    let mut input = egui::RawInput { events: vec![key(Key::Escape), key(Key::Enter)], ..Default::default() };
    rec.input(&mut input, &BoxTool::Off, true);
    assert_eq!(input.events, vec![key(Key::Enter)], "while recording only Esc is taken");
    assert!(matches!(&rec.stage, Stage::Recording(r) if r.stop));
}

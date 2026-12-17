//! GUI Test Helper (plan S2, test builds only): the mascot and chat panel in the real app loop.
//! The panel must never leak keys or clicks into the editor, must stay usable with an app modal
//! open, must not keep an idle app awake, and its worker must end with the harness.

#[cfg(feature = "test-helper")]
use super::{CTRL, DEFAULT_SIZE, DEFAULT_WITH_OVERVIEW, build_harness_with_size, copy_fixture_map, open_copied_map, selection_count, step_until, total_hits};
use crate::debug_drawer::test_helper::{self as helper, Helper, HelperPlugin, MASCOT_LABEL};
#[cfg(feature = "test-helper")]
use crate::debug_drawer::test_helper::{Author, CLEAR_LABEL, MESSAGE_LABEL, MORE_LABEL, more_area_id, panel_area_id};
use crate::{Native, theme, updater};
use dawsu_application::Application;
#[cfg(feature = "test-helper")]
use dawsu_foundation::{Hitsound, SampleIdentity, Sound};
#[cfg(feature = "test-helper")]
use dawsu_test_helper::{AppLock, Envelope, HelperDirs, LockOutcome, Message, Sender};
use dawsu_test_support::Scratch;
use eframe::egui;
#[cfg(feature = "test-helper")]
use eframe::egui::{Event, Modifiers, PointerButton};
use egui_kittest::Harness;
#[cfg(feature = "test-helper")]
use egui_kittest::kittest::NodeT;
use egui_kittest::kittest::Queryable;
#[cfg(feature = "test-helper")]
use std::fs;
#[cfg(feature = "test-helper")]
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
#[cfg(feature = "test-helper")]
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

/// The app harness of `build_harness_with_size` plus the helper plugin, as `run_app` adds it
/// (the plain harness builds `Native` without `run_app`). Returns the helper folder too.
#[cfg(feature = "test-helper")]
pub(crate) fn build_helper_harness(scratch: &Scratch, size: egui::Vec2) -> (Harness<'static, Native>, PathBuf) {
    build_helper_harness_at(scratch, size, 1.0)
}

/// [`build_helper_harness`] at a display scale (`pixels_per_point`), as on a 125 % or 150 % screen.
#[cfg(feature = "test-helper")]
pub(crate) fn build_helper_harness_at(scratch: &Scratch, size: egui::Vec2, pixels_per_point: f32) -> (Harness<'static, Native>, PathBuf) {
    build_helper_harness_with(scratch, size, pixels_per_point, helper::ALL_ON)
}

/// [`build_helper_harness_at`] with the helper's saved settings `prefs` (a first start: all off).
pub(crate) fn build_helper_harness_with(
    scratch: &Scratch,
    size: egui::Vec2,
    pixels_per_point: f32,
    prefs: dawsu_application::HelperPreferences,
) -> (Harness<'static, Native>, PathBuf) {
    let data = scratch.path("data");
    // Persistent in the scratch folder, so a test can start the app again and read the answer.
    let mut app = Application::headless_persistent(data.clone());
    if app.preferences().helper != prefs && !data.join("preferences.json").exists() {
        app.update_preferences(|p| p.helper = prefs);
    }
    let prefs = app.preferences().helper;
    let state = Native::new(app, Arc::new(updater::StagedUpdate::default()), 1.0);
    let root = data.join("test-helper");
    let harness = Harness::builder()
        .with_size(size)
        .with_pixels_per_point(pixels_per_point)
        .with_step_dt(1.0 / 60.0)
        .allow_missing_glyphs()
        .with_context_setup(move |ctx| {
            theme::apply(ctx);
            ctx.options_mut(|o| o.quit_shortcuts.clear());
            helper::install(ctx, &data, prefs);
        })
        .build_ui_state(|ui, native: &mut Native| native.draw_ui(ui), state);
    (harness, root)
}

/// Runs `f` on the helper's state between passes (never during one).
pub(super) fn with_helper<S, R>(h: &Harness<'_, S>, f: impl FnOnce(&mut Helper) -> R) -> R {
    let plugin = h.ctx.plugin::<HelperPlugin>();
    let plugin = plugin.lock();
    f(&mut plugin.helper())
}

/// Steps until `ready(helper)` holds; panics after `timeout` (time, not a frame count).
pub(super) fn step_until_helper<S>(h: &mut Harness<'_, S>, timeout: Duration, what: &str, mut ready: impl FnMut(&Helper) -> bool) {
    let deadline = Instant::now() + timeout;
    loop {
        h.step();
        if with_helper(h, |p| ready(p)) {
            return;
        }
        assert!(Instant::now() < deadline, "timed out waiting for: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[cfg(feature = "test-helper")]
pub(super) fn outbox_files(root: &Path, kind: &str) -> Vec<PathBuf> {
    let outbox = HelperDirs::new(root).outbox();
    dawsu_test_helper::mailbox::pending_names(&outbox).unwrap().into_iter().filter(|n| n.kind == kind).map(|n| outbox.join(n.file_name())).collect()
}

#[cfg(feature = "test-helper")]
pub(super) fn wait_for_hello<S>(h: &mut Harness<'_, S>, root: &Path) -> String {
    let deadline = Instant::now() + Duration::from_secs(3);
    while outbox_files(root, "hello").is_empty() {
        assert!(Instant::now() < deadline, "no hello within 3 s");
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    let bytes = fs::read(&outbox_files(root, "hello")[0]).unwrap();
    serde_json::from_slice::<Envelope>(&bytes).unwrap().session
}

pub(super) fn open_panel<S>(h: &mut Harness<'_, S>) {
    h.get_by_label(MASCOT_LABEL).click();
    h.run_steps(2);
    assert!(with_helper(h, |p| p.panel.open), "a click on the mascot opens the panel");
}

#[cfg(feature = "test-helper")]
fn panel_rect(h: &Harness<'_, Native>) -> egui::Rect {
    h.ctx.memory(|m| m.area_rect(panel_area_id())).expect("panel shown")
}

#[cfg(feature = "test-helper")]
pub(super) fn press<S>(h: &mut Harness<'_, S>, pos: egui::Pos2, pressed: bool) {
    h.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
}

#[cfg(feature = "test-helper")]
pub(super) fn click_at<S>(h: &mut Harness<'_, S>, pos: egui::Pos2) {
    h.input_mut().events.push(Event::PointerMoved(pos));
    press(h, pos, true);
    press(h, pos, false);
    h.run_steps(2);
}

#[cfg(feature = "test-helper")]
pub(super) fn type_text<S>(h: &mut Harness<'_, S>, text: &str) {
    h.input_mut().events.push(Event::Text(text.into()));
    h.run_steps(1);
}

/// A key as a real keyboard sends it: the key event, then its text (kittest `key_press` sends
/// only the key, which a text box ignores).
#[cfg(feature = "test-helper")]
fn type_key(h: &mut Harness<'_, Native>, key: egui::Key, text: &str) {
    h.input_mut().events.push(Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE });
    h.input_mut().events.push(Event::Text(text.into()));
    h.input_mut().events.push(Event::Key { key, physical_key: None, pressed: false, repeat: false, modifiers: Modifiers::NONE });
    h.run_steps(1);
}

#[test]
#[cfg(feature = "test-helper")]
fn render_helper_floral_panel() {
    let Some(path) = std::env::var_os("DAWSU_HELPER_PREVIEW") else { return };
    let _guard = super::warp_snapshot_guard();
    let scratch = Scratch::new("helper-preview");
    let (mut h, root) = build_helper_harness(&scratch, DEFAULT_SIZE);
    wait_for_hello(&mut h, &root);
    let original = h.ctx.global_style();
    open_panel(&mut h);
    h.input_mut().events.push(Event::PointerGone);
    h.run_steps(34);
    let panel = panel_rect(&h);
    let img = h.render().expect("render helper");
    let x = panel.left() as u32 - 24;
    let y = panel.top() as u32 - 24;
    let crop = image::imageops::crop_imm(&img, x, y, img.width() - x, img.height() - y).to_image();
    crop.save(path).expect("save preview");
    assert_eq!(h.ctx.global_style().visuals, original.visuals, "the editor keeps its theme");
    let pink = crop.pixels().filter(|p| p[0] > 210 && p[0].saturating_sub(p[1]) > 15 && p[2] > p[1]).count();
    assert!(pink > 15000, "expected pink panel surfaces, found {pink} pixels");
}

#[test]
#[cfg(feature = "test-helper")]
fn helper_panel_opens_and_send_writes_one_chat_message() {
    let scratch = Scratch::new("helper-send");
    let (mut h, root) = build_helper_harness(&scratch, DEFAULT_SIZE);
    wait_for_hello(&mut h, &root);
    assert!(h.query_by_label(MESSAGE_LABEL).is_none(), "the panel starts closed");
    open_panel(&mut h);
    assert!(h.query_by_label(MESSAGE_LABEL).is_some());
    type_text(&mut h, "the play button is grey");
    h.get_by_label("Send").click();
    step_until(&mut h, Duration::from_secs(3), |_| !outbox_files(&root, "chat").is_empty());
    h.run_steps(5);
    let chats = outbox_files(&root, "chat");
    assert_eq!(chats.len(), 1, "exactly one chat file: {chats:?}");
    let envelope: Envelope = serde_json::from_slice(&fs::read(&chats[0]).unwrap()).unwrap();
    assert!(matches!(envelope.message, Message::Chat { ref text, .. } if text == "the play button is grey"), "{envelope:?}");
    assert!(with_helper(&h, |p| p.panel.draft.is_empty()), "Send empties the box");
    let deadline = Instant::now() + Duration::from_secs(3);
    while helper::saved_history(&root).len() != 1 {
        assert!(Instant::now() < deadline, "the sent line is saved in chat.jsonl");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
#[cfg(feature = "test-helper")]
fn helper_reply_from_the_inbox_shows_in_the_chat_and_bounces_the_mascot() {
    let scratch = Scratch::new("helper-reply");
    let (mut h, root) = build_helper_harness(&scratch, DEFAULT_SIZE);
    let session = wait_for_hello(&mut h, &root);
    let inbox = Sender::new(HelperDirs::new(&root).inbox(), None);
    inbox.send(&Envelope::new(&session, Message::Reply { text: "Which screen is it on?".into() })).unwrap();
    inbox.send(&Envelope::new("0123456789abcdef", Message::Reply { text: "Answer from before the restart".into() })).unwrap();
    step_until_helper(&mut h, Duration::from_secs(3), "two replies in the chat", |p| p.panel.lines.len() == 2);
    let lines = with_helper(&h, |p| p.panel.lines.iter().map(|l| (l.author, l.text.clone(), l.earlier)).collect::<Vec<_>>());
    assert!(lines.contains(&(Author::Claude, "Which screen is it on?".into(), false)), "{lines:?}");
    assert!(lines.contains(&(Author::Claude, "Answer from before the restart".into(), true)), "another session's reply is marked earlier: {lines:?}");
    assert!(with_helper(&h, |p| p.panel.bounce_from.is_some()), "a reply bounces the mascot");
    let said = with_helper(&h, |p| p.panel.bubble.as_ref().map(|b| b.text));
    assert!(
        said.is_some_and(|text| helper::QuipEvent::Reply.lines(helper::QuipLineSet::Test).contains(&text)),
        "a reply makes the mascot say a reply line: {said:?}"
    );
    open_panel(&mut h);
    assert!(h.query_by_label("Which screen is it on?").is_some());
    assert!(h.query_by_label("Claude (earlier reply)").is_some());
}

/// A fake `listener.json`, as `dawsu-helper wait` writes it, last seen `age_ms` ago.
#[cfg(feature = "test-helper")]
fn fake_listener(root: &Path, age_ms: u64) {
    let last_seen_ms = dawsu_test_helper::utc_now_ms() - age_ms;
    fs::write(HelperDirs::new(root).listener(), format!(r#"{{"v":1,"pid":1,"last_seen_ms":{last_seen_ms}}}"#)).unwrap();
}

/// Steps until a widget labelled `label` is shown; panics after 5 s (the worker reads
/// `listener.json` about once a second).
#[cfg(feature = "test-helper")]
fn step_until_shown(h: &mut Harness<'_, Native>, label: &str) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        h.step();
        if h.query_by_label(label).is_some() {
            return;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {label:?}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
#[cfg(feature = "test-helper")]
fn helper_chat_shows_whether_claude_is_listening() {
    let scratch = Scratch::new("helper-listening");
    let (mut h, root) = build_helper_harness(&scratch, DEFAULT_SIZE);
    wait_for_hello(&mut h, &root);
    open_panel(&mut h);
    // No Claude Code session has ever run: not connected.
    step_until_shown(&mut h, helper::NOT_LISTENING);
    assert!(h.query_by_label(helper::LISTENING).is_none());
    let height_off = panel_rect(&h).height();
    // A message sent now says when Claude will see it.
    type_text(&mut h, "anyone there?");
    h.get_by_label("Send").click();
    h.run_steps(2);
    let lines = with_helper(&h, |p| p.panel.lines.iter().map(|l| (l.author, l.text.clone())).collect::<Vec<_>>());
    assert_eq!(lines, vec![(Author::You, "anyone there?".to_owned()), (Author::Helper, helper::SENT_OFFLINE.to_owned())], "{lines:?}");

    // `wait` runs: listening within a few seconds, in the same panel height (no layout shift).
    fake_listener(&root, 0);
    step_until_shown(&mut h, helper::LISTENING);
    assert!(h.query_by_label(helper::NOT_LISTENING).is_none());
    assert_eq!(panel_rect(&h).height(), height_off, "the status line keeps its height");
    type_text(&mut h, "now?");
    h.get_by_label("Send").click();
    h.run_steps(2);
    assert_eq!(
        with_helper(&h, |p| p.panel.lines.back().map(|l| (l.author, l.text.clone()))),
        Some((Author::You, "now?".to_owned())),
        "no note while Claude listens"
    );

    // The last beat is 14 s old and no new one comes (`wait` ended): it goes stale by the clock
    // alone, with no change to the file.
    fake_listener(&root, 14_000);
    step_until_shown(&mut h, helper::LISTENING);
    step_until_shown(&mut h, helper::NOT_LISTENING);
    // A file that is 60 s old reads as not connected at once.
    fake_listener(&root, 0);
    step_until_shown(&mut h, helper::LISTENING);
    fake_listener(&root, 60_000);
    step_until_shown(&mut h, helper::NOT_LISTENING);
}

#[test]
#[cfg(feature = "test-helper")]
fn helper_closed_and_idle_schedules_no_repaint_faster_than_the_app() {
    let plain_scratch = Scratch::new("helper-idle-plain");
    let mut plain = build_harness_with_size(&plain_scratch, DEFAULT_SIZE);
    let scratch = Scratch::new("helper-idle");
    let (mut h, root) = build_helper_harness(&scratch, DEFAULT_SIZE);
    // A reply bounces the mascot for 1 s; afterwards it must be still again.
    let session = wait_for_hello(&mut h, &root);
    Sender::new(HelperDirs::new(&root).inbox(), None).send(&Envelope::new(&session, Message::Reply { text: "hi".into() })).unwrap();
    step_until_helper(&mut h, Duration::from_secs(3), "reply", |p| !p.panel.lines.is_empty());
    assert!(with_helper(&h, |p| p.panel.bounce_from.is_some()), "the reply bounced the mascot");
    // The reply's speech bubble stays up for the whole calm check below: it may wake the app
    // once for its fade, never every frame.
    assert!(with_helper(&h, |p| p.panel.bubble.is_some()), "the reply shows a speech bubble");
    // egui time moves 1/60 s per harness step: 70 steps end the 1 s bounce.
    h.run_steps(70);
    // The two apps' own start-up work ends at different times under load, so wait for three calm
    // frames in a row; a helper that keeps asking for frames never gets them.
    let delay = |harness: &Harness<'_, Native>| harness.output().viewport_output[&egui::ViewportId::ROOT].repaint_delay;
    let mut calm = 0;
    let mut seen = Vec::new();
    for _ in 0..10 {
        // Several worker ticks pass between two frames, as in an idle app.
        std::thread::sleep(Duration::from_millis(600));
        plain.step();
        h.step();
        seen.push((delay(&h), delay(&plain)));
        calm = if delay(&h) >= delay(&plain) { calm + 1 } else { 0 };
        if calm == 3 {
            return;
        }
    }
    panic!("the helper keeps asking for frames sooner than the app alone (helper, app): {seen:?}");
}

/// A map with three objects and the first two Song objects selected (as `song_object_wer`).
#[cfg(feature = "test-helper")]
fn wer_map(scratch: &Scratch) -> PathBuf {
    let map = scratch.path("WerJourney.osu");
    let raw = concat!(
        "osu file format v14\r\n",
        "[General]\r\nMode:0\r\n",
        "[Metadata]\r\nTitle:Wer\r\nArtist:Test\r\nVersion:Hard\r\n",
        "[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n",
        "[TimingPoints]\r\n0,500,4,2,0,80,1,0\r\n",
        "[HitObjects]\r\n",
        "100,100,1000,1,0,0:0:0:0:\r\n",
        "200,100,1500,1,0,0:0:0:0:\r\n",
        "300,100,2000,1,0,0:0:0:0:\r\n",
    );
    fs::write(&map, raw).unwrap();
    map
}

#[cfg(feature = "test-helper")]
fn has_addition(app: &Application, time_ms: f64, addition: Hitsound) -> bool {
    let target = Sound::Hit(addition);
    app.document()
        .unwrap()
        .composer
        .hitsounds()
        .moments()
        .iter()
        .filter(|m| (m.time().ms() - time_ms).abs() < 1.0)
        .any(|m| m.hits().any(|l| matches!(l, SampleIdentity::Standard { sound, .. } if *sound == target)))
}

#[cfg(feature = "test-helper")]
fn additions(app: &Application) -> [bool; 3] {
    [Hitsound::Whistle, Hitsound::Finish, Hitsound::Clap].map(|a| has_addition(app, 1000.0, a))
}

#[test]
#[cfg(feature = "test-helper")]
fn helper_chat_typing_never_reaches_the_editor_keys() {
    let scratch = Scratch::new("helper-keys");
    let (mut h, root) = build_helper_harness(&scratch, DEFAULT_WITH_OVERVIEW);
    wait_for_hello(&mut h, &root);
    open_copied_map(&mut h, wer_map(&scratch));
    h.state_mut().app.reset_fresh_open_for_tests();
    h.run_steps(2);
    h.state_mut().app.select_song_object(0, false);
    h.state_mut().app.select_song_object(1, true);
    // Headless playback runs on a simulated clock (as `fix04_follow_and_snap`).
    h.state_mut().app.set_simulated_playing_for_tests(Some(false));
    h.run_steps(2);
    // Control: with the chat closed, W reaches the editor.
    h.key_press(egui::Key::W);
    h.run_steps(2);
    assert_eq!(additions(&h.state().app), [true, false, false], "control: W adds a whistle");
    let playing = h.state().app.is_playing();

    open_panel(&mut h); // focuses the message box
    // The pointer leaves the helper: keys over a floating window never reach the timeline anyway,
    // so only the box's keyboard focus keeps them from the editor here.
    let timeline = h.state().view.drop_geom.timeline;
    let away = timeline.left_center() + egui::vec2(60.0, 0.0);
    h.input_mut().events.push(Event::PointerMoved(away));
    h.run_steps(1);
    assert_eq!(h.ctx.layer_id_at(away).map(|l| l.order), Some(egui::Order::Background), "the pointer is over the timeline");
    for (key, text) in [(egui::Key::W, "w"), (egui::Key::E, "e"), (egui::Key::R, "r"), (egui::Key::Space, " ")] {
        type_key(&mut h, key, text);
    }
    assert_eq!(with_helper(&h, |p| p.panel.draft.clone()), "wer ", "the keys went into the chat box");
    // Ctrl+Z undoes inside the text box (egui's own text undo), never in the map.
    h.key_press_modifiers(CTRL, egui::Key::Z);
    h.run_steps(2);
    assert_eq!(additions(&h.state().app), [true, false, false], "W, E, R and Ctrl+Z changed no hitsound");
    assert_eq!(h.state().app.is_playing(), playing, "Space did not start or stop playback");

    // Control: with the chat closed again, Ctrl+Z reaches the editor.
    h.get_by_label(MASCOT_LABEL).click();
    h.run_steps(3);
    assert!(h.query_by_label(MESSAGE_LABEL).is_none());
    h.input_mut().events.push(Event::PointerMoved(away)); // after the click: kittest moves the pointer to the mascot
    h.run_steps(1);
    h.key_press_modifiers(CTRL, egui::Key::Z);
    h.run_steps(2);
    assert_eq!(additions(&h.state().app), [false, false, false], "control: Ctrl+Z undoes the whistle");
    // Control: Space reaches the transport here, so the unchanged playing state above means something.
    h.key_press(egui::Key::Space);
    h.run_steps(2);
    assert_ne!(h.state().app.is_playing(), playing, "control: Space starts or stops playback");
}

#[test]
#[cfg(feature = "test-helper")]
fn helper_panel_clicks_over_the_timeline_never_reach_it() {
    let scratch = Scratch::new("helper-clicks");
    let map = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Save Pack (dawsu! tests) [Test].osu");
    let (mut h, root) = build_helper_harness(&scratch, DEFAULT_SIZE);
    wait_for_hello(&mut h, &root);
    open_copied_map(&mut h, map);
    h.state_mut().app.reset_fresh_open_for_tests();
    h.run_steps(2);
    let timeline = h.state().view.drop_geom.timeline;
    // Put the mascot low in the middle of the timeline; the panel opens above it.
    with_helper(&h, |p| p.panel.mascot_at = Some(egui::pos2(timeline.center().x, timeline.bottom() - 60.0)));
    // Select before the chat opens: the open chat box takes the keyboard (Ctrl+A selects its text).
    h.key_press_modifiers(CTRL, egui::Key::A);
    h.run_steps(2);
    let (hits, selected) = (total_hits(h.state()), selection_count(h.state()));
    assert!(selected > 0, "Ctrl+A selected the hits");
    open_panel(&mut h);
    let panel = panel_rect(&h);
    let spot = panel.center();
    assert!(timeline.contains(spot), "the test spot {spot:?} is over the timeline {timeline:?} and the panel {panel:?}");

    click_at(&mut h, spot);
    // A press-drag across the panel, as a box select or a hit drag would start.
    h.input_mut().events.push(Event::PointerMoved(spot));
    press(&mut h, spot, true);
    h.run_steps(1);
    for dx in [10.0, 40.0, 80.0] {
        h.input_mut().events.push(Event::PointerMoved(spot + egui::vec2(dx, 6.0)));
        h.run_steps(1);
    }
    press(&mut h, spot + egui::vec2(80.0, 6.0), false);
    h.run_steps(2);
    assert_eq!(total_hits(h.state()), hits, "no hit added under the panel");
    assert_eq!(selection_count(h.state()), selected, "selection unchanged under the panel");

    // Control: with the panel closed, the same click reaches the timeline.
    h.get_by_label(MASCOT_LABEL).click();
    h.run_steps(2);
    click_at(&mut h, spot);
    assert!(
        total_hits(h.state()) != hits || selection_count(h.state()) != selected,
        "control: a click at {spot:?} on the open timeline adds or selects (hits {hits}, selected {selected})"
    );
}

/// T9: in the real app loop, over an open map, a dragged mascot stays where it is dropped and the
/// drag changes nothing in the editor under it.
#[test]
#[cfg(feature = "test-helper")]
fn helper_mascot_drag_over_the_editor_stays_where_dropped() {
    let scratch = Scratch::new("helper-mascot-drag-app");
    let (mut h, root) = build_helper_harness(&scratch, DEFAULT_SIZE);
    wait_for_hello(&mut h, &root);
    open_copied_map(&mut h, wer_map(&scratch));
    h.state_mut().app.reset_fresh_open_for_tests();
    h.run_steps(2);
    let (hits, selected) = (total_hits(h.state()), selection_count(h.state()));
    let screen = h.ctx.content_rect();
    let start = with_helper(&h, |p| p.panel.mascot_rect(screen));
    let to = h.state().view.drop_geom.timeline.center();
    h.input_mut().events.push(Event::PointerMoved(start.center()));
    press(&mut h, start.center(), true);
    h.run_steps(1);
    for t in [0.05, 0.3, 0.7, 1.0] {
        h.input_mut().events.push(Event::PointerMoved(start.center() + (to - start.center()) * t));
        h.run_steps(1);
    }
    press(&mut h, to, false);
    h.run_steps(10);
    let dropped = with_helper(&h, |p| p.panel.mascot_rect(screen));
    assert!((dropped.center() - to).length() < 12.0, "the mascot stays where it was dropped: {dropped:?}, dropped at {to:?}");
    assert!(!with_helper(&h, |p| p.panel.open), "a drag is not a click");
    assert_eq!((total_hits(h.state()), selection_count(h.state())), (hits, selected), "the drag changed nothing in the editor");
}

#[test]
#[cfg(feature = "test-helper")]
fn helper_send_works_with_an_app_modal_open() {
    let scratch = Scratch::new("helper-modal");
    let map = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Save Pack (dawsu! tests) [Test].osu");
    let (mut h, root) = build_helper_harness(&scratch, DEFAULT_SIZE);
    wait_for_hello(&mut h, &root);
    open_copied_map(&mut h, map);
    h.state_mut().app.reset_fresh_open_for_tests();
    h.run_steps(1);
    let lanes = h.state().scene.as_ref().unwrap().lanes.len();
    assert!((0..lanes).any(|row| h.state_mut().app.toggle_step_hit(row, 0.0)));
    h.run_steps(2);
    // Closing a dirty map opens the "save changes?" modal.
    h.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
    h.run_steps(2);
    assert!(h.state().closing.asking, "the closing modal is open");

    open_panel(&mut h);
    let panel = panel_rect(&h);
    assert_eq!(h.ctx.layer_id_at(panel.center()).map(|l| l.id), Some(panel_area_id()), "the panel is on top of the modal");
    type_text(&mut h, "modal question");
    h.get_by_label("Send").click();
    step_until(&mut h, Duration::from_secs(3), |_| !outbox_files(&root, "chat").is_empty());
    assert!(h.state().closing.asking, "the modal stays open");
}

#[test]
#[cfg(feature = "test-helper")]
fn helper_more_menu_opens_on_top_of_the_panel() {
    let scratch = Scratch::new("helper-more");
    let (mut h, root) = build_helper_harness(&scratch, DEFAULT_SIZE);
    wait_for_hello(&mut h, &root);
    open_panel(&mut h);
    type_text(&mut h, "first note");
    h.get_by_label("Send").click();
    h.run_steps(2);
    // The sent line and the "Claude will see it when it connects" note (no Claude session here).
    assert_eq!(with_helper(&h, |p| p.panel.lines.len()), 2);
    h.get_by_label(MORE_LABEL).click();
    h.run_steps(2);
    assert!(with_helper(&h, |p| p.panel.more_open), "a click on More opens the menu");
    h.get_by_label("Mute mascot").click();
    h.run_steps(2);
    assert_eq!(h.get_by_label("Mute mascot").accesskit_node().toggled(), Some(egui::accesskit::Toggled::True));
    let item = h.get_by_label(CLEAR_LABEL).rect();
    assert!(panel_rect(&h).contains(item.center()), "the menu item {item:?} lies over the panel {:?}", panel_rect(&h));
    assert_eq!(h.ctx.layer_id_at(item.center()).map(|l| l.id), Some(more_area_id()), "the menu is drawn over the panel");
    h.get_by_label(CLEAR_LABEL).click();
    h.run_steps(2);
    assert!(with_helper(&h, |p| p.panel.lines.is_empty() && !p.panel.more_open), "Clear chat works and closes the menu");
}

#[test]
#[cfg(feature = "test-helper")]
fn helper_worker_ends_when_the_harness_is_dropped() {
    let scratch = Scratch::new("helper-drop");
    let (mut h, root) = build_helper_harness(&scratch, DEFAULT_SIZE);
    wait_for_hello(&mut h, &root);
    let alive = with_helper(&h, |p| p.worker_alive());
    assert!(alive.load(Ordering::SeqCst));
    drop(h);
    assert!(!alive.load(Ordering::SeqCst), "the worker thread ended");
    assert!(matches!(AppLock::acquire(&HelperDirs::new(&root).lock_file()).unwrap(), LockOutcome::Held(_)), "app.lock is free again");
}

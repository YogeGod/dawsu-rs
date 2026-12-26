use super::*;
use crate::smoke_tests::test_helper::with_helper as with_harness_helper;
use dawsu_test_helper::{AppLock, HelperDirs, LockOutcome};
use dawsu_test_support::Scratch;
use eframe::egui::{Event, Modifiers, PointerButton, RawInput, ViewportCommand, ViewportId, pos2};
use egui_kittest::kittest::Queryable;
use std::time::{Duration, Instant};

#[test]
fn build_id_is_the_build_commit_or_unknown() {
    // Same rule as `apps/native/build.rs`: 1-64 ASCII letters, digits or `-`, else `unknown`.
    let commit = std::env::var("DAWSU_BUILD_COMMIT").unwrap_or_default();
    let commit = commit.trim();
    let valid = !commit.is_empty() && commit.len() <= 64 && commit.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    assert_eq!(super::build_id(), if valid { commit } else { "unknown" });
}

fn context_with_helper(root: PathBuf, open: bool) -> egui::Context {
    let ctx = egui::Context::default();
    let plugin = HelperPlugin::new(root);
    plugin.helper().panel.open = open;
    ctx.add_plugin(plugin);
    ctx
}

/// One pass of an app that only calls [`end_frame`] at its end, as `Native::finish_frame` does;
/// the texture changes are dropped (no renderer here).
fn run(ctx: &egui::Context, input: RawInput) -> egui::FullOutput {
    let mut output = ctx.run_ui(input, |ui| end_frame(ui.ctx()));
    output.textures_delta.clear();
    output
}

fn root_input() -> RawInput {
    RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 900.0))), ..Default::default() }
}

/// Runs ROOT passes until `ready` holds for the helper, or panics after 3 s.
fn run_until(ctx: &egui::Context, what: &str, mut ready: impl FnMut(&Helper) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let _ = run(ctx, root_input());
        if ready(&ctx.plugin::<HelperPlugin>().lock().helper()) {
            return;
        }
        assert!(Instant::now() < deadline, "timed out waiting for: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn outbox_kinds(root: &Path) -> Vec<String> {
    dawsu_test_helper::mailbox::pending_names(&HelperDirs::new(root).outbox()).unwrap().into_iter().map(|n| n.kind).collect()
}

#[test]
fn the_title_is_set_on_the_first_root_pass_and_only_once() {
    let scratch = Scratch::new("helper-title");
    let ctx = context_with_helper(scratch.path("test-helper"), false);
    let first = run(&ctx, root_input());
    let commands = &first.viewport_output[&ViewportId::ROOT].commands;
    let titles: Vec<_> = commands
        .iter()
        .filter_map(|c| match c {
            ViewportCommand::Title(s) => Some(s.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(titles.len(), 1);
    let title = titles[0];
    if let Some(number) = option_env!("DAWSU_TEST_BUILD_NUMBER") {
        assert!(title.starts_with(&format!("dawsu! TEST #{number} · ")), "{title}");
    } else {
        assert!(title.starts_with("dawsu! TEST · "));
    }
    assert!(title.contains(env!("CARGO_PKG_VERSION")));
    if build_id() != "unknown" {
        assert!(title.contains(build_id()));
    }
    if let Some(stamp) = option_env!("DAWSU_TEST_BUILD_TIME") {
        assert!(title.contains(stamp));
    }
    let second = run(&ctx, root_input());
    assert!(!second.viewport_output[&ViewportId::ROOT].commands.iter().any(|c| matches!(c, ViewportCommand::Title(_))));
    ctx.on_exit();
}

#[test]
fn hooks_in_another_viewport_draw_nothing_swallow_nothing_and_send_no_command() {
    let scratch = Scratch::new("helper-not-root");
    // The panel is open and "Point at it" armed, so a missing ROOT check would draw the panel,
    // set the title or take the press here.
    let ctx = context_with_helper(scratch.path("test-helper"), true);
    ctx.plugin::<HelperPlugin>().lock().helper().tools.arm_pick();
    // A recording runs, past its Record pass: a missing ROOT check would ask for a picture here (S4).
    let _started = {
        let plugin = ctx.plugin::<HelperPlugin>();
        let plugin = plugin.lock();
        let mut helper = plugin.helper();
        let helper = &mut *helper;
        helper.recorder.stage = recorder::Stage::Boxing;
        helper.tools.boxes = BoxTool::Done(egui::Rect::from_min_size(pos2(10.0, 10.0), egui::vec2(100.0, 100.0)));
        let started = helper.recorder.start(root_input().screen_rect.unwrap(), 1.0, &mut helper.tools.boxes).unwrap();
        let _ = helper.recorder.step(&ctx, 0.0);
        started
    };
    let preview = ViewportId::from_hash_of("map-preview");
    let events = vec![
        Event::PointerMoved(pos2(1500.0, 800.0)),
        Event::PointerButton { pos: pos2(1500.0, 800.0), button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE },
        Event::Key { key: egui::Key::W, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE },
        Event::Text("w".into()),
    ];
    let mut input = root_input();
    input.viewport_id = preview;
    input.viewports.entry(preview).or_default().parent = Some(ViewportId::ROOT);
    input.events = events.clone();
    let mut seen = Vec::new();
    let mut output = ctx.run_ui(input, |ui| {
        seen = ui.input(|i| i.events.clone());
        end_frame(ui.ctx());
    });
    output.textures_delta.clear();
    assert_eq!(seen, events, "the app gets every event unchanged");
    assert!(output.shapes.is_empty(), "nothing drawn in another viewport: {} shapes", output.shapes.len());
    // egui itself sends `SetTheme` on a first pass; the helper's commands are the title and (S4) screenshots.
    let commands: Vec<_> = output
        .viewport_output
        .values()
        .flat_map(|v| v.commands.iter())
        .filter(|c| matches!(c, egui::ViewportCommand::Title(_) | egui::ViewportCommand::Screenshot(_)))
        .collect();
    assert!(commands.is_empty(), "no title and no screenshot request: {commands:?}");
    let helper_layers: Vec<_> = ctx
        .memory(|m| m.areas().visible_layer_ids())
        .into_iter()
        .filter(|l| [panel_area_id(), panel::mascot_area_id(), more_area_id()].contains(&l.id))
        .collect();
    assert!(helper_layers.is_empty(), "no helper area: {helper_layers:?}");
    let helper = ctx.plugin::<HelperPlugin>().lock().helper().tools.pick_armed;
    assert!(helper, "pick mode is still waiting for a click in the main window");
    assert!(ctx.plugin::<HelperPlugin>().lock().helper().tools.probe.is_none(), "no pick was made in another viewport");
    // Control: the main window's next pass asks for the picture.
    let output = run(&ctx, root_input());
    let shots = output.viewport_output[&ViewportId::ROOT].commands.iter().filter(|c| matches!(c, egui::ViewportCommand::Screenshot(_))).count();
    assert_eq!(shots, 1, "control: a main-window pass asks for picture 0");
    ctx.on_exit();
}

/// An immediate viewport (Map Preview) runs its whole pass inside the main window's pass, and
/// `Context::viewport_id()` reads ROOT again in its `output_hook`. Pick mode must still ignore a
/// click there, a waiting highlight must be resolved in the main window's tree (not in the
/// preview's), and the main window's own pass must still pick.
#[test]
fn a_click_in_an_immediate_viewport_inside_the_main_pass_is_not_taken() {
    let scratch = Scratch::new("helper-immediate");
    let ctx = context_with_helper(scratch.path("test-helper"), false);
    {
        let plugin = ctx.plugin::<HelperPlugin>();
        let helper = plugin.lock();
        let mut helper = helper.helper();
        helper.tools.arm_pick();
        helper.tools.highlight(dawsu_test_helper::protocol::HighlightTarget::Label { label: "Main button".into(), role: None }, 2.0);
    }
    let preview = ViewportId::from_hash_of("map-preview");
    let click = vec![
        Event::PointerMoved(pos2(100.0, 100.0)),
        Event::PointerButton { pos: pos2(100.0, 100.0), button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE },
        Event::PointerButton { pos: pos2(100.0, 100.0), button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE },
    ];
    let mut seen = Vec::new();
    let mut output = ctx.run_ui(root_input(), |ui| {
        let mut input = root_input();
        input.viewport_id = preview;
        input.viewports.entry(preview).or_default().parent = Some(ViewportId::ROOT);
        input.events = click.clone();
        // What eframe does for an immediate viewport: a nested pass on the same context.
        let mut inner = ui.ctx().run_ui(input, |ui| seen = ui.input(|i| i.events.clone()));
        inner.textures_delta.clear();
        let _ = ui.button("Main button");
        end_frame(ui.ctx());
    });
    output.textures_delta.clear();
    assert_eq!(seen, click, "the preview's click reaches the preview unchanged");
    let helper = ctx.plugin::<HelperPlugin>();
    assert!(helper.lock().helper().tools.pick_armed, "still waiting for a click in the main window");
    let shown = helper.lock().helper().tools.shown.clone();
    let notes: Vec<String> = helper.lock().helper().panel.lines.iter().map(|l| l.text.clone()).collect();
    assert!(shown.is_some() && notes.is_empty(), "the highlight was found in the main window's tree: {shown:?} {notes:?}");
    let mut root = root_input();
    root.events = click.clone();
    let mut output = ctx.run_ui(root, |ui| {
        seen = ui.input(|i| i.events.clone());
        end_frame(ui.ctx());
    });
    output.textures_delta.clear();
    assert!(!seen.iter().any(|e| matches!(e, Event::PointerButton { .. })), "the main window's click is taken: {seen:?}");
    assert!(!helper.lock().helper().tools.pick_armed, "and makes the pick");
    ctx.on_exit();
}

#[test]
fn the_worker_says_hello_on_start_and_stops_on_exit() {
    let scratch = Scratch::new("helper-hello");
    let root = scratch.path("test-helper");
    let ctx = context_with_helper(root.clone(), false);
    let alive = ctx.plugin::<HelperPlugin>().lock().helper().worker_alive();
    let deadline = Instant::now() + Duration::from_secs(60);
    while !outbox_kinds(&root).contains(&"hello".to_owned()) {
        assert!(Instant::now() < deadline, "no hello in {:?}", outbox_kinds(&root));
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(alive.load(std::sync::atomic::Ordering::SeqCst));
    ctx.on_exit();
    assert!(!alive.load(std::sync::atomic::Ordering::SeqCst), "on_exit joins the worker");
    assert!(matches!(AppLock::acquire(&HelperDirs::new(&root).lock_file()).unwrap(), LockOutcome::Held(_)), "the worker let go of app.lock");
    ctx.on_exit(); // a second call (kittest drop after eframe exit) is harmless
}

#[test]
fn a_second_window_turns_its_channel_off() {
    let scratch = Scratch::new("helper-second-window");
    let root = scratch.path("test-helper");
    let first = context_with_helper(root.clone(), false);
    let deadline = Instant::now() + Duration::from_secs(60);
    while !outbox_kinds(&root).contains(&"hello".to_owned()) {
        assert!(Instant::now() < deadline, "first window never started");
        std::thread::sleep(Duration::from_millis(10));
    }
    let second = context_with_helper(root.clone(), true);
    run_until(&second, "second window channel off", |h| h.panel.channel_off.as_deref() == Some(OTHER_WINDOW));
    assert_eq!(outbox_kinds(&root), vec!["hello".to_owned()], "the second window sends nothing");
    second.on_exit();
    first.on_exit();
}

/// `design-tokens.json` is written by the worker, never by the egui thread (file IO and fsync stay
/// off the 60 Hz thread). A window whose worker cannot own the channel writes no file.
#[test]
fn design_tokens_are_written_by_the_worker_not_the_egui_thread() {
    use dawsu_test_helper::tokens::{TOKENS_FILE, read_tokens};
    let scratch = Scratch::new("helper-tokens-worker");
    let root = scratch.path("test-helper");
    // Another window owns the channel, so this window's worker stops before its loop.
    let dirs = HelperDirs::new(&root);
    dirs.ensure().unwrap();
    let LockOutcome::Held(other) = AppLock::acquire(&dirs.lock_file()).unwrap() else { panic!("lock taken") };
    let ctx = context_with_helper(root.clone(), true);
    run_until(&ctx, "channel off", |h| h.panel.channel_off.as_deref() == Some(OTHER_WINDOW));
    for _ in 0..3 {
        let _ = run(&ctx, root_input());
    }
    assert!(!root.join(TOKENS_FILE).exists(), "the egui thread wrote design-tokens.json");
    ctx.on_exit();
    drop(other);

    // Control: a worker that owns the channel writes a readable file.
    let ctx = context_with_helper(root.clone(), false);
    let _ = run(&ctx, root_input());
    let deadline = Instant::now() + Duration::from_secs(60);
    while !root.join(TOKENS_FILE).is_file() {
        assert!(Instant::now() < deadline, "the worker never wrote {TOKENS_FILE}");
        std::thread::sleep(Duration::from_millis(10));
    }
    ctx.on_exit();
    let tokens = read_tokens(&std::fs::read(root.join(TOKENS_FILE)).unwrap()).unwrap();
    assert_eq!(tokens.default_palette.len(), 44);
}

fn at(time: f64, events: Vec<Event>) -> RawInput {
    RawInput { time: Some(time), events, ..root_input() }
}

fn click(pos: egui::Pos2) -> Vec<Event> {
    vec![
        Event::PointerMoved(pos),
        Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE },
        Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE },
    ]
}

fn bubble_now(ctx: &egui::Context) -> Option<bubble::Bubble> {
    ctx.plugin::<HelperPlugin>().lock().helper().panel.bubble.clone()
}

#[test]
fn helper_bug_saved_shows_a_bubble_from_the_bug_group_until_it_expires() {
    let scratch = Scratch::new("helper-bubble-bug");
    let ctx = context_with_helper(scratch.path("test-helper"), false);
    let _ = run(&ctx, at(10.0, vec![]));
    assert_eq!(bubble_now(&ctx), None, "no bubble before anything happens");
    ctx.plugin::<HelperPlugin>().lock().helper().take_news(worker::FromWorker::BugSaved { result: Err("disk full".into()) });
    assert_eq!(ctx.plugin::<HelperPlugin>().lock().helper().panel.voice_due, None);
    ctx.plugin::<HelperPlugin>().lock().helper().take_news(worker::FromWorker::BugSaved { result: Ok(("B-1".into(), "C:/bugs/B-1".into())) });
    assert_eq!(ctx.plugin::<HelperPlugin>().lock().helper().panel.voice_due.take(), Some(voice::Line::BugSaved));
    let _ = run(&ctx, at(10.0, vec![]));
    let shown = bubble_now(&ctx).expect("a saved bug shows a bubble");
    assert_eq!(shown.event, quips::Event::BugSaved);
    assert!(quips::Event::BugSaved.lines(quips::LineSet::Test).contains(&shown.text), "{shown:?}");
    let react = ctx.plugin::<HelperPlugin>().lock().helper().panel.react;
    assert_eq!(react, Some(mascot::React { kind: mascot::Reaction::BugSaved, from: 10.0 }), "the mascot shows its bug-saved face");
    // egui sizes a new area on its first pass; on the second it is on screen, beside the mascot.
    let _ = run(&ctx, at(10.1, vec![]));
    let rect = ctx.memory(|m| m.area_rect(bubble::area_id())).expect("the bubble is drawn");
    let mascot = ctx.plugin::<HelperPlugin>().lock().helper().panel.mascot_rect(root_input().screen_rect.unwrap());
    assert!(rect.right() < mascot.left(), "left of the mascot in its corner: {rect:?} {mascot:?}");
    // After the cheer it asks for one wake at the fade, not for every frame.
    let output = run(&ctx, at(12.0, vec![]));
    let delay = output.viewport_output[&ViewportId::ROOT].repaint_delay.as_secs_f64();
    assert!(delay <= shown.secs() - bubble::FADE_SECS - 2.0 + 1e-6, "the bubble wakes the app for its fade: {delay}");
    let _ = run(&ctx, at(10.0 + shown.secs() + 0.01, vec![]));
    assert_eq!(bubble_now(&ctx), None, "gone after its time");
    ctx.on_exit();
}

#[test]
fn helper_bubble_lines_follow_their_events_and_a_click_puts_it_away() {
    let scratch = Scratch::new("helper-bubble-events");
    let ctx = context_with_helper(scratch.path("test-helper"), false);
    let _ = run(&ctx, at(1.0, vec![]));
    ctx.plugin::<HelperPlugin>().lock().helper().panel.apply(worker::FromWorker::Idea(ideas_io::IdeaNews::Saved(Ok("I-1".into()))));
    let _ = run(&ctx, at(1.0, vec![]));
    assert_eq!(bubble_now(&ctx).map(|b| b.event), Some(quips::Event::IdeaSaved), "a saved idea speaks");
    // A click on the mascot replaces the line (one bubble at a time).
    let mascot = ctx.plugin::<HelperPlugin>().lock().helper().panel.mascot_rect(root_input().screen_rect.unwrap());
    let _ = run(&ctx, at(1.5, click(mascot.center())));
    let clicked = bubble_now(&ctx).expect("the click speaks");
    assert_eq!(ctx.plugin::<HelperPlugin>().lock().helper().panel.voice_due.take(), Some(voice::Line::Greeting));
    assert_eq!(clicked.event, quips::Event::MascotClicked);
    assert!(ctx.plugin::<HelperPlugin>().lock().helper().panel.open, "the click still opens the panel");
    let _ = run(&ctx, at(1.6, vec![]));
    let rect = ctx.memory(|m| m.area_rect(bubble::area_id())).expect("the bubble is drawn");
    let _ = run(&ctx, at(1.7, click(rect.center())));
    assert_eq!(bubble_now(&ctx), None, "a click on the bubble puts it away");
    assert!(ctx.plugin::<HelperPlugin>().lock().helper().panel.open, "and changes nothing else");
    // Starting a recording puts a due line away too.
    ctx.plugin::<HelperPlugin>().lock().helper().panel.say(quips::Event::RecordBegun);
    ctx.plugin::<HelperPlugin>().lock().helper().panel.hush();
    let _ = run(&ctx, at(1.8, vec![]));
    assert_eq!(bubble_now(&ctx), None);
    ctx.on_exit();
}

/// Claude replied while the app was closed: the reply waits in `inbox\` and shows in the chat
/// when the app starts (marked as an earlier reply), and the file is taken from `inbox\`.
#[test]
fn a_reply_written_while_the_app_was_closed_shows_at_start() {
    use dawsu_test_helper::{Envelope, Message, Sender};
    let scratch = Scratch::new("helper-inbox-at-start");
    let root = scratch.path("test-helper");
    let dirs = HelperDirs::new(&root);
    dirs.ensure().unwrap();
    Sender::new(dirs.inbox(), None).send(&Envelope::new("0123456789abcdef", Message::Reply { text: "Answered while you were away".into() })).unwrap();
    let ctx = context_with_helper(root.clone(), false);
    run_until(&ctx, "the waiting reply in the chat", |h| !h.panel.lines.is_empty());
    let lines: Vec<_> = ctx.plugin::<HelperPlugin>().lock().helper().panel.lines.iter().map(|l| (l.author, l.text.clone(), l.earlier)).collect();
    assert_eq!(lines, vec![(Author::Claude, "Answered while you were away".to_owned(), true)]);
    assert!(dawsu_test_helper::mailbox::pending_names(&dirs.inbox()).unwrap().is_empty(), "the reply left inbox");
    ctx.on_exit();
    assert_eq!(saved_history(&root).len(), 1, "and is kept in chat.jsonl");
}

/// The worker reads `listener.json` (never the egui thread) and keeps the last good state while
/// the file cannot be read (the CLI replaces it every 2 s).
#[test]
fn the_worker_reports_the_listener_state_and_keeps_it_through_a_broken_file() {
    let scratch = Scratch::new("helper-listener-worker");
    let root = scratch.path("test-helper");
    let ctx = context_with_helper(root.clone(), false);
    run_until(&ctx, "not connected at start", |h| h.panel.listening == Some(false));
    dawsu_test_helper::listener::beat(&HelperDirs::new(&root).listener(), dawsu_test_helper::utc_now_ms()).unwrap();
    run_until(&ctx, "listening", |h| h.panel.listening == Some(true));
    std::fs::write(HelperDirs::new(&root).listener(), b"{\"v\":1,").unwrap();
    std::thread::sleep(Duration::from_millis(2_500));
    let _ = run(&ctx, root_input());
    assert_eq!(ctx.plugin::<HelperPlugin>().lock().helper().panel.listening, Some(true), "an unreadable file keeps 'listening'");
    ctx.on_exit();
}

/// A small kittest app that draws one label and the helper at the end of its pass, as the real
/// app does; the helper folder is `root`.
fn helper_harness(root: PathBuf, size: egui::Vec2) -> egui_kittest::Harness<'static> {
    egui_kittest::Harness::builder()
        .with_size(size)
        .with_step_dt(1.0 / 60.0)
        .allow_missing_glyphs()
        .with_context_setup(move |ctx| {
            crate::theme::apply(ctx);
            ctx.add_plugin(HelperPlugin::new(root.clone()));
        })
        .build_ui(|ui| {
            ui.label("app");
            end_frame(ui.ctx());
        })
}

/// [`helper_harness`] with the panel opened before the first pass, as an owner's click that comes
/// before the worker has read `panel.json`.
fn helper_harness_opened_early(root: PathBuf, size: egui::Vec2) -> egui_kittest::Harness<'static> {
    egui_kittest::Harness::builder()
        .with_size(size)
        .with_step_dt(1.0 / 60.0)
        .allow_missing_glyphs()
        .with_context_setup(move |ctx| {
            crate::theme::apply(ctx);
            let plugin = HelperPlugin::new(root.clone());
            plugin.helper().panel.open = true;
            ctx.add_plugin(plugin);
        })
        .build_ui(|ui| {
            ui.label("app");
            end_frame(ui.ctx());
        })
}

#[test]
fn clicking_the_helper_build_label_copies_the_window_title() {
    let scratch = Scratch::new("helper-copy-build");
    let mut h = helper_harness_opened_early(scratch.path("test-helper"), egui::vec2(1024.0, 640.0));
    h.run_steps(5);
    if let Some(number) = option_env!("DAWSU_TEST_BUILD_NUMBER") {
        h.get_by_label(&format!("Copy build details for #{number}")).click();
    } else {
        h.get_by_label_contains("Copy build details for").click();
    }
    h.step();
    assert!(h.output().platform_output.commands.iter().any(|c| matches!(c, egui::OutputCommand::CopyText(text) if text == build_label::title())));
}

/// T9 review: a change made before the saved layout is read (here: the panel opened) never
/// overwrites the saved mascot spot; the spot is restored and saved again with the change.
#[test]
fn helper_a_change_before_the_saved_layout_is_read_keeps_the_saved_mascot_spot() {
    let scratch = Scratch::new("helper-layout-early-change");
    let root = scratch.path("test-helper");
    std::fs::create_dir_all(&root).unwrap();
    let spot = pos2(300.0, 200.0);
    layout::save(&root, &layout::Layout::new(Some(spot), false)).unwrap();
    let mut h = helper_harness_opened_early(root.clone(), egui::vec2(1600.0, 900.0));
    step_harness_until(&mut h, "the saved spot restored", |h| with_harness_helper(h, |p| p.panel.mascot_at) == Some(spot));
    assert!(with_harness_helper(&h, |p| p.panel.open), "the owner's early change stays");
    step_harness_until(&mut h, "the spot and the change saved together", |_| layout::load(&root) == Some(layout::Layout::new(Some(spot), true)));
    h.run_steps(5);
    assert_eq!(layout::load(&root), Some(layout::Layout::new(Some(spot), true)), "the saved spot was never lost");
}

fn mascot_now(h: &egui_kittest::Harness<'_>) -> egui::Rect {
    let screen = h.ctx.content_rect();
    with_harness_helper(h, |p| p.panel.mascot_rect(screen))
}

fn press_at(h: &mut egui_kittest::Harness<'_>, pos: egui::Pos2, pressed: bool) {
    h.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
}

/// Press at `from`, move to `to` in four steps (one pass each), release, then idle passes.
fn drag_mascot(h: &mut egui_kittest::Harness<'_>, from: egui::Pos2, to: egui::Pos2) {
    h.input_mut().events.push(Event::PointerMoved(from));
    press_at(h, from, true);
    h.run_steps(1);
    for t in [0.05, 0.3, 0.7, 1.0] {
        h.input_mut().events.push(Event::PointerMoved(from + (to - from) * t));
        h.run_steps(1);
    }
    press_at(h, to, false);
    h.run_steps(5);
}

/// Steps the harness until `ready` holds; panics after 10 s (the worker shares the machine with
/// every other test of the run).
fn step_harness_until(h: &mut egui_kittest::Harness<'_>, what: &str, mut ready: impl FnMut(&mut egui_kittest::Harness<'_>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        h.step();
        if ready(h) {
            return;
        }
        assert!(Instant::now() < deadline, "timed out waiting for: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The helper's saved layout file in `root`, waited for (the worker writes it).
fn wait_for_layout_file(h: &mut egui_kittest::Harness<'_>, root: &Path, contains: &str) {
    let file = root.join(layout::FILE);
    step_harness_until(h, &format!("{} holding {contains}", file.display()), |_| std::fs::read_to_string(&file).is_ok_and(|t| t.contains(contains)));
}

/// T9 item 1: a dragged mascot stays where it was dropped, also after a restart, and is never
/// off-screen (dragged past the edge, or restored in a smaller window).
#[test]
fn helper_mascot_stays_where_dropped_and_is_restored_inside_the_window() {
    let scratch = Scratch::new("helper-mascot-drag");
    let root = scratch.path("test-helper");
    let mut h = helper_harness(root.clone(), egui::vec2(1600.0, 900.0));
    h.run_steps(2);
    let start = mascot_now(&h);
    let (from, to) = (start.center(), egui::pos2(800.0, 450.0));
    drag_mascot(&mut h, from, to);
    let dropped = mascot_now(&h);
    assert!((dropped.center() - to).length() < 12.0, "the mascot follows the pointer: {dropped:?}, pointer at {to:?}");
    h.run_steps(10);
    assert_eq!(mascot_now(&h), dropped, "it stays where it was dropped");
    assert!(!with_harness_helper(&h, |p| p.panel.open), "a drag is not a click");
    // Past the right and bottom edges: the mascot stays fully inside the window.
    let screen = h.ctx.content_rect();
    drag_mascot(&mut h, dropped.center(), egui::pos2(1700.0, 980.0));
    assert!(screen.contains_rect(mascot_now(&h)), "inside the window after a drag past the edge: {:?}", mascot_now(&h));
    let at_edge = mascot_now(&h).center();
    drag_mascot(&mut h, at_edge, dropped.center());
    let dropped = mascot_now(&h);
    // The last drop's exact spot is on disk before the restart (an earlier drop's does not count).
    step_harness_until(&mut h, "the last drop saved", |_| layout::load(&root).and_then(|l| l.mascot_at()) == Some(dropped.min));
    drop(h);

    // A restart in the same window size: the mascot comes back where it was dropped.
    let mut h = helper_harness(root.clone(), egui::vec2(1600.0, 900.0));
    step_harness_until(&mut h, "the saved spot", |h| (mascot_now(h).min - dropped.min).length() < 1.0);
    assert!(!with_harness_helper(&h, |p| p.panel.open), "the restored panel stays closed");
    drop(h);

    // A restart in a smaller window with the mascot saved near the old bottom-right corner.
    std::fs::write(root.join(layout::FILE), br#"{"mascot":[1450.0,780.0],"open":false}"#).unwrap();
    let mut h = helper_harness(root.clone(), egui::vec2(800.0, 500.0));
    step_harness_until(&mut h, "the saved spot loaded", |h| with_harness_helper(h, |p| p.panel.mascot_at.is_some()));
    h.run_steps(2);
    let small = h.ctx.content_rect();
    assert!(small.contains_rect(mascot_now(&h)), "never off-screen after a resize: {:?} in {small:?}", mascot_now(&h));
    assert!(small.contains(mascot_now(&h).center()) && h.query_by_label(MASCOT_LABEL).is_some());
}

/// T9 item 2: "Minimize" folds the panel to the mascot; a click on the mascot opens it again; the
/// folded or open state is kept across a restart.
#[test]
fn helper_minimize_folds_the_panel_to_the_mascot_and_is_remembered() {
    let scratch = Scratch::new("helper-minimize");
    let root = scratch.path("test-helper");
    let mut h = helper_harness(root.clone(), egui::vec2(1600.0, 900.0));
    h.run_steps(2);
    h.get_by_label(MASCOT_LABEL).click();
    h.run_steps(3);
    assert!(h.query_by_label(MESSAGE_LABEL).is_some(), "the mascot opens the panel");
    wait_for_layout_file(&mut h, &root, "\"open\":true");
    drop(h);

    // Open at exit: open again at start, without taking the keyboard.
    let mut h = helper_harness(root.clone(), egui::vec2(1600.0, 900.0));
    step_harness_until(&mut h, "the panel restored open", |h| h.query_by_label(MESSAGE_LABEL).is_some());
    assert!(h.ctx.memory(|m| m.focused()).is_none(), "a restored panel does not take the keyboard");
    h.get_by_label(panel::MINIMIZE_LABEL).click();
    h.run_steps(3);
    let panel_shown = h.ctx.memory(|m| m.areas().visible_layer_ids()).iter().any(|l| l.id == panel_area_id());
    assert!(!panel_shown && h.query_by_label(MESSAGE_LABEL).is_none(), "Minimize folds the panel away");
    assert!(h.query_by_label(MASCOT_LABEL).is_some(), "the mascot stays");
    wait_for_layout_file(&mut h, &root, "\"open\":false");
    drop(h);

    // Folded at exit: folded at start; the mascot opens it again.
    let mut h = helper_harness(root.clone(), egui::vec2(1600.0, 900.0));
    h.run_steps(10);
    assert!(h.query_by_label(MESSAGE_LABEL).is_none(), "still folded after a restart");
    h.get_by_label(MASCOT_LABEL).click();
    h.run_steps(3);
    assert!(h.query_by_label(MESSAGE_LABEL).is_some(), "a click on the mascot opens it again");
}

/// Starts a recording of `box_points` with a fake picture source, and returns where the
/// collapsed mascot is drawn.
fn record_and_find_collapsed(h: &mut egui_kittest::Harness<'_>, box_points: egui::Rect) -> egui::Rect {
    let ctx = h.ctx.clone();
    with_harness_helper(h, |p| {
        p.recorder.source = Box::new(recorder::fake::FakeFrames::new(true).0);
        p.recorder.stage = recorder::Stage::Boxing;
        p.tools.boxes = BoxTool::Done(box_points);
        p.act_for_test(&ctx, RecAction::Record);
    });
    h.run_steps(4);
    assert!(with_harness_helper(h, |p| p.recorder.is_recording()), "the recording runs");
    h.ctx.memory(|m| m.area_rect(recorder_ui::collapsed_area_id())).expect("the collapsed mascot is drawn")
}

/// T9 item 4: while recording, the mascot stays where it was; only a box over it moves it, to the
/// nearest corner outside the box.
#[test]
fn helper_recording_keeps_the_mascot_in_place_or_moves_it_to_the_nearest_free_corner() {
    let scratch = Scratch::new("helper-record-spot");
    let mut h = helper_harness(scratch.path("test-helper"), egui::vec2(1600.0, 900.0));
    h.run_steps(2);
    let home = mascot_now(&h);
    // A box in the upper right, clear of the mascot in its bottom-right corner.
    let collapsed = record_and_find_collapsed(&mut h, egui::Rect::from_min_max(egui::pos2(1200.0, 50.0), egui::pos2(1500.0, 300.0)));
    assert!(home.contains(collapsed.center()), "the mascot stays where it was: {collapsed:?}, mascot at {home:?}");
    drop(h);

    // The mascot dragged to the left; the box covers it: the nearest free corner is top-left.
    let scratch = Scratch::new("helper-record-spot-moved");
    let mut h = helper_harness(scratch.path("test-helper"), egui::vec2(1600.0, 900.0));
    h.run_steps(2);
    with_harness_helper(&h, |p| p.panel.mascot_at = Some(egui::pos2(100.0, 250.0)));
    h.run_steps(2);
    let box_points = egui::Rect::from_min_max(egui::pos2(50.0, 150.0), egui::pos2(450.0, 450.0));
    let collapsed = record_and_find_collapsed(&mut h, box_points);
    assert!(!collapsed.intersects(box_points.expand(4.0)), "clear of the box: {collapsed:?}");
    assert!(collapsed.center().x < 200.0 && collapsed.center().y < 150.0, "in the top-left corner, nearest the mascot: {collapsed:?}");
}

#[test]
fn a_full_outbox_shows_claude_is_not_reading() {
    let scratch = Scratch::new("helper-full-outbox");
    let root = scratch.path("test-helper");
    let outbox = HelperDirs::new(&root).outbox();
    std::fs::create_dir_all(&outbox).unwrap();
    for i in 0..dawsu_test_helper::OUTBOX_CAP {
        std::fs::write(outbox.join(format!("1765400000000-1-{i}-chat.json")), b"{}").unwrap();
    }
    let ctx = context_with_helper(root.clone(), true);
    ctx.plugin::<HelperPlugin>().lock().helper().send_chat_for_test("anyone there?");
    run_until(&ctx, "not reading notice", |h| h.panel.notice.as_deref() == Some(NOT_READING));
    assert_eq!(outbox_kinds(&root).len(), dawsu_test_helper::OUTBOX_CAP, "nothing more was written");
    assert!(saved_history(&root).is_empty(), "a refused message is not saved as sent");
    ctx.on_exit();
}

#[test]
fn a_saved_report_asks_for_the_mascots_voice_unless_sound_is_off() {
    for sound in [true, false] {
        let scratch = Scratch::new("helper-report-voice");
        let mut h = helper_harness(scratch.path("test-helper"), egui::vec2(1280.0, 860.0));
        with_harness_helper(&h, |p| {
            p.panel.open = true;
            p.panel.developer = false;
            p.panel.report.data_root = Some(scratch.path("data"));
            p.panel.report.keep_shot = false;
            p.panel.report.text = "The play button does nothing".into();
        });
        h.run_steps(3);
        if !sound {
            h.get_by_label("Sound").click();
            h.run_steps(2);
        }
        h.get_by_label(REPORT_SAVE).scroll_to_me();
        h.run_steps(2);
        h.get_by_label(REPORT_SAVE).click();
        step_harness_until(&mut h, "the report saved", |h| with_harness_helper(h, |p| p.panel.report.saved.is_some()));
        let voice = with_harness_helper(&h, |p| p.panel.voice_due.take());
        assert_eq!(voice, sound.then_some(voice::Line::BugSaved), "sound: {sound}");
    }
}

#[test]
fn a_bug_names_the_color_scheme_in_use() {
    let scratch = Scratch::new("helper-state-colors");
    let app = dawsu_application::Application::headless_persistent(scratch.path("data"));
    let slate = crate::schemes::ColorConfig { scheme: "slate".into(), ..Default::default() };
    crate::schemes::write_in(app.data_root(), &slate).unwrap();
    let native = crate::Native::new(app, Arc::new(crate::updater::StagedUpdate::default()), 1.0);
    assert_eq!(state::app_state(&egui::Context::default(), &native, None).colour_scheme, "slate");
}

//! The helper's worker thread (plan 3.2): all file IO of the GUI Test Helper runs here, never on
//! the egui thread. It makes the folders, holds `app.lock`, sends `hello`, writes chat messages
//! to `outbox\`, reads `inbox\` every [`TICK`] and keeps the chat history in `chat.jsonl`. It
//! reads `checklist.json` at start and on `checklist_reload`, and saves the owner's ticks (S5).
//!
//! It holds a clone of the egui `Context` only to call `request_repaint_of(ROOT)` when it has
//! news for the panel, so an idle app is woken by a reply and otherwise stays idle. That clone
//! keeps the `Context` (and the plugin in it) alive, so the plugin stops the worker in
//! `Plugin::on_exit` (eframe and the kittest harness both call it) and again in its `Drop`.
//! The worker never touches the plugin: `on_exit` joins it while egui holds the plugin's lock.

use dawsu_foundation::safe_write;
use dawsu_test_helper::{
    AppLock, Direction, Envelope, HelperDirs, INBOUND_PER_TICK, LockOutcome, MailError, Message, OUTBOX_CAP, Receiver, SendOutcome, Sender,
    checklist::{Checklist, Ticks},
    listener,
    protocol::{Element, HighlightTarget, new_session_id},
};
use eframe::egui;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::checklist_ui::Change;
use super::clip::{self, Clip};
use super::ideas_io::{self, IdeaCmd, IdeaNews};
use super::layout::{self, Layout};
use dawsu_test_helper::bug::AppState;
use dawsu_test_helper::recording::EndReason;

/// How often the worker reads `inbox\` and checks its stop flag.
pub(crate) const TICK: Duration = Duration::from_millis(250);
/// How often the worker reads `listener.json`.
const LISTENER_CHECK: Duration = Duration::from_secs(1);
/// Chat lines kept in `chat.jsonl` and in the panel.
pub(crate) const HISTORY_KEEP: usize = 200;
/// Shown when the outbox is full: no Claude Code session reads it.
pub(crate) const NOT_READING: &str = "Claude is not reading. Ask Claude Code to follow tools/test-helper/README.md.";
/// Shown when another dawsu! test build owns the helper folder.
pub(crate) const OTHER_WINDOW: &str = "Helper is open in another window.";

/// Who wrote a chat line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Author {
    You,
    Claude,
    /// The helper itself (for example "not on screen"); never saved.
    Helper,
}

/// One line of the chat, as kept in `chat.jsonl`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct ChatLine {
    pub(crate) author: Author,
    pub(crate) text: String,
    /// A reply to an earlier app session (the app restarted mid-chat).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) earlier: bool,
}

/// From the panel to the worker.
pub(crate) enum ToWorker {
    /// A chat message, with the element the owner pointed at.
    Chat {
        text: String,
        element: Option<Element>,
    },
    /// The owner pointed at an element (`element_picked`).
    Picked(Element),
    ClearHistory,
    /// Record was pressed: pictures come through `shots` (S4).
    RecordStart(Clip),
    /// The egui side stopped asking for pictures after `asked`; `stopped`: the owner stopped it.
    RecordFinish {
        asked: u32,
        stopped: bool,
    },
    /// Save the recording with the owner's note and the app's state at Record.
    SaveBug {
        note: String,
        state: Box<AppState>,
    },
    /// Discard the recording (frees its pictures).
    DiscardBug,
    /// The owner marked a checklist item passed or failed, cleared it, or saved what is broken;
    /// saved in `ticks.json` (S5).
    Tick(Change),
    /// The "UI ideas" tab (S6, `ideas_io.rs`).
    Idea(IdeaCmd),
    /// The bytes of `design-tokens.json` (S7), built on the first ROOT pass.
    Tokens(Vec<u8>),
    /// The mascot was dropped, or the panel opened or minimized: save `panel.json` (T9).
    SaveLayout(Layout),
    Stop,
}

/// From the worker to the panel.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum FromWorker {
    /// The saved history, once at start.
    History(Vec<ChatLine>),
    /// A reply from Claude.
    Line(ChatLine),
    /// A problem the panel shows in one line ("Claude is not reading").
    Notice(String),
    /// The channel is off for this app run (another window owns it, or the folder failed).
    ChannelOff(String),
    /// Whether a Claude Code session reads `outbox\` (`listener.json`); sent at start and on change.
    Listening(bool),
    /// Claude asks to light up an element (this session only; seconds not yet clamped).
    Highlight { target: HighlightTarget, seconds: f32 },
    /// The recording ended: `frames` pictures kept.
    RecordEnded { frames: u32, reason: EndReason },
    /// The bug folder was written (`dir` as shown to the owner), or `error` says why not.
    BugSaved { result: Result<(String, String), String> },
    /// `checklist.json` (none yet, or why it could not be read) and the saved ticks (S5).
    Checklist { list: Result<Option<Checklist>, String>, ticks: Ticks },
    /// News for the "UI ideas" tab (S6).
    Idea(IdeaNews),
    /// The saved `panel.json` (T9; the default when there is none), once at start.
    Layout(Layout),
}

/// The panel's side of the worker. `Send + Sync`, as `egui::Plugin` needs.
pub(crate) struct WorkerHandle {
    to_worker: mpsc::Sender<ToWorker>,
    from_worker: Mutex<mpsc::Receiver<FromWorker>>,
    stop: Arc<AtomicBool>,
    #[cfg_attr(not(test), expect(dead_code, reason = "read by tests through `alive_flag`"))]
    alive: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl WorkerHandle {
    pub(crate) fn send(&self, message: ToWorker) {
        let _ = self.to_worker.send(message);
    }

    /// Everything the worker sent since the last call.
    pub(crate) fn drain(&self) -> Vec<FromWorker> {
        let rx = self.from_worker.lock().unwrap_or_else(|e| e.into_inner());
        rx.try_iter().collect()
    }

    /// True while the worker thread runs (cleared by a drop guard, also on a panic).
    #[cfg(test)]
    pub(crate) fn alive_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.alive)
    }

    /// Sets the stop flag, wakes the worker and waits for it. Safe to call more than once.
    pub(crate) fn stop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = self.to_worker.send(ToWorker::Stop);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

/// Starts the worker for the helper folder `root` (`<data_root>\test-helper`).
pub(crate) fn spawn(root: PathBuf, ctx: egui::Context) -> WorkerHandle {
    let (to_worker, worker_rx) = mpsc::channel();
    let (worker_tx, from_worker) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let alive = Arc::new(AtomicBool::new(true));
    let worker = Worker { root, ctx, rx: worker_rx, tx: worker_tx, stop: Arc::clone(&stop) };
    let guard = AliveGuard(Arc::clone(&alive));
    let join = std::thread::Builder::new()
        .name("dawsu-test-helper".into())
        .spawn(move || {
            let _alive = guard;
            worker.run();
        })
        .map_err(|_| alive.store(false, Ordering::SeqCst))
        .ok();
    WorkerHandle { to_worker, from_worker: Mutex::new(from_worker), stop, alive, join }
}

/// Clears the "worker runs" flag when the worker ends, also when it panics.
struct AliveGuard(Arc<AtomicBool>);

impl Drop for AliveGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

struct Worker {
    root: PathBuf,
    ctx: egui::Context,
    rx: mpsc::Receiver<ToWorker>,
    tx: mpsc::Sender<FromWorker>,
    stop: Arc<AtomicBool>,
}

impl Worker {
    /// Sends news to the panel and wakes the UI once.
    fn tell(&self, news: FromWorker) {
        if self.tx.send(news).is_ok() {
            self.ctx.request_repaint_of(egui::ViewportId::ROOT);
        }
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    fn run(self) {
        let dirs = HelperDirs::new(&self.root);
        if let Err(e) = dirs.ensure() {
            self.tell(FromWorker::ChannelOff(format!("The helper folder could not be made: {e}")));
            return;
        }
        let _lock = match AppLock::acquire(&dirs.lock_file()) {
            Ok(LockOutcome::Held(lock)) => lock,
            Ok(LockOutcome::InUse) => {
                self.tell(FromWorker::ChannelOff(OTHER_WINDOW.into()));
                return;
            }
            Err(e) => {
                self.tell(FromWorker::ChannelOff(format!("The helper lock could not be taken: {e}")));
                return;
            }
        };
        // Always sent (the default when there is no file): the panel saves nothing before it.
        self.tell(FromWorker::Layout(layout::load(&self.root).unwrap_or_default()));
        let mut history = History::load(self.root.join("chat.jsonl"));
        if !history.lines.is_empty() {
            self.tell(FromWorker::History(history.lines.iter().cloned().collect()));
        }
        let mut ticks = self.load_checklist(&dirs);
        let session = new_session_id();
        let outbox = Sender::new(dirs.outbox(), Some(OUTBOX_CAP));
        let mut inbox = Receiver::new(dirs.inbox(), Direction::ToApp);
        let hello =
            Message::Hello { version: env!("CARGO_PKG_VERSION").into(), build: super::build_id().into(), data_dir: dawsu_foundation::display_path(&self.root) };
        let mut notice = None;
        self.send(&outbox, &session, hello, &mut notice);
        self.idea(IdeaCmd::List, &outbox, &session, &mut notice);
        let mut listener = ListenerWatch::new(dirs.listener());
        self.check_listener(&mut listener);
        let mut next_poll = Instant::now();
        let mut clip: Option<Clip> = None;
        // Until `Stop`, which comes behind everything the panel sent: what waits in the queue is still done.
        loop {
            // While a recording runs, pictures are taken every few ms (one full picture at a time).
            let wake = match clip.as_ref() {
                Some(c) if c.running() => next_poll.min(Instant::now() + clip::PUMP_EVERY),
                _ => next_poll,
            };
            let received = if self.stopped() {
                self.rx.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected)
            } else {
                self.rx.recv_timeout(wake.saturating_duration_since(Instant::now()))
            };
            if let Some(c) = clip.as_mut()
                && let Some((frames, reason)) = c.pump()
            {
                self.tell(FromWorker::RecordEnded { frames, reason });
            }
            match received {
                Ok(ToWorker::Chat { text, element }) => {
                    if self.send(&outbox, &session, Message::Chat { text: text.clone(), element, bug_id: None }, &mut notice) {
                        history.push(ChatLine { author: Author::You, text, earlier: false });
                    }
                    continue;
                }
                Ok(ToWorker::Picked(element)) => {
                    self.send(&outbox, &session, Message::ElementPicked { element }, &mut notice);
                    continue;
                }
                Ok(ToWorker::ClearHistory) => {
                    history.clear();
                    continue;
                }
                Ok(ToWorker::RecordStart(new)) => {
                    clip = Some(new);
                    continue;
                }
                Ok(ToWorker::RecordFinish { asked, stopped }) => {
                    if let Some(c) = clip.as_mut() {
                        c.finish_asking(asked, stopped);
                    }
                    continue;
                }
                Ok(ToWorker::SaveBug { note, state }) => {
                    // Kept after a failed save, so the owner can try again or discard it.
                    if clip.as_ref().is_some_and(|c| self.save_bug(c, &note, &state, &outbox, &session, &mut notice)) {
                        clip = None;
                    }
                    continue;
                }
                Ok(ToWorker::DiscardBug) => {
                    clip = None;
                    continue;
                }
                Ok(ToWorker::Tick(c)) => {
                    if ticks.is_err() {
                        ticks = Ticks::read(&dirs.ticks());
                    }
                    let saved = match &mut ticks {
                        Ok(ticks) => {
                            let changed = ticks.set_mark(&c.item, c.mark, &c.note, &c.now);
                            if changed { ticks.save(&dirs.ticks()).map_err(|e| e.to_string()) } else { Ok(()) }
                        }
                        Err(e) => Err(e.clone()),
                    };
                    if let Err(e) = saved {
                        self.notice(&mut notice, format!("The tick could not be saved: {e}"));
                    }
                    continue;
                }
                // Nobody looks at these pictures any more.
                Ok(ToWorker::Idea(IdeaCmd::Thumb { .. } | IdeaCmd::Picture { .. })) if self.stopped() => continue,
                Ok(ToWorker::Idea(cmd)) => {
                    self.idea(cmd, &outbox, &session, &mut notice);
                    continue;
                }
                Ok(ToWorker::Tokens(json)) => {
                    let _ = super::tokens::save(&self.root, &json);
                    continue;
                }
                Ok(ToWorker::SaveLayout(saved)) => {
                    if let Err(e) = layout::save(&self.root, &saved) {
                        self.notice(&mut notice, format!("The helper's place could not be saved: {e}"));
                    }
                    continue;
                }
                Ok(ToWorker::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            if self.stopped() {
                // `Stop` is on its way; the inbox waits for the next start.
                continue;
            }
            if Instant::now() < next_poll {
                // Woken early to take pictures; the inbox waits for its tick.
                continue;
            }
            next_poll = Instant::now() + TICK;
            if self.poll_inbox(&mut inbox, &session, &mut history, &mut notice) {
                ticks = self.load_checklist(&dirs);
            }
            if Instant::now() >= listener.next {
                self.check_listener(&mut listener);
            }
        }
    }

    /// Reads `listener.json` and tells the panel when "Claude: listening" changed (also by the
    /// clock alone, when the last beat grows too old).
    fn check_listener(&self, watch: &mut ListenerWatch) {
        if let Some(on) = watch.check(dawsu_test_helper::utc_now_ms()) {
            self.tell(FromWorker::Listening(on));
        }
    }

    /// Reads `checklist.json` and `ticks.json` and hands both to the panel; returns the ticks, or why they could not be read.
    fn load_checklist(&self, dirs: &HelperDirs) -> Result<Ticks, String> {
        let ticks = Ticks::read(&dirs.ticks());
        self.tell(FromWorker::Checklist { list: Checklist::load(&dirs.checklist()), ticks: ticks.clone().unwrap_or_default() });
        ticks
    }

    /// Does one "UI ideas" command and tells the panel what came of it (S6).
    fn idea(&self, cmd: IdeaCmd, outbox: &Sender, session: &str, notice: &mut Option<String>) {
        let ideas = HelperDirs::new(&self.root).ideas();
        for news in ideas_io::handle(&ideas, cmd, &mut |message| self.send(outbox, session, message, notice)) {
            self.tell(FromWorker::Idea(news));
        }
    }

    /// Writes the bug folder (`bugs\<utc-ms>\`), tells Claude (`bug_saved`) and the panel.
    /// True when the folder was written.
    fn save_bug(&self, clip: &Clip, note: &str, state: &AppState, outbox: &Sender, session: &str, notice: &mut Option<String>) -> bool {
        let state = AppState { session: session.into(), ..state.clone() };
        let result = match clip.save(&HelperDirs::new(&self.root).bugs(), note, &state) {
            Ok(saved) => {
                let dir = dawsu_foundation::display_path(&saved.dir);
                self.send(outbox, session, Message::BugSaved { bug_id: saved.id.clone(), dir: dir.clone() }, notice);
                Ok((saved.id, dir))
            }
            Err(e) => Err(e.to_string()),
        };
        let saved = result.is_ok();
        self.tell(FromWorker::BugSaved { result });
        saved
    }

    /// Writes one message to `outbox\`. True when it was written.
    fn send(&self, outbox: &Sender, session: &str, message: Message, notice: &mut Option<String>) -> bool {
        let droppable = message.droppable();
        match outbox.send(&Envelope::new(session, message)) {
            Ok(SendOutcome::Sent(_)) => {
                *notice = None;
                true
            }
            // A dropped `hello` changes nothing the owner can see; a refused chat does.
            Ok(SendOutcome::DroppedFull) if droppable => false,
            Ok(SendOutcome::DroppedFull) => {
                self.notice(notice, NOT_READING.into());
                false
            }
            Err(e) => {
                self.notice(notice, format!("The message could not be written: {e}"));
                false
            }
        }
    }

    /// Shows `text` once; the same problem on every tick is not repeated.
    fn notice(&self, last: &mut Option<String>, text: String) {
        if last.as_deref() != Some(text.as_str()) {
            *last = Some(text.clone());
            self.tell(FromWorker::Notice(text));
        }
    }

    /// Handles up to [`INBOUND_PER_TICK`] inbound messages. True when Claude asked to reload the
    /// checklist (from any app session: it only rereads a file).
    fn poll_inbox(&self, inbox: &mut Receiver, session: &str, history: &mut History, notice: &mut Option<String>) -> bool {
        let report = match inbox.take(INBOUND_PER_TICK) {
            Ok(report) => report,
            Err(e) => {
                self.notice(notice, inbox_error(&e));
                return false;
            }
        };
        let mut reload = false;
        let ideas = HelperDirs::new(&self.root).ideas();
        for received in &report.messages {
            let this_session = received.envelope.session == session;
            match &received.envelope.message {
                // From any app session: the idea's status is on disk (S6).
                message @ (Message::MockupReady { .. } | Message::Queued { .. }) => {
                    for news in ideas_io::inbound(&ideas, message) {
                        self.tell(FromWorker::Idea(news));
                    }
                }
                Message::Reply { text } => {
                    let line = ChatLine { author: Author::Claude, text: text.clone(), earlier: !this_session };
                    history.push(line.clone());
                    self.tell(FromWorker::Line(line));
                }
                // Node ids are valid for one app session only: another session's highlight is dropped.
                Message::Highlight { target, seconds } if this_session => self.tell(FromWorker::Highlight { target: target.clone(), seconds: *seconds }),
                Message::ChecklistReload => reload = true,
                _ => {}
            }
            let _ = inbox.finish(received);
        }
        reload
    }
}

/// The worker's view of `listener.json`.
struct ListenerWatch {
    path: PathBuf,
    /// The last good `last_seen_ms`; kept while the file cannot be read (it is replaced every 2 s).
    last_seen: Option<u64>,
    /// What the panel was told last.
    shown: Option<bool>,
    /// When to read the file again.
    next: Instant,
}

impl ListenerWatch {
    fn new(path: PathBuf) -> ListenerWatch {
        ListenerWatch { path, last_seen: None, shown: None, next: Instant::now() }
    }

    /// Reads the file; the new state when it differs from the one shown (always on the first call).
    fn check(&mut self, now_ms: u64) -> Option<bool> {
        self.next = Instant::now() + LISTENER_CHECK;
        // An error is a write in progress, or a scanner holding the file: keep the last good value.
        if let Ok(found) = listener::read(&self.path) {
            self.last_seen = found.map(|l| l.last_seen_ms);
        }
        let on = self.last_seen.is_some_and(|ms| listener::connected(ms, now_ms));
        (self.shown != Some(on)).then(|| {
            self.shown = Some(on);
            on
        })
    }
}

fn inbox_error(e: &MailError) -> String {
    format!("The helper inbox could not be read: {e}")
}

/// The last [`HISTORY_KEEP`] chat lines, saved to `chat.jsonl` after every change.
struct History {
    path: PathBuf,
    lines: VecDeque<ChatLine>,
}

impl History {
    /// Reads `path`; lines that do not parse are left out (the file is rewritten on the next change).
    fn load(path: PathBuf) -> History {
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let mut lines: VecDeque<ChatLine> = text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
        while lines.len() > HISTORY_KEEP {
            lines.pop_front();
        }
        History { path, lines }
    }

    fn push(&mut self, line: ChatLine) {
        self.lines.push_back(line);
        while self.lines.len() > HISTORY_KEEP {
            self.lines.pop_front();
        }
        self.save();
    }

    fn clear(&mut self) {
        self.lines.clear();
        self.save();
    }

    fn save(&self) {
        let mut text = String::new();
        for line in &self.lines {
            if let Ok(json) = serde_json::to_string(line) {
                text.push_str(&json);
                text.push('\n');
            }
        }
        let _ = safe_write::write_new(&self.path, text.as_bytes());
    }
}

/// The saved chat history of the helper folder `root` (tests and the panel's first frame).
#[cfg(test)]
pub(crate) fn saved_history(root: &std::path::Path) -> Vec<ChatLine> {
    History::load(root.join("chat.jsonl")).lines.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_test_helper::checklist::{Item, Mark};
    use dawsu_test_support::Scratch;

    fn line(author: Author, text: &str) -> ChatLine {
        ChatLine { author, text: text.into(), earlier: false }
    }

    #[test]
    fn chat_history_keeps_the_last_200_lines_and_skips_broken_ones() {
        let scratch = Scratch::new("helper-history");
        let root = scratch.path("test-helper");
        std::fs::create_dir_all(&root).unwrap();
        let mut history = History::load(root.join("chat.jsonl"));
        for i in 0..205 {
            history.push(line(if i % 2 == 0 { Author::You } else { Author::Claude }, &format!("line {i}")));
        }
        let saved = saved_history(&root);
        assert_eq!(saved.len(), HISTORY_KEEP);
        assert_eq!(saved[0].text, "line 5");
        assert_eq!(saved[HISTORY_KEEP - 1].text, "line 204");
        let mut text = std::fs::read_to_string(root.join("chat.jsonl")).unwrap();
        text.push_str("not json\n");
        std::fs::write(root.join("chat.jsonl"), text).unwrap();
        assert_eq!(saved_history(&root).len(), HISTORY_KEEP);
        history.clear();
        assert!(saved_history(&root).is_empty());
    }

    /// Runs a worker to its end on this thread, with `queue` and then `Stop` waiting for it.
    /// `stopping`: the stop flag is set before it starts. Returns what it told the panel.
    fn run_worker(root: PathBuf, stopping: bool, queue: Vec<ToWorker>) -> Vec<FromWorker> {
        let (to_worker, rx) = mpsc::channel();
        let (tx, news) = mpsc::channel();
        for message in queue.into_iter().chain([ToWorker::Stop]) {
            to_worker.send(message).unwrap();
        }
        Worker { root, ctx: egui::Context::default(), rx, tx, stop: Arc::new(AtomicBool::new(stopping)) }.run();
        news.try_iter().collect()
    }

    fn passed(item: &Item) -> ToWorker {
        ToWorker::Tick(Change { item: item.clone(), mark: Some(Mark::Passed), note: String::new(), now: "b1".into(), new_mark: true })
    }

    #[test]
    fn a_tick_and_the_layout_set_just_before_closing_are_saved() {
        let scratch = Scratch::new("helper-last-tick");
        let root = scratch.path("test-helper");
        let step = Item::step("Editor", "Play the map", "b1");
        let place = Layout { mascot: Some([120.0, 40.0]), open: true };
        run_worker(root.clone(), true, vec![passed(&step), ToWorker::SaveLayout(place)]);
        assert_eq!(layout::load(&root), Some(place));
        assert_eq!(Ticks::load(&HelperDirs::new(&root).ticks()).mark(&step, "b1"), Some(Mark::Passed), "the tick is saved too");
    }

    #[test]
    fn ticks_that_cannot_be_read_are_not_overwritten_by_the_next_tick() {
        let scratch = Scratch::new("helper-broken-ticks");
        let root = scratch.path("test-helper");
        let dirs = HelperDirs::new(&root);
        dirs.ensure().unwrap();
        let typo = r#"{"v":1,"ticks":[{"build":"b1","hash":"0123456789abcdef","state":"pased"}]}"#;
        std::fs::write(dirs.ticks(), typo).unwrap();
        let news = run_worker(root, false, vec![passed(&Item::step("Editor", "Play the map", "b1"))]);
        assert_eq!(std::fs::read_to_string(dirs.ticks()).unwrap(), typo, "the file stays as it was");
        assert!(news.iter().any(|n| matches!(n, FromWorker::Notice(text) if text.starts_with("The tick could not be saved: "))), "{news:?}");
    }

    #[test]
    fn an_earlier_reply_flag_survives_the_round_trip_and_is_left_out_when_false() {
        let json = serde_json::to_string(&line(Author::You, "hi")).unwrap();
        assert_eq!(json, r#"{"author":"you","text":"hi"}"#);
        let earlier = ChatLine { author: Author::Claude, text: "old".into(), earlier: true };
        let back: ChatLine = serde_json::from_str(&serde_json::to_string(&earlier).unwrap()).unwrap();
        assert_eq!(back, earlier);
    }
}

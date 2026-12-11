//! The drop folders (plan 3.3): unique file names written with `safe_write::create`, a strict
//! name filter, an exclusive claim into `claimed\`, then `done\` (last [`crate::DONE_KEEP`] kept).
//!
//! Delivery is at most once: a file is acted on only after this process claimed it into
//! `claimed\` (a hard link, see `claim`). A file left in `claimed\` (for example when the move to `done\` failed) is never
//! delivered again, and a copy of it that shows up again in the box is dropped.

use crate::protocol::{Direction, Envelope, KNOWN_KINDS, Message, ProtocolError};
use dawsu_foundation::safe_write;
use std::collections::{HashSet, VecDeque};
use std::fmt;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// How long a file may stay unreadable (a write still in progress) before it is set aside.
const UNREADABLE_GRACE_MS: u64 = 10_000;
/// How many message ids one receiver remembers to drop repeats.
const SEEN_IDS: usize = 1_000;

/// The helper's data folder (`%LOCALAPPDATA%\dawsu-rs\test-helper` in the app) and its parts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelperDirs {
    root: PathBuf,
}

impl HelperDirs {
    pub fn new(root: impl Into<PathBuf>) -> HelperDirs {
        HelperDirs { root: root.into() }
    }

    /// Creates every folder the helper uses.
    pub fn ensure(&self) -> std::io::Result<()> {
        for dir in [self.outbox(), self.inbox()] {
            fs::create_dir_all(dir.join("claimed"))?;
            fs::create_dir_all(dir.join("done"))?;
        }
        fs::create_dir_all(self.ideas())?;
        fs::create_dir_all(self.bugs())
    }

    pub fn root(&self) -> &Path {
        &self.root
    }
    /// App to Claude.
    pub fn outbox(&self) -> PathBuf {
        self.root.join("outbox")
    }
    /// Claude to app.
    pub fn inbox(&self) -> PathBuf {
        self.root.join("inbox")
    }
    pub fn ideas(&self) -> PathBuf {
        self.root.join("ideas")
    }
    pub fn bugs(&self) -> PathBuf {
        self.root.join("bugs")
    }
    pub fn lock_file(&self) -> PathBuf {
        self.root.join("app.lock")
    }
    /// The CLI's memory of the app session it last read from.
    pub fn cli_state(&self) -> PathBuf {
        self.root.join("cli-state.json")
    }
    /// The heartbeat of the Claude Code session that reads `outbox\` (`listener.rs`).
    pub fn listener(&self) -> PathBuf {
        self.root.join("listener.json")
    }
    /// The "What to test" list (written by `dawsu-helper checklist build`, read by the app).
    pub fn checklist(&self) -> PathBuf {
        self.root.join("checklist.json")
    }
    /// The owner's ticks (written by the app only).
    pub fn ticks(&self) -> PathBuf {
        self.root.join("ticks.json")
    }
    /// One entry per test build (written by `dawsu-helper checklist build` only).
    pub fn builds(&self) -> PathBuf {
        self.root.join("builds.json")
    }
}

/// A parsed message file name: `<utc-ms>-<pid>-<counter>-<kind>.json`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct MessageName {
    pub ms: u64,
    pub pid: u32,
    pub counter: u64,
    pub kind: String,
}

impl MessageName {
    /// Accepts only `^\d{13}-\d+-\d+-[a-z_]+\.json$`; temporary files (`.` first) never match.
    pub fn parse(file_name: &str) -> Option<MessageName> {
        let stem = file_name.strip_suffix(".json")?;
        let mut parts = stem.splitn(4, '-');
        let (ms, pid, counter, kind) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
        let digits = |s: &str| !s.is_empty() && s.len() <= 20 && s.bytes().all(|b| b.is_ascii_digit());
        if ms.len() != 13 || !digits(ms) || !digits(pid) || !digits(counter) {
            return None;
        }
        if kind.is_empty() || !kind.bytes().all(|b| b.is_ascii_lowercase() || b == b'_') {
            return None;
        }
        Some(MessageName { ms: ms.parse().ok()?, pid: pid.parse().ok()?, counter: counter.parse().ok()?, kind: kind.to_owned() })
    }

    pub fn file_name(&self) -> String {
        format!("{:013}-{}-{}-{}.json", self.ms, self.pid, self.counter, self.kind)
    }
}

/// A failure of the folder IO.
#[derive(Debug)]
pub enum MailError {
    Protocol(ProtocolError),
    Io(dawsu_foundation::Error),
    Scan { dir: PathBuf, source: std::io::Error },
}

impl fmt::Display for MailError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MailError::Protocol(e) => e.fmt(f),
            MailError::Io(e) => e.fmt(f),
            MailError::Scan { dir, source } => write!(f, "reading {} failed: {source}", dawsu_foundation::display_path(dir)),
        }
    }
}

impl std::error::Error for MailError {}

impl From<ProtocolError> for MailError {
    fn from(e: ProtocolError) -> MailError {
        MailError::Protocol(e)
    }
}

/// What happened to a message given to [`Sender::send`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendOutcome {
    Sent(PathBuf),
    /// The box is full and nothing droppable was waiting: the message was not written.
    DroppedFull,
}

/// Writes messages into one box (`outbox\` for the app, `inbox\` for the CLI).
pub struct Sender {
    dir: PathBuf,
    cap: Option<usize>,
    counter: AtomicU64,
    clock: fn() -> u64,
}

impl Sender {
    /// `cap`: most messages that may wait in the box (`Some(OUTBOX_CAP)` for the app's outbox).
    pub fn new(dir: impl Into<PathBuf>, cap: Option<usize>) -> Sender {
        Sender::with_clock(dir, cap, crate::utc_now_ms)
    }

    pub fn with_clock(dir: impl Into<PathBuf>, cap: Option<usize>, clock: fn() -> u64) -> Sender {
        Sender { dir: dir.into(), cap, counter: AtomicU64::new(0), clock }
    }

    /// Writes `envelope` under a new unique name. A name that exists already is never replaced:
    /// the next counter is tried. When the box is full, waiting `hello` then `element_picked`
    /// files are dropped (oldest first) to make room; a droppable message is itself dropped.
    pub fn send(&self, envelope: &Envelope) -> Result<SendOutcome, MailError> {
        let bytes = envelope.to_bytes()?;
        if let Some(cap) = self.cap
            && !self.make_room(cap, &envelope.message)?
        {
            return Ok(SendOutcome::DroppedFull);
        }
        let ms = (self.clock)();
        let pid = std::process::id();
        loop {
            let counter = self.counter.fetch_add(1, Ordering::Relaxed);
            let name = MessageName { ms, pid, counter, kind: envelope.message.kind().to_owned() };
            let path = self.dir.join(name.file_name());
            match safe_write::create(&path, &bytes) {
                Ok(()) => return Ok(SendOutcome::Sent(path)),
                Err(dawsu_foundation::Error::Io { source, .. }) if source.kind() == ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(MailError::Io(e)),
            }
        }
    }

    /// True when there is room for `message` (after dropping droppable waiting files).
    fn make_room(&self, cap: usize, message: &Message) -> Result<bool, MailError> {
        let pending = pending_names(&self.dir)?;
        if pending.len() < cap {
            return Ok(true);
        }
        if message.droppable() {
            return Ok(false);
        }
        let mut excess = pending.len() + 1 - cap;
        for kind in ["hello", "element_picked"] {
            for name in pending.iter().filter(|n| n.kind == kind) {
                if excess == 0 {
                    return Ok(true);
                }
                match fs::remove_file(self.dir.join(name.file_name())) {
                    Ok(()) => excess -= 1,
                    Err(e) if e.kind() == ErrorKind::NotFound => excess -= 1,
                    Err(_) => {}
                }
            }
        }
        Ok(excess == 0)
    }
}

/// Message files waiting in `dir` (top level only), oldest first.
pub fn pending_names(dir: &Path) -> Result<Vec<MessageName>, MailError> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(source) => return Err(MailError::Scan { dir: dir.to_path_buf(), source }),
    };
    let mut names: Vec<MessageName> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|entry| MessageName::parse(entry.file_name().to_str()?))
        .collect();
    names.sort();
    Ok(names)
}

/// Waits until a message file waits in `dir`, checking every `poll`. True when one does;
/// false after `timeout` (`None`: wait for ever). Returns at once while one waits already.
pub fn wait_for_pending(dir: &Path, timeout: Option<Duration>, poll: Duration) -> Result<bool, MailError> {
    wait_for_pending_beating(dir, timeout, poll, Duration::MAX, &mut || {})
}

/// [`wait_for_pending`] that also calls `beat` at start and at least every `every` while it
/// waits (the listener heartbeat of `dawsu-helper wait`).
pub fn wait_for_pending_beating(dir: &Path, timeout: Option<Duration>, poll: Duration, every: Duration, beat: &mut dyn FnMut()) -> Result<bool, MailError> {
    let started = Instant::now();
    beat();
    let mut last_beat = Instant::now();
    loop {
        if !pending_names(dir)?.is_empty() {
            return Ok(true);
        }
        if timeout.is_some_and(|t| started.elapsed() >= t) {
            return Ok(false);
        }
        if last_beat.elapsed() >= every {
            beat();
            last_beat = Instant::now();
        }
        // A poll slower than the beat would let the heartbeat go stale.
        let next_beat = every.saturating_sub(last_beat.elapsed());
        let left = timeout.map_or(Duration::MAX, |t| t.saturating_sub(started.elapsed()));
        std::thread::sleep(poll.min(next_beat).min(left).max(Duration::from_millis(1)));
    }
}

/// Why a waiting file was set aside without being delivered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkipReason {
    /// Larger than [`crate::MAX_MESSAGE_BYTES`].
    Oversize(u64),
    /// Still not valid JSON after the grace time.
    Unreadable,
    /// A `kind` or `v` this version does not know.
    Unknown,
    /// Valid JSON that is not an acceptable message (bad field, wrong direction).
    Invalid(String),
    /// The same file or message id was claimed before.
    Repeat,
}

/// A claimed message: act on it, then call [`Receiver::finish`].
#[derive(Debug, Clone, PartialEq)]
pub struct Received {
    pub name: MessageName,
    pub envelope: Envelope,
    pub claimed: PathBuf,
}

/// What one [`Receiver::take`] did.
#[derive(Debug, Default)]
pub struct TakeReport {
    pub messages: Vec<Received>,
    pub skipped: Vec<(String, SkipReason)>,
}

/// Reads one box (`inbox\` for the app, `outbox\` for the CLI).
pub struct Receiver {
    dir: PathBuf,
    expected: Direction,
    keep_done: usize,
    clock: fn() -> u64,
    seen: HashSet<(String, String)>,
    seen_order: VecDeque<(String, String)>,
}

impl Receiver {
    pub fn new(dir: impl Into<PathBuf>, expected: Direction) -> Receiver {
        Receiver::with_clock(dir, expected, crate::utc_now_ms)
    }

    pub fn with_clock(dir: impl Into<PathBuf>, expected: Direction, clock: fn() -> u64) -> Receiver {
        Receiver { dir: dir.into(), expected, keep_done: crate::DONE_KEEP, clock, seen: HashSet::new(), seen_order: VecDeque::new() }
    }

    fn claimed_dir(&self) -> PathBuf {
        self.dir.join("claimed")
    }

    fn done_dir(&self) -> PathBuf {
        self.dir.join("done")
    }

    /// Claims up to `limit` waiting messages, oldest first. A file that is not yet valid JSON
    /// stays for the next call (a write may still be in progress) until its grace time ends.
    pub fn take(&mut self, limit: usize) -> Result<TakeReport, MailError> {
        let mut report = TakeReport::default();
        fs::create_dir_all(self.claimed_dir()).map_err(|source| MailError::Scan { dir: self.claimed_dir(), source })?;
        for name in pending_names(&self.dir)? {
            if report.messages.len() >= limit {
                break;
            }
            let file = name.file_name();
            let path = self.dir.join(&file);
            if self.claimed_dir().join(&file).exists() || self.done_dir().join(&file).exists() {
                self.drop_repeat(&path, &file, &mut report);
                continue;
            }
            let size = match fs::metadata(&path) {
                Ok(meta) => meta.len(),
                Err(_) => continue,
            };
            if size > crate::MAX_MESSAGE_BYTES as u64 {
                self.set_aside(&path, &file, SkipReason::Oversize(size), &mut report);
                continue;
            }
            let Ok(bytes) = fs::read(&path) else { continue };
            let envelope = match self.parse(&bytes) {
                Ok(envelope) => envelope,
                Err(SkipReason::Unreadable) => {
                    if (self.clock)().saturating_sub(name.ms) > UNREADABLE_GRACE_MS {
                        self.set_aside(&path, &file, SkipReason::Unreadable, &mut report);
                    }
                    continue;
                }
                Err(reason) => {
                    self.set_aside(&path, &file, reason, &mut report);
                    continue;
                }
            };
            let key = (envelope.session.clone(), envelope.id.clone());
            if self.seen.contains(&key) {
                self.drop_repeat(&path, &file, &mut report);
                continue;
            }
            let claimed = self.claimed_dir().join(&file);
            if !claim(&path, &claimed) {
                continue; // another reader won the claim
            }
            self.remember(key);
            report.messages.push(Received { name, envelope, claimed });
        }
        Ok(report)
    }

    fn parse(&self, bytes: &[u8]) -> Result<Envelope, SkipReason> {
        let value: serde_json::Value = serde_json::from_slice(bytes).map_err(|_| SkipReason::Unreadable)?;
        let known_version = value.get("v").and_then(serde_json::Value::as_u64) == Some(u64::from(crate::protocol::PROTOCOL_VERSION));
        let known_kind = value.get("kind").and_then(serde_json::Value::as_str).is_some_and(|k| KNOWN_KINDS.contains(&k));
        if !known_version || !known_kind {
            return Err(SkipReason::Unknown);
        }
        let envelope: Envelope = serde_json::from_value(value).map_err(|e| SkipReason::Invalid(e.to_string()))?;
        envelope.validate(self.expected).map_err(|e| SkipReason::Invalid(e.to_string()))?;
        Ok(envelope)
    }

    fn remember(&mut self, key: (String, String)) {
        if self.seen_order.len() >= SEEN_IDS
            && let Some(old) = self.seen_order.pop_front()
        {
            self.seen.remove(&old);
        }
        self.seen.insert(key.clone());
        self.seen_order.push_back(key);
    }

    /// Moves a file that will never be delivered into `done\` (claimed first, so only one
    /// reader moves it).
    fn set_aside(&self, path: &Path, file: &str, reason: SkipReason, report: &mut TakeReport) {
        let claimed = self.claimed_dir().join(file);
        if claim(path, &claimed) {
            let _ = self.move_to_done(&claimed, file);
            report.skipped.push((file.to_owned(), reason));
        }
    }

    /// A repeat of a file or id claimed before: removed from the box, never delivered.
    fn drop_repeat(&self, path: &Path, file: &str, report: &mut TakeReport) {
        if fs::remove_file(path).is_ok() {
            report.skipped.push((file.to_owned(), SkipReason::Repeat));
        }
    }

    /// Moves a handled message into `done\` and keeps the newest [`crate::DONE_KEEP`] there.
    /// If this fails the file stays in `claimed\` and is still never delivered again.
    pub fn finish(&self, received: &Received) -> Result<(), MailError> {
        self.move_to_done(&received.claimed, &received.name.file_name())
    }

    fn move_to_done(&self, claimed: &Path, file: &str) -> Result<(), MailError> {
        let done = self.done_dir();
        fs::create_dir_all(&done).map_err(|source| MailError::Scan { dir: done.clone(), source })?;
        safe_write::rename_waiting(claimed, &done.join(file)).map_err(MailError::Io)?;
        let names = pending_names(&done)?;
        for name in names.iter().take(names.len().saturating_sub(self.keep_done)) {
            let _ = fs::remove_file(done.join(name.file_name()));
        }
        Ok(())
    }
}

/// Claims `path` as `claimed` so that only one reader wins. A plain rename is not enough: on
/// Windows `fs::rename` renames through an open handle, so two readers that both opened the
/// file before the first rename both succeed (seen in the two-thread test). A hard link fails
/// when `claimed` exists, so the second reader loses; the waiting name is then removed.
/// Without hard links (FAT) it falls back to a rename.
fn claim(path: &Path, claimed: &Path) -> bool {
    match fs::hard_link(path, claimed) {
        Ok(()) => {
            // If this fails the waiting copy stays; the next take drops it as a repeat.
            let _ = fs::remove_file(path);
            true
        }
        Err(e) if hard_link_unsupported(&e) => safe_write::rename_waiting(path, claimed).is_ok(),
        Err(_) => false,
    }
}

fn hard_link_unsupported(e: &std::io::Error) -> bool {
    e.kind() == ErrorKind::Unsupported || (cfg!(windows) && matches!(e.raw_os_error(), Some(1 | 50)))
}

#[cfg(test)]
mod tests;

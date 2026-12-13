//! GUI Test Helper (test builds only, plan `2026-12-11-gui-test-helper`).
//!
//! A test build of dawsu! and a Claude Code session on the same PC talk through message files
//! in the helper's data folder (`%LOCALAPPDATA%\dawsu-rs\test-helper`). The app writes to
//! `outbox\` and reads `inbox\`; the `dawsu-helper` CLI does the opposite. No network.
//!
//! This crate holds the protocol, the folder IO (unique names, claim by rename, `done\`
//! rotation, caps), the single-instance lock, the idea folder rules, the bug recorder and bug
//! folders (crop, PNG, GIF), the "What to test" checklist builder and its stores, and the CLI. It has no
//! egui, no editor state and no audio. dawsu-native uses it only behind its `test-helper`
//! feature, which no release build turns on.

pub mod bug;
pub mod checklist;
pub mod cli;
pub mod ideas;
pub mod listener;
pub mod lock;
pub mod mailbox;
pub mod marker;
pub mod protocol;
pub mod recording;
pub mod report;
pub mod send;
pub mod tokens;

pub use ideas::{IdeaError, QueueClaim, is_valid_idea_id, queue_claim, resolve_idea_dir};
pub use lock::{AppLock, LockOutcome};
pub use mailbox::{HelperDirs, MailError, MessageName, Received, Receiver, SendOutcome, Sender, SkipReason, TakeReport, wait_for_pending};
pub use protocol::{Direction, Element, Envelope, HighlightTarget, Message, ProtocolError, Rect};

/// Most bytes one message file may hold.
pub const MAX_MESSAGE_BYTES: usize = 64 * 1024;
/// Replies longer than this (JSON-encoded text) are split over several messages.
pub const REPLY_SPLIT_BYTES: usize = 60 * 1024;
/// Most messages waiting in `outbox\`; above it the app drops `hello` and `element_picked` first.
pub const OUTBOX_CAP: usize = 500;
/// Messages kept in each `done\` folder.
pub const DONE_KEEP: usize = 200;
/// Most inbound messages the app handles per worker tick.
pub const INBOUND_PER_TICK: usize = 20;

/// Milliseconds since the Unix epoch, UTC.
pub fn utc_now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

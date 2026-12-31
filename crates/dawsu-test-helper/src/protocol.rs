//! Message protocol, version 1 (plan 3.3): JSON, one message per file, at most 64 KiB.
//!
//! Every message carries `v`, `session` (random per app start) and `id`. Messages from Claude to
//! the app carry ids, never paths: the app resolves an `idea_id` under its own `ideas\` folder.
//! Inbound messages are data: the app only shows text, draws an outline or reloads a file.

use serde::{Deserialize, Serialize};
use std::collections::hash_map::RandomState;
use std::fmt;
use std::hash::{BuildHasher, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};

/// The protocol version this crate reads and writes.
pub const PROTOCOL_VERSION: u32 = 1;

/// A rectangle, `min` and `max` corners, in points or pixels as the field name says.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub min: [f32; 2],
    pub max: [f32; 2],
}

/// An element the owner pointed at (plan 3.4). `node_id` is the egui `Id` value, valid for one
/// app session only. Custom-painted areas have no node: then `inside` names the enclosing node
/// and `pointer` holds the click position.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Element {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub rect_points: Rect,
    pub rect_pixels: Rect,
    pub pixels_per_point: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inside: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pointer: Option<[f32; 2]>,
}

/// What a `highlight` points at: a node id, a label (and role), or a rectangle in points.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum HighlightTarget {
    NodeId {
        node_id: u64,
    },
    Label {
        label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        role: Option<String>,
    },
    Rect {
        rect: Rect,
    },
}

/// Which way a message travels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// From the app (outbox) to Claude.
    ToClaude,
    /// From Claude (inbox) to the app.
    ToApp,
}

/// The message body; `kind` is its tag.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Message {
    // App to Claude.
    Hello {
        version: String,
        build: String,
        data_dir: String,
    },
    Chat {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        element: Option<Element>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        bug_id: Option<String>,
    },
    BugSaved {
        bug_id: String,
        dir: String,
    },
    ElementPicked {
        element: Element,
    },
    MockupRequest {
        idea_id: String,
        dir: String,
    },
    QueueRequest {
        idea_id: String,
        dir: String,
    },
    // Claude to app.
    Reply {
        text: String,
    },
    Highlight {
        target: HighlightTarget,
        seconds: f32,
    },
    MockupReady {
        idea_id: String,
        #[serde(default)]
        html_only: bool,
    },
    Queued {
        idea_id: String,
        task_id: String,
    },
    ChecklistReload,
}

/// Every `kind` this version knows; files with another kind are skipped.
pub const KNOWN_KINDS: [&str; 11] =
    ["hello", "chat", "bug_saved", "element_picked", "mockup_request", "queue_request", "reply", "highlight", "mockup_ready", "queued", "checklist_reload"];

impl Message {
    /// The `kind` tag, as in the file name.
    pub fn kind(&self) -> &'static str {
        match self {
            Message::Hello { .. } => "hello",
            Message::Chat { .. } => "chat",
            Message::BugSaved { .. } => "bug_saved",
            Message::ElementPicked { .. } => "element_picked",
            Message::MockupRequest { .. } => "mockup_request",
            Message::QueueRequest { .. } => "queue_request",
            Message::Reply { .. } => "reply",
            Message::Highlight { .. } => "highlight",
            Message::MockupReady { .. } => "mockup_ready",
            Message::Queued { .. } => "queued",
            Message::ChecklistReload => "checklist_reload",
        }
    }

    /// Which way this kind travels.
    pub fn direction(&self) -> Direction {
        match self {
            Message::Hello { .. }
            | Message::Chat { .. }
            | Message::BugSaved { .. }
            | Message::ElementPicked { .. }
            | Message::MockupRequest { .. }
            | Message::QueueRequest { .. } => Direction::ToClaude,
            Message::Reply { .. } | Message::Highlight { .. } | Message::MockupReady { .. } | Message::Queued { .. } | Message::ChecklistReload => {
                Direction::ToApp
            }
        }
    }

    /// Kinds the app drops first when the outbox is full.
    pub fn droppable(&self) -> bool {
        matches!(self, Message::Hello { .. } | Message::ElementPicked { .. })
    }
}

/// One message file: version, session, id and the body.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Envelope {
    pub v: u32,
    pub session: String,
    pub id: String,
    #[serde(flatten)]
    pub message: Message,
}

/// Why a message is not acceptable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProtocolError {
    /// The serialized message is larger than [`crate::MAX_MESSAGE_BYTES`].
    TooLarge(usize),
    /// The message travels the other way (for example a `hello` in the inbox).
    WrongDirection(&'static str),
    /// A field is not in its allowed form (for example a path-shaped `idea_id`).
    BadField { field: &'static str, value: String },
}

impl fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProtocolError::TooLarge(n) => write!(f, "message is {n} bytes, more than {} allowed", crate::MAX_MESSAGE_BYTES),
            ProtocolError::WrongDirection(kind) => write!(f, "`{kind}` does not travel this way"),
            ProtocolError::BadField { field, value } => write!(f, "`{field}` is not allowed: {value:?}"),
        }
    }
}

impl std::error::Error for ProtocolError {}

impl Envelope {
    /// A new message of this session with a fresh id.
    pub fn new(session: &str, message: Message) -> Envelope {
        Envelope { v: PROTOCOL_VERSION, session: session.to_owned(), id: new_message_id(), message }
    }

    /// The JSON bytes of this message, refused when larger than [`crate::MAX_MESSAGE_BYTES`].
    pub fn to_bytes(&self) -> Result<Vec<u8>, ProtocolError> {
        let bytes = serde_json::to_vec(self).expect("a message always serializes");
        if bytes.len() > crate::MAX_MESSAGE_BYTES {
            return Err(ProtocolError::TooLarge(bytes.len()));
        }
        Ok(bytes)
    }

    /// Checks the direction and every id-shaped field. `Receiver` skips other versions before this.
    pub fn validate(&self, expected: Direction) -> Result<(), ProtocolError> {
        if self.message.direction() != expected {
            return Err(ProtocolError::WrongDirection(self.message.kind()));
        }
        check(&self.session, "session", is_token)?;
        check(&self.id, "id", is_token)?;
        match &self.message {
            Message::MockupRequest { idea_id, .. } | Message::QueueRequest { idea_id, .. } | Message::MockupReady { idea_id, .. } => {
                check(idea_id, "idea_id", crate::is_valid_idea_id)
            }
            Message::Queued { idea_id, task_id } => {
                check(idea_id, "idea_id", crate::is_valid_idea_id)?;
                check(task_id, "task_id", is_token)
            }
            Message::BugSaved { bug_id, .. } | Message::Chat { bug_id: Some(bug_id), .. } => check(bug_id, "bug_id", is_valid_bug_id),
            Message::Highlight { seconds, .. } if !seconds.is_finite() || *seconds < 0.0 => {
                Err(ProtocolError::BadField { field: "seconds", value: seconds.to_string() })
            }
            _ => Ok(()),
        }
    }
}

fn check(value: &str, field: &'static str, ok: fn(&str) -> bool) -> Result<(), ProtocolError> {
    if ok(value) { Ok(()) } else { Err(ProtocolError::BadField { field, value: value.chars().take(80).collect() }) }
}

/// 1-64 ASCII letters, digits, `-`, `_` or `.`, not starting with `.`: never a path.
fn is_token(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && !value.starts_with('.')
        && !value.contains("..")
        && value.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// A bug id: the folder name `bugs\<utc-ms>`, 13 digits.
pub fn is_valid_bug_id(value: &str) -> bool {
    value.len() == 13 && value.bytes().all(|b| b.is_ascii_digit())
}

/// A random id for one app start (std only: `RandomState` keys are random per process).
pub fn new_session_id() -> String {
    let mut hasher = RandomState::new().build_hasher();
    hasher.write_u64(crate::utc_now_ms());
    hasher.write_u32(std::process::id());
    hasher.write_u64(NEXT_ID.fetch_add(1, Ordering::Relaxed));
    format!("{:016x}", hasher.finish())
}

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

/// A message id unique on this PC: `<utc-ms>-<pid>-<counter>`.
pub fn new_message_id() -> String {
    format!("{}-{}-{}", crate::utc_now_ms(), std::process::id(), NEXT_ID.fetch_add(1, Ordering::Relaxed))
}

/// Splits `text` into pieces whose JSON-encoded form is at most `max_json_bytes` (quotes and
/// control characters grow when encoded). Splits only at char boundaries; an empty text gives
/// one empty piece.
pub fn split_reply(text: &str, max_json_bytes: usize) -> Vec<String> {
    let mut pieces = Vec::new();
    let mut current = String::new();
    let mut size = 2; // the quotes
    for c in text.chars() {
        let n = json_len(c);
        if size + n > max_json_bytes && !current.is_empty() {
            pieces.push(std::mem::take(&mut current));
            size = 2;
        }
        current.push(c);
        size += n;
    }
    if !current.is_empty() || pieces.is_empty() {
        pieces.push(current);
    }
    pieces
}

/// Bytes `c` takes inside a JSON string written by serde_json.
fn json_len(c: char) -> usize {
    match c {
        '"' | '\\' | '\n' | '\r' | '\t' | '\u{8}' | '\u{c}' => 2,
        c if (c as u32) < 0x20 => 6,
        c => c.len_utf8(),
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-test-helper/unit/protocol.rs"]
mod tests;

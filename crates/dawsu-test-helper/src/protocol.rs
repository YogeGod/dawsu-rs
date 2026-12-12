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
    /// `v` is not [`PROTOCOL_VERSION`].
    Version(u32),
}

impl fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProtocolError::TooLarge(n) => write!(f, "message is {n} bytes, more than {} allowed", crate::MAX_MESSAGE_BYTES),
            ProtocolError::WrongDirection(kind) => write!(f, "`{kind}` does not travel this way"),
            ProtocolError::BadField { field, value } => write!(f, "`{field}` is not allowed: {value:?}"),
            ProtocolError::Version(v) => write!(f, "protocol version {v} is not {PROTOCOL_VERSION}"),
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

    /// Checks the version, the direction and every id-shaped field.
    pub fn validate(&self, expected: Direction) -> Result<(), ProtocolError> {
        if self.v != PROTOCOL_VERSION {
            return Err(ProtocolError::Version(self.v));
        }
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
mod tests {
    use super::*;

    fn element() -> Element {
        Element {
            node_id: Some(u64::MAX - 7),
            role: Some("Button".into()),
            label: Some("Save".into()),
            rect_points: Rect { min: [812.5, 430.25], max: [876.0, 452.0] },
            rect_pixels: Rect { min: [1015.625, 537.8125], max: [1095.0, 565.0] },
            pixels_per_point: 1.25,
            inside: None,
            pointer: Some([820.0, 440.0]),
        }
    }

    fn every_kind() -> Vec<Message> {
        vec![
            Message::Hello { version: "2.0.0-beta.3".into(), build: "c41aacc-dirty".into(), data_dir: r"C:\Users\x\AppData\Local\dawsu-rs\test-helper".into() },
            Message::Chat { text: "the \"Save\" button\nflickers".into(), element: Some(element()), bug_id: Some("1765430000123".into()) },
            Message::Chat { text: "plain".into(), element: None, bug_id: None },
            Message::BugSaved { bug_id: "1765430000123".into(), dir: r"C:\data\test-helper\bugs\1765430000123".into() },
            Message::ElementPicked { element: Element { node_id: None, inside: Some("Timeline".into()), ..element() } },
            Message::MockupRequest { idea_id: "20261211T045700123Z".into(), dir: r"C:\data\ideas\20261211T045700123Z".into() },
            Message::QueueRequest { idea_id: "20261211T045700123Z".into(), dir: r"C:\data\ideas\20261211T045700123Z".into() },
            Message::Reply { text: "Looks like a layout shift. ✓ 日本語".into() },
            Message::Highlight { target: HighlightTarget::NodeId { node_id: u64::MAX - 1 }, seconds: 3.0 },
            Message::Highlight { target: HighlightTarget::Label { label: "Save".into(), role: Some("Button".into()) }, seconds: 2.5 },
            Message::Highlight { target: HighlightTarget::Label { label: "Save".into(), role: None }, seconds: 1.0 },
            Message::Highlight { target: HighlightTarget::Rect { rect: Rect { min: [1.0, 2.0], max: [3.5, 4.5] } }, seconds: 10.0 },
            Message::MockupReady { idea_id: "20261211T045700123Z".into(), html_only: true },
            Message::Queued { idea_id: "20261211T045700123Z".into(), task_id: "T-123".into() },
            Message::ChecklistReload,
        ]
    }

    #[test]
    fn every_message_kind_round_trips_through_json_and_validates() {
        let session = new_session_id();
        let mut kinds = std::collections::BTreeSet::new();
        for message in every_kind() {
            let envelope = Envelope::new(&session, message);
            let bytes = envelope.to_bytes().unwrap();
            let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(json["kind"], envelope.message.kind(), "{json}");
            assert_eq!(json["v"], 1);
            assert_eq!(json["session"], session.as_str());
            let back: Envelope = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(back, envelope);
            back.validate(envelope.message.direction()).unwrap();
            kinds.insert(envelope.message.kind());
        }
        assert_eq!(kinds.len(), KNOWN_KINDS.len());
        assert!(KNOWN_KINDS.iter().all(|k| kinds.contains(k)));
    }

    #[test]
    fn node_ids_above_2_pow_53_survive_the_round_trip() {
        let json = r#"{"v":1,"session":"s1","id":"i1","kind":"highlight","target":{"node_id":18446744073709551614},"seconds":2}"#;
        let envelope: Envelope = serde_json::from_str(json).unwrap();
        assert_eq!(envelope.message, Message::Highlight { target: HighlightTarget::NodeId { node_id: 18446744073709551614 }, seconds: 2.0 });
    }

    #[test]
    fn oversize_messages_are_refused() {
        let envelope = Envelope::new("s1", Message::Reply { text: "x".repeat(crate::MAX_MESSAGE_BYTES) });
        assert!(matches!(envelope.to_bytes(), Err(ProtocolError::TooLarge(n)) if n > crate::MAX_MESSAGE_BYTES));
        let fits = Envelope::new("s1", Message::Reply { text: "x".repeat(crate::REPLY_SPLIT_BYTES) });
        assert!(fits.to_bytes().is_ok());
    }

    #[test]
    fn path_shaped_ids_and_wrong_directions_are_rejected() {
        for idea_id in [r"..\..\Windows", "../x", r"C:\Users", "20261211T045700123Z/..", "", "20261211T045700123Z\\x", "/etc/passwd"] {
            let envelope = Envelope::new("s1", Message::MockupReady { idea_id: idea_id.into(), html_only: false });
            assert!(matches!(envelope.validate(Direction::ToApp), Err(ProtocolError::BadField { field: "idea_id", .. })), "{idea_id:?}");
            let envelope = Envelope::new("s1", Message::Queued { idea_id: "20261211T045700123Z".into(), task_id: idea_id.into() });
            assert!(envelope.validate(Direction::ToApp).is_err(), "task_id {idea_id:?}");
        }
        let hello = Envelope::new("s1", Message::Hello { version: "1".into(), build: "b".into(), data_dir: "d".into() });
        assert_eq!(hello.validate(Direction::ToApp), Err(ProtocolError::WrongDirection("hello")));
        let mut reply = Envelope::new("s1", Message::Reply { text: "hi".into() });
        reply.session = r"..\x".into();
        assert!(reply.validate(Direction::ToApp).is_err());
        let mut reply = Envelope::new("s1", Message::Reply { text: "hi".into() });
        reply.v = 2;
        assert_eq!(reply.validate(Direction::ToApp), Err(ProtocolError::Version(2)));
        let nan = Envelope::new("s1", Message::Highlight { target: HighlightTarget::NodeId { node_id: 1 }, seconds: f32::NAN });
        assert!(nan.validate(Direction::ToApp).is_err());
    }

    #[test]
    fn session_and_message_ids_are_unique_tokens() {
        let a = new_session_id();
        let b = new_session_id();
        assert_ne!(a, b);
        assert!(is_token(&a) && is_token(&b));
        let ids: std::collections::BTreeSet<String> = (0..100).map(|_| new_message_id()).collect();
        assert_eq!(ids.len(), 100);
        assert!(ids.iter().all(|id| is_token(id)));
    }

    #[test]
    fn long_replies_split_on_encoded_size_and_char_boundaries() {
        let text: String = "ab\"日\n".repeat(40_000);
        let pieces = split_reply(&text, crate::REPLY_SPLIT_BYTES);
        assert!(pieces.len() >= 3, "{}", pieces.len());
        assert_eq!(pieces.concat(), text);
        for piece in &pieces {
            let encoded = serde_json::to_string(piece).unwrap();
            assert!(encoded.len() <= crate::REPLY_SPLIT_BYTES, "{}", encoded.len());
            let envelope = Envelope::new("s1", Message::Reply { text: piece.clone() });
            assert!(envelope.to_bytes().is_ok());
        }
        assert_eq!(split_reply("", 100), vec![String::new()]);
        assert_eq!(split_reply("short", 100), vec!["short".to_owned()]);
        let control = "\u{1}".repeat(30);
        let pieces = split_reply(&control, 62);
        assert!(pieces.iter().all(|p| serde_json::to_string(p).unwrap().len() <= 62));
        assert_eq!(pieces.concat(), control);
    }
}

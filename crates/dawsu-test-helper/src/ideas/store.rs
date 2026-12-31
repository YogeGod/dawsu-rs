//! The idea store (plan 3.7, S6): one folder per UI idea, `ideas\<idea_id>\`, holding
//! `idea.md` (the owner's text), `context.png` (the dragged box, when there was one),
//! `element.json` (the element pointed at and/or the box, when there was one) and `status.json`.
//! The listener adds `mockup.html` and `mockup.png` (S7).
//!
//! The folder is made with `create_dir` (never reused) and its first files with
//! `safe_write::create`; only `status.json` is rewritten, with `safe_write::write_new`.
//!
//! **`status.json` is read by the listener**, so its `status` words are the plan's own:
//! `new`, `mockup asked`, `mockup ready`, `queue asked`, `sent to queue`. The listener acts on a
//! `queue_request` only while the status says `queue asked` with no `task_id` (plan 3.8).
//! Statuses move only by [`IdeaStatus::apply`]: an owner click (`AskMockup`, `AskQueue`) or
//! Claude's answer to one (`MockupReady`, `Queued`). An answer never moves an idea the owner
//! did not click, and nothing moves back.

use super::{IdeaError, resolve_idea_dir};
use crate::protocol::{Element, Rect};
use dawsu_foundation::safe_write;
use serde::{Deserialize, Serialize};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// The `status.json` format version.
pub const STATUS_VERSION: u32 = 1;
pub const IDEA_FILE: &str = "idea.md";
pub const CONTEXT_FILE: &str = "context.png";
pub const ELEMENT_FILE: &str = "element.json";
pub const STATUS_FILE: &str = "status.json";
/// Written by the listener (S7).
pub const MOCKUP_PNG: &str = "mockup.png";
pub const MOCKUP_HTML: &str = "mockup.html";
/// Thumbnails fit in this box (pixels), aspect kept; plan 3.7: 160 px.
pub const THUMB_SIZE: [u32; 2] = [160, 90];
/// Pictures larger than this are not read for a thumbnail.
const THUMB_SOURCE_MAX_BYTES: u64 = 32 * 1024 * 1024;
/// The list shows at most this many characters of the first line.
const FIRST_LINE_CHARS: usize = 80;

/// Where an idea is. Serialized with the plan's words (see the module docs).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Stage {
    #[serde(rename = "new")]
    New,
    #[serde(rename = "mockup asked")]
    MockupAsked,
    #[serde(rename = "mockup ready")]
    MockupReady,
    #[serde(rename = "queue asked")]
    QueueAsked,
    #[serde(rename = "sent to queue")]
    SentToQueue,
}

/// `status.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdeaStatus {
    pub v: u32,
    pub status: Stage,
    /// The last mockup has no PNG (no browser was found).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub html_only: bool,
    /// The work-queue task made from this idea.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    pub updated_ms: u64,
}

/// What moves an idea's status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The owner pressed "Create HTML/PNG mockup".
    AskMockup,
    /// Claude made the mockup (`mockup_ready`).
    MockupReady { html_only: bool },
    /// The owner confirmed "Send to queue".
    AskQueue,
    /// Claude added the queue proposal (`queued`).
    Queued { task_id: String },
}

impl Event {
    fn name(&self) -> &'static str {
        match self {
            Event::AskMockup => "mockup request",
            Event::MockupReady { .. } => "mockup_ready",
            Event::AskQueue => "queue request",
            Event::Queued { .. } => "queued",
        }
    }
}

impl IdeaStatus {
    pub fn new(now_ms: u64) -> IdeaStatus {
        IdeaStatus { v: STATUS_VERSION, status: Stage::New, html_only: false, task_id: None, updated_ms: now_ms }
    }

    /// The status after `event`, or [`IdeaError::Refused`] when `event` does not apply here.
    pub fn apply(&self, event: &Event, now_ms: u64) -> Result<IdeaStatus, IdeaError> {
        use Stage::*;
        let status = match (self.status, event) {
            (New | MockupReady, Event::AskMockup) => MockupAsked,
            (MockupAsked | MockupReady, Event::MockupReady { .. }) => MockupReady,
            (New | MockupAsked | MockupReady, Event::AskQueue) => QueueAsked,
            (QueueAsked, Event::Queued { .. }) => SentToQueue,
            (from, event) => return Err(IdeaError::Refused { from: from.word(), event: event.name() }),
        };
        let mut next = IdeaStatus { status, updated_ms: now_ms, ..self.clone() };
        match event {
            Event::AskMockup => next.html_only = false,
            Event::MockupReady { html_only } => next.html_only = *html_only,
            Event::Queued { task_id } => next.task_id = Some(task_id.clone()),
            Event::AskQueue => {}
        }
        Ok(next)
    }

    /// The status as the owner reads it, for example `sent to queue (T-123)`.
    pub fn label(&self) -> String {
        match (self.status, &self.task_id) {
            (Stage::MockupReady, _) if self.html_only => "mockup ready (HTML only)".into(),
            (Stage::SentToQueue, Some(task)) => format!("sent to queue ({task})"),
            (stage, _) => stage.word().into(),
        }
    }
}

impl Stage {
    /// The plan's word for this stage (as in `status.json`).
    pub fn word(self) -> &'static str {
        match self {
            Stage::New => "new",
            Stage::MockupAsked => "mockup asked",
            Stage::MockupReady => "mockup ready",
            Stage::QueueAsked => "queue asked",
            Stage::SentToQueue => "sent to queue",
        }
    }
}

/// `element.json`: what the idea points at.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IdeaContext {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub element: Option<Element>,
    /// The dragged box, in points (`context.png` is this box).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub box_points: Option<Rect>,
}

/// An idea as the owner saves it.
#[derive(Debug, Clone, PartialEq)]
pub struct NewIdea<'a> {
    pub text: &'a str,
    pub element: Option<Element>,
    pub box_points: Option<Rect>,
    /// The box's picture (PNG).
    pub context_png: Option<Vec<u8>>,
}

/// A saved idea: its id (the folder name) and folder.
#[derive(Debug, Clone, PartialEq)]
pub struct SavedIdea {
    pub id: String,
    pub dir: PathBuf,
}

/// The idea id of `ms` (UTC): `YYYYMMDDTHHMMSSmmmZ`.
pub fn idea_id_from_ms(ms: u64) -> String {
    let (days, ms_of_day) = (ms / 86_400_000, ms % 86_400_000);
    let (y, m, d) = civil_from_days(days as i64);
    let (h, min, s, milli) = (ms_of_day / 3_600_000, ms_of_day / 60_000 % 60, ms_of_day / 1000 % 60, ms_of_day % 1000);
    format!("{y:04}{m:02}{d:02}T{h:02}{min:02}{s:02}{milli:03}Z")
}

/// Year, month, day of a day count since 1970-01-01 (Howard Hinnant's `civil_from_days`).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

fn io(e: impl std::fmt::Display) -> IdeaError {
    IdeaError::Io(e.to_string())
}

/// Saves a new idea under `ideas_root` with the id of `now_ms` (one millisecond later while the
/// name is taken). An empty text is refused.
pub fn save_idea(ideas_root: &Path, now_ms: u64, idea: &NewIdea<'_>) -> Result<SavedIdea, IdeaError> {
    let text = idea.text.trim();
    if text.is_empty() {
        return Err(IdeaError::Empty);
    }
    std::fs::create_dir_all(ideas_root).map_err(io)?;
    let saved = (now_ms..now_ms + 1000)
        .find_map(|ms| {
            let id = idea_id_from_ms(ms);
            let dir = ideas_root.join(&id);
            match std::fs::create_dir(&dir) {
                Ok(()) => Some(Ok(SavedIdea { id, dir })),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => None,
                Err(e) => Some(Err(io(e))),
            }
        })
        .unwrap_or_else(|| Err(IdeaError::Io("no free idea folder name".into())))?;
    let dir = &saved.dir;
    safe_write::create(&dir.join(IDEA_FILE), format!("{text}\n").as_bytes()).map_err(io)?;
    if let Some(png) = &idea.context_png {
        safe_write::create(&dir.join(CONTEXT_FILE), png).map_err(io)?;
    }
    if idea.element.is_some() || idea.box_points.is_some() {
        let context = IdeaContext { element: idea.element.clone(), box_points: idea.box_points };
        safe_write::create(&dir.join(ELEMENT_FILE), &serde_json::to_vec_pretty(&context).expect("context serializes")).map_err(io)?;
    }
    // Last: a folder with a status is a whole idea.
    write_status(dir, &IdeaStatus::new(now_ms))?;
    Ok(saved)
}

/// Reads `status.json` of the idea folder `dir`.
pub fn load_status(dir: &Path) -> Result<IdeaStatus, IdeaError> {
    let bytes = std::fs::read(dir.join(STATUS_FILE)).map_err(io)?;
    serde_json::from_slice(&bytes).map_err(io)
}

/// Writes `status.json` of the idea folder `dir` (replaces it).
pub fn write_status(dir: &Path, status: &IdeaStatus) -> Result<(), IdeaError> {
    safe_write::write_new(&dir.join(STATUS_FILE), &serde_json::to_vec_pretty(status).expect("status serializes")).map_err(io)
}

/// A status change: the folder, the status before (for a rollback) and after.
#[derive(Debug, Clone, PartialEq)]
pub struct StatusChange {
    pub dir: PathBuf,
    pub old: IdeaStatus,
    pub new: IdeaStatus,
}

/// Applies `event` to the idea `idea_id` under `ideas_root` (resolved with the containment
/// check) and saves the new status.
pub fn update_status(ideas_root: &Path, idea_id: &str, event: &Event, now_ms: u64) -> Result<StatusChange, IdeaError> {
    let dir = resolve_idea_dir(ideas_root, idea_id)?;
    let old = load_status(&dir)?;
    let new = old.apply(event, now_ms)?;
    write_status(&dir, &new)?;
    Ok(StatusChange { dir, old, new })
}

/// The picture a thumbnail is made from, and when it last changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThumbSource {
    pub path: PathBuf,
    pub mtime_ms: u64,
}

impl ThumbSource {
    /// A key that changes when the picture does (a new mockup replaces the box picture).
    pub fn key(&self, idea_id: &str) -> String {
        let file = self.path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
        format!("{idea_id}/{file}/{}", self.mtime_ms)
    }
}

/// One idea in the list.
#[derive(Debug, Clone, PartialEq)]
pub struct IdeaSummary {
    pub id: String,
    pub dir: PathBuf,
    pub status: IdeaStatus,
    /// The first line of `idea.md`, at most 80 characters.
    pub first_line: String,
    /// `mockup.png`, else `context.png`, when there is one.
    pub thumb: Option<ThumbSource>,
}

/// Every idea under `ideas_root`, newest first. Folders that are not ideas (another name, a
/// file, no readable `status.json`) are left out; a missing `ideas_root` is an empty list.
pub fn list_ideas(ideas_root: &Path) -> Result<Vec<IdeaSummary>, IdeaError> {
    let entries = match std::fs::read_dir(ideas_root) {
        Ok(entries) => entries,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(io(e)),
    };
    let mut ideas = Vec::new();
    for entry in entries.flatten() {
        let id = entry.file_name().to_string_lossy().into_owned();
        // NTFS: the entry's own type, never its cached metadata.
        if !super::is_valid_idea_id(&id) || !entry.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let dir = entry.path();
        let Ok(status) = load_status(&dir) else { continue };
        let text = std::fs::read_to_string(dir.join(IDEA_FILE)).unwrap_or_default();
        let first_line = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").chars().take(FIRST_LINE_CHARS).collect();
        let thumb = [MOCKUP_PNG, CONTEXT_FILE].into_iter().find_map(|file| {
            let path = dir.join(file);
            // A live read of the file's own metadata (NTFS rule).
            let meta = std::fs::metadata(&path).ok().filter(|m| m.is_file())?;
            let mtime_ms = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
            Some(ThumbSource { path, mtime_ms })
        });
        ideas.push(IdeaSummary { id, dir, status, first_line, thumb });
    }
    ideas.sort_by(|a, b| b.id.cmp(&a.id));
    Ok(ideas)
}

/// The PNG at `path` scaled down to fit `fit` (never up), as RGBA: `([width, height], bytes)`.
pub fn thumbnail(path: &Path, fit: [u32; 2]) -> Result<([u32; 2], Vec<u8>), IdeaError> {
    let size = std::fs::metadata(path).map_err(io)?.len();
    if size > THUMB_SOURCE_MAX_BYTES {
        return Err(IdeaError::Image(format!("the picture is {size} bytes, too large for a thumbnail")));
    }
    let bytes = std::fs::read(path).map_err(io)?;
    let picture = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png).map_err(|e| IdeaError::Image(e.to_string()))?;
    let picture = if picture.width() > fit[0] || picture.height() > fit[1] { picture.thumbnail(fit[0], fit[1]) } else { picture };
    let rgba = picture.to_rgba8();
    Ok(([rgba.width(), rgba.height()], rgba.into_raw()))
}

#[cfg(test)]
#[path = "../../../../tests/crates/dawsu-test-helper/unit/ideas/store/tests.rs"]
mod tests;

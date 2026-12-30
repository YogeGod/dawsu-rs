//! Private per-computer notes. A single bounded file, never a project store.
//! Keep raw text out of Debug, errors, history, and recovery.
use crate::Application;
use dawsu_foundation::{
    path::plain_os_path,
    safe_write::{self, BackupPolicy, WriteOutcome},
};
use dawsu_hitsounding::feedback_targets::Anchor;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_COMMENTS: usize = 512;
pub const MAX_PASTE: usize = 64 * 1024;
const INVALID: &str = "Unreadable or newer notes. The original is untouched. Restore the file and retry.";
const CONFLICT: &str = "Local notes changed elsewhere. Reload before editing.";
const IO: &str = "Could not access local notes. Check disk space and permissions, then retry.";

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(deny_unknown_fields)]
pub struct CopyKey {
    pub path: PathBuf,
    pub project: Option<String>,
}
impl CopyKey {
    pub fn open_path(&self, diff: &str) -> PathBuf {
        if self.project.is_some() { self.path.clone() } else { self.path.join(diff) }
    }
}
impl Application {
    pub fn local_notes_path(&self) -> PathBuf {
        self.shell.data_root.join("local-notes").join("notes.json")
    }
    pub fn notes_copy(&self) -> Option<CopyKey> {
        let doc = self.document()?;
        let path = plain_os_path(self.project_file().unwrap_or(doc.path.parent()?));
        #[cfg(windows)]
        let path = PathBuf::from(path.to_str()?.to_lowercase());
        Some(CopyKey { path, project: self.project_id().map(str::to_owned) })
    }
}
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub diff: String,
    pub anchor: Anchor,
    pub lane: String,
    pub label: String,
    pub volume: i32,
    pub audio: Option<String>,
}
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Decision {
    Open,
    Fixed,
    Intentional,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Row {
    pub stamp: Option<(u32, Vec<u32>)>,
    pub target: Option<Target>,
    pub decision: Decision,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Comment {
    pub text: String,
    pub rows: Vec<Row>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reminder {
    pub text: String,
    pub hit: Target,
    pub song: String,
    pub duration_ms: u32,
    pub peaks: Vec<u8>,
}
impl Application {
    /// Keep a small overview of the song at pin time, never an audio file.
    pub fn pin_note(&self, text: String, hit: Target) -> Reminder {
        let bins = &self.playback.waveform;
        let width = bins.len().min(512);
        let peaks = (0..width).map(|i| (bins[i * bins.len() / width].peak.clamp(0., 1.) * 255.).round() as u8).collect();
        let song = self.document().map(|d| d.map_title()).unwrap_or_default();
        Reminder { text, hit, song, duration_ms: self.duration_ms().round() as u32, peaks }
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Notes {
    pub key: CopyKey,
    pub comments: Vec<Comment>,
    pub reminder: Option<Reminder>,
}
impl Notes {
    pub fn add(&mut self, text: &str) -> Result<(), &'static str> {
        if text.trim().is_empty() || text.len() > MAX_PASTE {
            return Err("Paste between 1 and 65,536 bytes of text.");
        }
        let groups = dawsu_editor::modding::parse(text);
        let count = self.comments.iter().map(|g| g.rows.len()).sum::<usize>() + groups.iter().map(|g| g.stamps.len().max(1)).sum::<usize>();
        if count > MAX_COMMENTS {
            return Err("Up to 512 comments and timestamps per copy. Clear some first.");
        }
        for group in groups {
            let mut rows: Vec<_> = group.stamps.into_iter().map(|stamp| Row { stamp: Some(stamp), target: None, decision: Decision::Open }).collect();
            if rows.is_empty() {
                rows.push(Row { stamp: None, target: None, decision: Decision::Open });
            }
            self.comments.push(Comment { text: group.text, rows });
        }
        Ok(())
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Book {
    version: u32,
    pub copies: Vec<Notes>,
    #[serde(skip)]
    original: Option<Vec<u8>>,
}
impl Default for Book {
    fn default() -> Self {
        Self { version: 1, copies: vec![], original: None }
    }
}
fn valid_target(t: &Target) -> bool {
    let mut parts = Path::new(&t.diff).components();
    matches!(parts.next(), Some(std::path::Component::Normal(_)))
        && parts.next().is_none()
        && t.diff.to_ascii_lowercase().ends_with(".osu")
        && !t.lane.is_empty()
}
impl Book {
    /// Only an explicit choice can move private records. Never combine copies.
    pub fn relink(&mut self, from: &CopyKey, to: CopyKey) -> Result<(), &'static str> {
        if self.copies.iter().any(|c| c.key == to && (!c.comments.is_empty() || c.reminder.is_some())) {
            return Err("This copy already has notes. Clear them before moving another copy here.");
        }
        self.copies.retain(|c| c.key != to);
        let source = self.copies.iter_mut().find(|c| &c.key == from).ok_or("The original notes are missing.")?;
        source.key = to;
        Ok(())
    }

    pub fn notes(&mut self, key: CopyKey) -> &mut Notes {
        let i = self.copies.iter().position(|c| c.key == key).unwrap_or_else(|| {
            self.copies.push(Notes { key, comments: Vec::new(), reminder: None });
            self.copies.len() - 1
        });
        &mut self.copies[i]
    }
    fn valid(&self) -> bool {
        self.version == 1
            && self.copies.len() <= 128
            && self.copies.iter().enumerate().all(|(i, c)| {
                c.key.path.is_absolute()
                    && !self.copies[..i].iter().any(|other| other.key == c.key)
                    && (c.key.project.is_none() || crate::project_file::is_project_file(&c.key.path))
                    && c.reminder.as_ref().is_none_or(|r| !r.text.trim().is_empty() && r.text.len() <= 4096 && r.peaks.len() <= 512 && valid_target(&r.hit))
                    && c.comments.iter().map(|g| g.rows.len()).sum::<usize>() <= MAX_COMMENTS
                    && c.comments.iter().all(|g| {
                        g.text.len() <= MAX_PASTE
                            && !g.rows.is_empty()
                            && g.rows.iter().all(|r| {
                                r.target.as_ref().is_none_or(valid_target)
                                    && (r.decision != Decision::Fixed || r.target.as_ref().is_some_and(|t| t.audio.is_some()))
                            })
                    })
            })
    }
    pub fn load(path: &Path) -> Result<Self, &'static str> {
        let file = match fs::File::open(path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(_) => return Err(IO),
        };
        let mut bytes = Vec::new();
        file.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes).map_err(|_| IO)?;
        if bytes.len() > MAX_BYTES {
            return Err(INVALID);
        }
        let mut book: Self = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
        if !book.valid() {
            return Err(INVALID);
        }
        book.original = Some(bytes);
        Ok(book)
    }
    pub fn save(&mut self, path: &Path) -> Result<(), &'static str> {
        self.copies.retain(|c| !c.comments.is_empty() || c.reminder.is_some());
        if !self.valid() {
            return Err("Check note length, target and copy count (128 maximum).");
        }
        let bytes = serde_json::to_vec(self).map_err(|_| IO)?;
        if bytes.len() > MAX_BYTES {
            return Err("Local notes are full (4 MiB). Clear some first.");
        }
        let dir = path.parent().ok_or(IO)?;
        fs::create_dir_all(dir).map_err(|_| IO)?;
        if let Some(before) = &self.original {
            if !matches!(safe_write::replace(path, before, &bytes, &BackupPolicy::new(dir.join("temporary"), 0)).map_err(|_| IO)?, WriteOutcome::Saved { .. }) {
                return Err(CONFLICT);
            }
        } else {
            safe_write::create(path, &bytes).map_err(|_| IO)?;
        }
        self.original = Some(bytes);
        Ok(())
    }
}

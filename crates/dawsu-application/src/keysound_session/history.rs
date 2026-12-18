//! Bounded Undo/Redo history and per-session instrument tracking for Keysounding.

use dawsu_audio_instruments::SampleInstrument;
use dawsu_keysounding::model::KeysoundDocument;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;

pub(crate) const MAX_KEYSOUND_UNDO: usize = 100;

/// Bounded Undo/Redo, revision counter, dirty guard, and active-track scope for Keysounding.
pub struct KeysoundUndoHistory {
    undo_stack: VecDeque<KeysoundDocument>,
    redo_stack: Vec<KeysoundDocument>,
    pub revision: u64,
    /// Monotonic edit cursor relative to the last save/load (`Some(0)` means clean).
    saved_cursor: Option<i64>,
    cursor: i64,
    pub dirty: bool,
    pub active_track_id: Option<u64>,
    pub project_path: Option<PathBuf>,
    /// Exact bytes last loaded from or written to `project_path` (for optimistic-concurrency save).
    pub saved_bytes: Option<Vec<u8>>,
    /// Per-track loaded VST3 instance IDs (`track_id -> vst3 instance_id`).
    pub track_instances: BTreeMap<u64, String>,
    /// Cached parsed `.sfz` / `.sf2` instruments so Piano Roll previews and bounces don't re-parse.
    pub soundfont_cache: HashMap<PathBuf, Arc<SampleInstrument>>,
}

impl Default for KeysoundUndoHistory {
    fn default() -> Self {
        Self {
            undo_stack: VecDeque::new(),
            redo_stack: Vec::new(),
            revision: 0,
            saved_cursor: Some(0),
            cursor: 0,
            dirty: false,
            active_track_id: None,
            project_path: None,
            saved_bytes: None,
            track_instances: BTreeMap::new(),
            soundfont_cache: HashMap::new(),
        }
    }
}

impl KeysoundUndoHistory {
    pub(super) fn for_loaded(project_path: PathBuf, saved_bytes: Vec<u8>, active_track_id: Option<u64>) -> Self {
        Self { project_path: Some(project_path), saved_bytes: Some(saved_bytes), active_track_id, ..Self::default() }
    }

    pub fn record(&mut self, before: KeysoundDocument) {
        if let Some(saved) = self.saved_cursor
            && saved > self.cursor
        {
            // Redo branch containing the saved state is being discarded.
            self.saved_cursor = None;
        }
        if self.undo_stack.len() >= MAX_KEYSOUND_UNDO {
            self.undo_stack.pop_front();
        }
        self.undo_stack.push_back(before);
        self.redo_stack.clear();
        self.cursor += 1;
        self.revision = self.revision.saturating_add(1);
        self.dirty = self.saved_cursor != Some(self.cursor);
    }

    pub fn undo(&mut self, current: &mut KeysoundDocument) -> bool {
        let Some(prev) = self.undo_stack.pop_back() else {
            return false;
        };
        let now = std::mem::replace(current, prev);
        self.redo_stack.push(now);
        self.cursor -= 1;
        self.revision = self.revision.saturating_add(1);
        self.dirty = self.saved_cursor != Some(self.cursor);
        true
    }

    pub fn redo(&mut self, current: &mut KeysoundDocument) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        let now = std::mem::replace(current, next);
        self.undo_stack.push_back(now);
        self.cursor += 1;
        self.revision = self.revision.saturating_add(1);
        self.dirty = self.saved_cursor != Some(self.cursor);
        true
    }

    pub fn mark_saved(&mut self, path: PathBuf, bytes: Vec<u8>) {
        self.project_path = Some(path);
        self.saved_bytes = Some(bytes);
        self.saved_cursor = Some(self.cursor);
        self.dirty = false;
        self.revision = self.revision.saturating_add(1);
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }
}

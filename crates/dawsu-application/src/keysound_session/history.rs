//! Bounded Undo/Redo history and per-session instrument tracking for Keysounding.

use crate::async_jobs::vst3_remember::is_vst3_path;
use dawsu_audio_instruments::SampleInstrument;
use dawsu_audio_instruments::scanner::uids_equivalent;
use dawsu_keysounding::model::KeysoundDocument;
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub(crate) const MAX_KEYSOUND_UNDO: usize = 100;

/// The keysounds before or after one Undo step.
struct Step {
    document: KeysoundDocument,
    /// All tracks were replaced, so the plug-ins start again.
    whole: bool,
    /// A plug-in was loaded on this track, also when it is the same one that starts anew.
    loaded: Option<u64>,
}

/// The file and the ID of the plug-in on a track.
fn plug_in(document: &KeysoundDocument, track: u64) -> Option<(&Path, Option<&str>)> {
    let instrument = &document.tracks.iter().find(|t| t.id == track)?.instrument;
    let path = instrument.soundfont_path.as_deref().filter(|path| is_vst3_path(path))?;
    Some((Path::new(path), instrument.vst3_plugin_uid.as_deref()))
}

/// A step from before a scan has only the file name of a plug-in that the scan found.
fn is_same_plug_in(a: Option<(&Path, Option<&str>)>, b: Option<(&Path, Option<&str>)>) -> bool {
    match (a, b) {
        (Some((_, Some(a))), Some((_, Some(b)))) => uids_equivalent(a, b),
        (Some((a, None)), Some((b, None))) => a.file_name() == b.file_name(),
        (a, b) => a.is_none() && b.is_none(),
    }
}

/// Bounded Undo/Redo, revision counter, dirty guard, and active-track scope for Keysounding.
pub struct KeysoundUndoHistory {
    undo_stack: VecDeque<Step>,
    redo_stack: Vec<Step>,
    pub revision: u64,
    /// Goes up with every edit of the mapper, and not when a plug-in has loaded.
    pub(crate) edits: u64,
    /// Monotonic edit cursor relative to the last save/load (`Some(0)` means clean).
    saved_cursor: Option<i64>,
    pub(crate) cursor: i64,
    pub dirty: bool,
    pub active_track_id: Option<u64>,
    pub project_path: Option<PathBuf>,
    /// Exact bytes last loaded from or written to `project_path` (for optimistic-concurrency save).
    pub saved_bytes: Option<Vec<u8>>,
    /// A Save could not write them with the difficulty.
    pub(crate) save_refused: bool,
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
            edits: 0,
            saved_cursor: Some(0),
            cursor: 0,
            dirty: false,
            active_track_id: None,
            project_path: None,
            saved_bytes: None,
            save_refused: false,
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
        self.push(Step { document: before, whole: false, loaded: None });
    }

    /// As [`Self::record`], for a step that replaced all tracks.
    pub(super) fn record_replace(&mut self, before: KeysoundDocument) {
        self.push(Step { document: before, whole: true, loaded: None });
    }

    /// As [`Self::record`], for a plug-in that has loaded on `track`.
    pub(crate) fn record_loaded(&mut self, before: KeysoundDocument, track: u64) {
        let edits = self.edits;
        self.push(Step { document: before, whole: false, loaded: Some(track) });
        self.edits = edits;
    }

    fn push(&mut self, step: Step) {
        if let Some(saved) = self.saved_cursor
            && saved > self.cursor
        {
            // Redo branch containing the saved state is being discarded.
            self.saved_cursor = None;
        }
        if self.undo_stack.len() >= MAX_KEYSOUND_UNDO {
            self.undo_stack.pop_front();
        }
        self.undo_stack.push_back(step);
        self.redo_stack.clear();
        self.cursor += 1;
        self.edits += 1;
        self.revision = self.revision.saturating_add(1);
        self.dirty = self.saved_cursor != Some(self.cursor);
    }

    pub fn undo(&mut self, current: &mut KeysoundDocument) -> bool {
        let Some(prev) = self.undo_stack.pop_back() else {
            return false;
        };
        let now = std::mem::replace(current, prev.document);
        self.redo_stack.push(Step { document: now, ..prev });
        self.cursor -= 1;
        self.edits += 1;
        self.revision = self.revision.saturating_add(1);
        self.dirty = self.saved_cursor != Some(self.cursor);
        true
    }

    pub fn redo(&mut self, current: &mut KeysoundDocument) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        let now = std::mem::replace(current, next.document);
        self.undo_stack.push_back(Step { document: now, ..next });
        self.cursor += 1;
        self.edits += 1;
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

    /// A step can lead back to the saved keysounds, but with another sound than the file has.
    pub(super) fn has_other_sound(&mut self) {
        if !self.dirty {
            self.saved_cursor = None;
            self.dirty = true;
        }
    }

    fn next_step(&self, undo: bool) -> Option<&Step> {
        if undo { self.undo_stack.back() } else { self.redo_stack.last() }
    }

    /// Whether the next Undo (or Redo) replaces all tracks.
    pub(super) fn next_is_whole(&self, undo: bool) -> bool {
        self.next_step(undo).is_some_and(|step| step.whole)
    }

    /// The tracks whose plug-in the next Undo (or Redo) of the open keysounds changes, starts or stops.
    pub(super) fn next_plug_ins(&self, undo: bool, open: &KeysoundDocument) -> BTreeSet<u64> {
        let Some(step) = self.next_step(undo) else { return BTreeSet::new() };
        let tracks = open.tracks.iter().chain(&step.document.tracks).map(|track| track.id);
        tracks.filter(|id| step.loaded == Some(*id) || !is_same_plug_in(plug_in(open, *id), plug_in(&step.document, *id))).collect()
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }
}

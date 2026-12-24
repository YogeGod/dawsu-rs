//! The question about a write to a map folder that was cut off. What is certain is sorted out by the
//! look itself ([`settle::look`]). It runs when a map opens, before a write, and after a write that was
//! refused, always on a worker. Files change only after a click.

use crate::export::transaction::{
    put_back::{self, Restored},
    settle::{self, Clear, CutOff, Look},
};
use crate::original_snapshot::INTERRUPTED;
use crate::practice::same_normalized_path;
use crate::{Application, JobResult};
use std::path::{Path, PathBuf};
use std::sync::mpsc;

#[derive(Default)]
pub(crate) struct CutOffState {
    card: Option<CutOff>,
    /// The folder to look at once nothing else runs.
    look_at: Option<PathBuf>,
}

pub(crate) enum CutOffJob {
    Looked(Result<Look, String>),
    PutBack(PathBuf, Result<Restored, String>),
    Kept(PathBuf, Result<Vec<(String, PathBuf)>, String>),
}

impl Application {
    /// The question, while it waits for an answer. It takes the place of the refusal that led to it.
    /// Any other message comes first.
    pub fn cut_off(&self) -> Option<&CutOff> {
        self.doc_session.cut_off.card.as_ref().filter(|_| self.shell.error.as_deref().is_none_or(is_refusal))
    }

    /// Answers later: the block stays, and the next write that is refused asks again.
    pub fn dismiss_cut_off(&mut self) {
        self.doc_session.cut_off.card = None;
        self.drop_refusal();
        self.bump_view_revision();
    }

    pub fn put_back_cut_off(&mut self) {
        let Some(card) = self.take_cut_off() else { return };
        let (data, backups) = (self.shell.data_root.clone(), self.backups_folder());
        self.shell.status = "Putting the old files back…".into();
        self.start_cut_off(move || CutOffJob::PutBack(card.folder.clone(), put_back::put_back(&data, &card, &backups)));
    }

    pub fn keep_cut_off(&mut self) {
        let Some(card) = self.take_cut_off() else { return };
        let data = self.shell.data_root.clone();
        self.start_cut_off(move || CutOffJob::Kept(card.folder.clone(), put_back::keep(&data, &card)));
    }

    pub fn can_answer_cut_off(&self) -> bool {
        !self.is_mapset_busy() && !self.is_stroke_open()
    }

    fn take_cut_off(&mut self) -> Option<CutOff> {
        if !self.can_answer_cut_off() {
            return None;
        }
        self.drop_refusal();
        self.doc_session.cut_off.card.take()
    }

    fn drop_refusal(&mut self) {
        if self.shell.error.as_deref().is_some_and(is_refusal) {
            self.shell.error = None;
        }
    }

    fn start_cut_off(&mut self, work: impl FnOnce() -> CutOffJob + Send + 'static) {
        let (send, receive) = mpsc::channel();
        self.jobs.jobs = Some(receive);
        self.jobs.busy = true;
        self.bump_view_revision();
        std::thread::spawn(move || {
            let _ = send.send(JobResult::CutOff(Box::new(work())));
        });
    }

    /// The map is open. What the look at its folder found is said last.
    pub(super) fn cut_off_on_open(&mut self, look: Result<Look, String>) {
        self.doc_session.cut_off = CutOffState::default();
        match look {
            Ok(Look::Nothing | Look::Cleared(None)) => {}
            Ok(Look::Cleared(Some(text))) => self.shell.status = text,
            Ok(Look::Ask(card)) => self.doc_session.cut_off.card = Some(*card),
            Err(error) => self.shell.warnings.push(error),
        }
    }

    /// The folder of the open difficulty.
    pub(crate) fn open_folder(&self) -> Option<PathBuf> {
        self.doc_session.document.as_ref()?.path.parent().map(Path::to_path_buf)
    }

    /// A write to `folder` stopped with `error`. When a cut-off write is why, or this one left its
    /// files half written, the look says what can be done.
    pub(crate) fn look_after_refusal(&mut self, error: &str, folder: Option<PathBuf>) {
        if error.contains(INTERRUPTED) || error.contains("Recovery required: ") {
            self.doc_session.cut_off.look_at = folder;
            self.poll_cut_off();
        }
    }

    pub(crate) fn poll_cut_off(&mut self) {
        if self.doc_session.cut_off.look_at.is_none() || self.is_mapset_busy() {
            return;
        }
        let Some(folder) = self.doc_session.cut_off.look_at.take() else { return };
        let data = self.shell.data_root.clone();
        self.start_cut_off(move || CutOffJob::Looked(settle::look(&data, &folder, Clear::Refused)));
    }

    pub(super) fn finish_cut_off(&mut self, job: CutOffJob) {
        match job {
            CutOffJob::Looked(Ok(Look::Ask(card))) => self.doc_session.cut_off.card = Some(*card),
            CutOffJob::Looked(Ok(Look::Nothing)) => self.doc_session.cut_off.card = None,
            CutOffJob::Looked(Ok(Look::Cleared(text))) => {
                self.doc_session.cut_off.card = None;
                self.drop_refusal();
                if let Some(text) = text {
                    self.shell.status = text;
                }
                self.check_exports_again();
            }
            CutOffJob::Looked(Err(error)) => {
                // It says more than the refusal: which file could not be read.
                self.drop_refusal();
                self.shell.error = self.shell.error.take().or(Some(error));
            }
            CutOffJob::PutBack(folder, Ok(restored)) => self.old_files_are_back(&folder, &restored),
            CutOffJob::Kept(_, Ok(sounds)) => {
                self.shell.status = "The files stay as they are.".into();
                match older_sounds(&sounds) {
                    Some(text) => self.shell.error = Some(text),
                    None => self.shell.status.push_str(" You can save and export again."),
                }
                self.check_exports_again();
            }
            CutOffJob::PutBack(folder, Err(error)) | CutOffJob::Kept(folder, Err(error)) => {
                self.shell.error = Some(error);
                // The card comes back with the files as they are now.
                self.doc_session.cut_off.look_at = Some(folder);
            }
        }
        self.bump_view_revision();
    }

    fn old_files_are_back(&mut self, folder: &Path, restored: &Restored) {
        let note = if restored.was_revert { "The old files are back." } else { "The old files are back. Save or export again to finish." };
        self.shell.status = note.into();
        self.check_exports_again();
        if !self.open_folder().is_some_and(|open| same_normalized_path(&open, folder)) {
            return;
        }
        let open = self.doc_session.document.as_ref().map(|document| document.path.clone());
        if let Some((path, copy)) = restored.gone.iter().find(|(path, _)| open.as_ref().is_some_and(|open| same_normalized_path(open, path))) {
            self.open_difficulty_is_gone(path, copy.as_deref());
        } else if !self.has_unsaved_edits() {
            self.start_reload_from_disk(note, false);
        } else if let Some(document) = &self.doc_session.document {
            self.doc_session.external_osu_changed |= restored.files.iter().any(|file| same_normalized_path(file, &document.path));
        }
    }

    /// The write that was cut off had made the open difficulty. The window goes back to Start, but
    /// never with unsaved edits.
    fn open_difficulty_is_gone(&mut self, path: &Path, copy: Option<&Path>) {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let copy = copy.map(dawsu_foundation::display_path);
        let mut text = format!("The old files are back. {name} was made by the write that was cut off, so it is not in the map folder any more.");
        self.place_take_before_leaving();
        if self.has_unsaved_map() || self.take_waits() {
            text.push_str(" It stays open here because it has unsaved edits.");
            if let Some(copy) = copy {
                text.push_str(&format!(" To save them, first copy {copy} into the map folder as {name}."));
            }
        } else {
            self.close_without_waiting(false);
            self.doc_session.document_generation += 1;
            if let Some(copy) = copy {
                text.push_str(&format!(" A copy is at {copy}."));
            }
        }
        self.shell.error = Some(text);
    }

    /// The Export windows check anew instead of showing a refusal that is over.
    fn check_exports_again(&mut self) {
        self.save_export.export.drop_error(is_refusal);
        self.check_to_osu_again();
    }
}

/// After Keep, when the write had replaced sounds: hits that were saved before can miss the old ones.
fn older_sounds(sounds: &[(String, PathBuf)]) -> Option<String> {
    let folder = dawsu_foundation::display_path(sounds.first()?.1.parent()?);
    let named = sounds.iter().map(|(name, copy)| format!("{name} (older copy: {})", copy.file_name().unwrap_or_default().to_string_lossy()));
    let named = named.collect::<Vec<_>>().join(", ");
    Some(format!("The files stay as they are. New: {named}. If Save pauses because your saved hits need the old sound, its older copy is in {folder}."))
}

fn is_refusal(error: &str) -> bool {
    error.starts_with(INTERRUPTED)
}

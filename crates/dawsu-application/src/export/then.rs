//! After an Export into the mapset the open difficulty is saved by itself, as Ctrl+S does, and one
//! message tells about both. The Export window starts this and can close meanwhile. In a project the
//! Save ends with the project file.

use super::unsaved_source::ExportedFrom;
use crate::Application;

/// One run, moved on by [`Application::poll_then`] until its message.
pub(crate) struct Then {
    from: ExportedFrom,
    step: Step,
    /// The error that was there before the Save. It is not about this Save, and stays.
    older_error: Option<String>,
}

enum Step {
    Writing,
    /// The write is good, and this is its message. The Save waits for the clean-up after it.
    Written(String),
    /// The Save runs, or its summary waits for the mapper.
    Saving(String),
}

impl Application {
    /// Writes the preview with this id, and then saves the open difficulty. A hitsound-only folder
    /// leaves the mapset alone, so nothing follows it.
    pub fn run_export_and_save(&mut self, preview_id: u64) -> Result<u64, String> {
        let write = self.run_export(preview_id)?;
        self.save_export.then = self.save_export.export.direct_from.clone().map(|from| Then { from, step: Step::Writing, older_error: None });
        Ok(write)
    }

    /// An Export into the mapset runs, or the Save after it. False while the Save summary waits.
    pub fn saves_after_export(&self) -> bool {
        self.save_export.then.is_some() && !self.save_review_pending()
    }

    /// The write is good. Its message waits for the Save, when there is something to save.
    pub(crate) fn exported(&mut self, message: String) {
        let saves = self.is_dirty() && self.saves_what_was_exported();
        match &mut self.save_export.then {
            Some(then) if saves => {
                then.step = Step::Written(message);
                self.shell.status = format!("Saving [{}]…", self.version_name());
            }
            _ => {
                self.save_export.then = None;
                self.record_output_save(message);
            }
        }
    }

    pub(crate) fn poll_then(&mut self) {
        let Some(Then { from, step: Step::Written(message), .. }) = &self.save_export.then else { return self.settle_then() };
        if self.is_busy() || self.exports_after_save() || self.is_stroke_open() || self.has_pending_open() {
            return;
        }
        let (message, goes_on) = (message.clone(), self.is_exported(from));
        if let Some(then) = &mut self.save_export.then {
            (then.step, then.older_error) = (Step::Saving(message), self.shell.error.take());
        }
        if goes_on {
            self.save_exported();
        }
        self.settle_then();
    }

    /// The Save went through: the whole message, from what the Save itself says.
    pub(crate) fn told_after_export(&mut self, saved: String) -> String {
        let Some(Then { step, older_error, .. }) = self.save_export.then.take() else { return saved };
        self.add_error(older_error);
        match step {
            Step::Written(message) | Step::Saving(message) => format!("{message} {saved}"),
            Step::Writing => saved,
        }
    }

    /// Something the clean-up did. While the Save after an Export is still to come, its message says
    /// it too; else the status line does.
    pub(crate) fn note_cleanup(&mut self, note: &str) {
        let message = match &mut self.save_export.then {
            Some(Then { step: Step::Written(message) | Step::Saving(message), .. }) => message,
            _ => &mut self.shell.status,
        };
        *message = crate::sweep::with_note(message, note);
    }

    /// Whether the message of an Export waits for its Save.
    pub(crate) fn tells_after_save(&self) -> bool {
        matches!(&self.save_export.then, Some(Then { step: Step::Written(_) | Step::Saving(_), .. }))
    }

    fn add_error(&mut self, older: Option<String>) {
        let both = [older, self.shell.error.take()].into_iter().flatten().collect::<Vec<_>>();
        self.shell.error = (!both.is_empty()).then(|| both.join("\n"));
    }

    /// Ends a run whose Save is over without a message of its own: there were only keysounds, or it
    /// did not go through. The Export stays, and its message can offer the Save again.
    pub(crate) fn settle_then(&mut self) {
        if self.jobs.busy || self.save_review_pending() || self.doc_session.project_save.is_some() {
            return;
        }
        let Some(Then { from, step: Step::Saving(message), .. }) = &self.save_export.then else { return };
        let (message, name) = (message.clone(), self.version_name());
        let (unwritten, same_map) = (self.is_exported(from), self.is_same_open(from));
        let older_error = self.save_export.then.take().and_then(|then| then.older_error);
        let text = match self.shell.error.take() {
            None if same_map && !self.is_dirty() => format!("{message} Saved [{name}]."),
            Some(error) if unwritten && self.is_dirty() => format!("{message} [{name}] is not saved: {error}"),
            // The difficulty is written, and something after it went wrong.
            Some(error) => {
                self.shell.error = Some(format!("{message}\n{error}"));
                message
            }
            None if unwritten => format!("{message} [{name}] is not saved: you cancelled the Save."),
            None if same_map => format!("{message} [{name}] has newer edits that are not saved."),
            None => message,
        };
        // An older error covers the message, so the refusal stands beside it.
        if older_error.is_some() && unwritten && self.is_dirty() {
            self.shell.error = Some(text.clone());
        }
        self.add_error(older_error);
        self.record_output_save(text);
    }

    /// The open difficulty is still what the Export before this Save wrote to the others.
    pub(crate) fn saves_what_was_exported(&self) -> bool {
        self.save_export.then.as_ref().is_some_and(|then| self.is_exported(&then.from))
    }

    fn is_exported(&self, from: &ExportedFrom) -> bool {
        self.exported_from(from.write_id).as_ref() == Some(from)
    }
}

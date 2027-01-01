//! Also export to my difficulties (owner, 2026-12-22): a Save by hand runs the last Export of this
//! map too. The check runs beside the editor on what was saved, so drawing goes on. The write holds
//! the map like any other write, and one message tells about both.

use super::actions::failed_check;
use super::check::Worker;
use super::slot::Previewed;
use super::{ExportChoices, ExportOptions, ExportWriteMode, OwnChoices};
use crate::output::{Exported, Source, difficulties};
use crate::save_job::ThenExport;
use crate::{Application, BeatmapSaveOutcome};
use dawsu_hitsounding::Hitsounds;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::mpsc;

/// A finished Save, for its message and for what follows it.
pub(crate) struct SavedMap {
    pub(crate) path: PathBuf,
    pub(crate) version: u64,
    /// The file changed, in this Save or in one whose message never came.
    pub(crate) wrote: bool,
    /// Edits made since are still open.
    pub(crate) newer_edits: bool,
    /// What the message says after "Saved".
    pub(crate) notes: Vec<String>,
}

/// One run, moved on by [`Application::poll_export_on_save`].
pub(crate) struct OnSave {
    saved: SavedMap,
    options: ExportOptions,
    step: Step,
    /// The map asked for meanwhile. It holds `busy` until it opens, as an open does.
    open_next: Option<PathBuf>,
}

enum Step {
    Checking(Worker),
    /// Waits for another job to end before it writes.
    Checked(Box<Result<Previewed, String>>),
    /// `JobResult::Output` ends it.
    Writing(Exported),
    /// Done. The map asked for meanwhile waits for the clean-up after the write.
    Opening(PathBuf),
}

impl Application {
    /// The "Also export to my difficulties" switch in the Save menu, kept with the map.
    pub fn export_on_save(&self) -> bool {
        self.doc_session.document.as_ref().and_then(|document| document.export_choices()).is_some_and(ExportChoices::runs_on_save)
    }

    /// Kept at once, also without a Save after it.
    pub fn set_export_on_save(&mut self, on: bool) {
        if self.is_busy() {
            return;
        }
        let Some(document) = self.doc_session.document.as_mut() else { return };
        document.export_choices.get_or_insert_default().set_runs_on_save(on);
        if let Err(error) = self.save_session() {
            self.shell.error = Some(error);
        }
        self.bump_view_revision();
    }

    /// The difficulties a Save also writes, or why it cannot. The menu and the run both ask here. The
    /// list is empty when only the new hitsound difficulty is switched on.
    pub fn export_on_save_targets(&self) -> Result<Vec<PathBuf>, &'static str> {
        let document = self.doc_session.document.as_ref().ok_or("Open a difficulty first.")?;
        if crate::osu_link::is_lazer_external_edit_path(&document.path) {
            return Err("Not for a map opened from osu!lazer.");
        }
        let choices = document.export_choices().cloned().unwrap_or_default();
        if choices.write_mode == ExportWriteMode::HitsoundOnly {
            return Err("The last Export went to a folder. Export once to My difficulties first.");
        }
        if choices.switches.clears_timed_samples() {
            return Err("It would take away timed samples in your other difficulties. Turn on Keep hits without a match in Export.");
        }
        let others = self.export_targets();
        let alone = others.is_empty();
        let options = choices.options(others);
        match (options.targets.is_empty() && !choices.base, alone) {
            // The curve scales the volumes on disk, so a second Export lowers them again. The new
            // hitsound difficulty is made anew each time.
            (false, _) if self.export_envelopes(&options).scale(&options) => {
                Err("The Shared Base volume curve would make hits quieter at every Save. Clear the curve in Shared Base first.")
            }
            (false, _) => Ok(options.targets),
            (true, true) => Err("This mapset has no other difficulty."),
            (true, false) => Err("All other difficulties are switched off in Export."),
        }
    }

    /// Whether that Save also writes the new hitsound difficulty.
    pub fn export_on_save_makes_base(&self) -> bool {
        self.doc_session.document.as_ref().and_then(|document| document.export_choices()).is_some_and(|choices| choices.base)
    }

    /// Exports `drawn`, the hits a Save just wrote, also when newer edits are open. The message and
    /// everything else that follows a Save wait for it.
    pub(crate) fn start_export_on_save(&mut self, targets: Vec<PathBuf>, drawn: Hitsounds, saved: SavedMap) {
        // This message tells about the Save and the export.
        self.told_after_export(String::new());
        let Some(document) = self.doc_session.document.as_ref() else { return };
        let options = document.export_choices().cloned().unwrap_or_default().options(targets);
        let own = OwnChoices { skip_unknown: true, ..OwnChoices::default() };
        // As the Save wrote it, like `drawn`.
        let options = document.silent_hitnormals.export(ExportOptions { own, ..options });
        let source = Source { hits: drawn, version: saved.version, ..Source::from_document(document) };
        self.shell.status = format!("Saved [{}]. Exporting to your other difficulties…", self.version_name());
        let step = Step::Checking(self.export_check(source, &options).after_save().start());
        self.save_export.on_save = Some(OnSave { saved, options, step, open_next: None });
        // A project first writes its file, and then opens it.
        if self.doc_session.project_file.is_none()
            && let Some(path) = self.shell.pending_open.take()
        {
            self.open_after_export(path);
        }
        self.bump_view_revision();
    }

    /// Opens `path` once the running export is done. False when none runs, or when another job
    /// holds the map.
    pub(crate) fn open_after_export(&mut self, path: PathBuf) -> bool {
        // A project first writes its file, and then opens it.
        if self.doc_session.project_file.is_some() && self.exports_after_save() {
            self.shell.pending_open = Some(path);
            self.bump_view_revision();
            return true;
        }
        let Some(run) = self.save_export.on_save.as_mut() else { return false };
        if let Step::Opening(next) = &mut run.step {
            // Nothing opens yet, so the last map asked for is the one.
            *next = path;
            return true;
        }
        if self.jobs.busy && run.open_next.is_none() && !matches!(run.step, Step::Writing(_)) {
            return false;
        }
        run.open_next = Some(path);
        self.jobs.busy = true;
        self.bump_view_revision();
        true
    }

    /// A new Save starts the export again, from what it saves. The answer is for `ThenExport`.
    pub(crate) fn drop_export_on_save(&mut self) -> Option<bool> {
        let run = self.save_export.on_save.take()?;
        if let Step::Checking(worker) = run.step {
            self.save_export.export.end(worker);
        }
        Some(run.saved.wrote)
    }

    /// `text` for a Save that did not go through. The export it stopped does not start again, so the
    /// message says that, and the clean-up that waited for it runs now.
    pub(crate) fn save_ended(&mut self, then_export: ThenExport, text: &str) -> String {
        if then_export.dropped.is_none() {
            return text.into();
        }
        self.start_sweep(false);
        format!("{text} The Save before it was not exported to your other difficulties.")
    }

    /// The Export after a Save has not finished yet.
    pub fn exports_after_save(&self) -> bool {
        self.save_export.on_save.is_some()
    }

    /// The check has its answer, which the next poll takes.
    #[cfg(test)]
    pub(crate) fn export_on_save_checked(&self) -> bool {
        self.save_export.on_save.as_ref().is_some_and(|run| matches!(&run.step, Step::Checking(worker) if worker.handle.is_finished()))
    }

    pub(crate) fn poll_export_on_save(&mut self) {
        let Some(OnSave { saved, options, mut step, open_next }) = self.save_export.on_save.take() else { return };
        if let Step::Checking(worker) = &step {
            match worker.receive.try_recv() {
                Ok((result, _)) => step = Step::Checked(Box::new(result)),
                Err(mpsc::TryRecvError::Disconnected) => step = Step::Checked(Box::new(Err("The check stopped unexpectedly.".into()))),
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        // A write holds `busy`, which would drop the pointer events of an open drag.
        let free = !self.jobs.busy && !self.save_export.export.cleaning_up() && !self.is_stroke_open();
        match step {
            // While it checks, only the map asked for meanwhile holds `busy`.
            Step::Checked(result) if free || open_next.is_some() => {
                self.jobs.busy = false;
                match (*result).and_then(|checked| self.write_after_save(checked, &options)) {
                    Ok((exported, true)) => self.save_export.on_save = Some(OnSave { saved, options, step: Step::Writing(exported), open_next }),
                    Ok((exported, false)) => self.finish_export_on_save(saved, open_next, Ok(exported)),
                    Err(error) => self.finish_export_on_save(saved, open_next, Err(error)),
                }
            }
            Step::Opening(path) if free => self.resume_open(path),
            step => self.save_export.on_save = Some(OnSave { saved, options, step, open_next }),
        }
    }

    /// Starts the write of a finished check. False when every difficulty already is as planned.
    fn write_after_save(&mut self, checked: Previewed, options: &ExportOptions) -> Result<(Exported, bool), String> {
        let (mut plan, copies, held, _, _, stamp, _) = checked;
        if let Some(reason) = failed_check(&plan) {
            return Err(reason);
        }
        crate::default_copies::put_back(&mut plan, &held, &BTreeSet::new());
        let exported = Exported { no_hitsounds: !options.copy.copy_hitsounds, ..Exported::of(&plan, copies.len()) };
        if exported.written == 0 && plan.recorded && plan.mixes.iter().chain(&plan.pending).all(|file| file.is_reused()) {
            return Ok((exported, false));
        }
        let backups = self.backups_folder();
        let commit = self.manifest_commit(&mut plan, options, &backups)?;
        self.write_reviewed(plan, backups, Some((commit, stamp)));
        if exported.written > 0 {
            self.shell.status = format!("Exporting to {}…", difficulties(exported.written));
        }
        Ok((exported, true))
    }

    /// Takes the result of a reviewed write when the export after a Save started it.
    pub(crate) fn wrote_after_save(&mut self, error: Option<String>) {
        match self.save_export.on_save.take() {
            Some(OnSave { saved, step: Step::Writing(exported), open_next, .. }) => {
                self.finish_export_on_save(saved, open_next, error.map_or(Ok(exported), Err));
            }
            other => self.save_export.on_save = other,
        }
    }

    /// The one message for the Save and its Export, then what waited for them.
    fn finish_export_on_save(&mut self, mut saved: SavedMap, open_next: Option<PathBuf>, result: Result<Exported, String>) {
        let name = self.version_name();
        saved.newer_edits |= self.doc_session.document.as_ref().is_some_and(|document| document.composer.history.is_dirty());
        // The map asked for opens only after a clean run: an error stays readable.
        let open_next = open_next.filter(|_| result.is_ok());
        match result {
            Ok(exported) => {
                let text = message(&name, &saved, &exported);
                self.shell.status = text.clone();
                if saved.wrote || exported.written > 0 {
                    self.record_beatmap_save(BeatmapSaveOutcome::Clean(text));
                }
            }
            Err(error) => {
                let text = format!("Saved [{name}]. Export did not finish: {error}");
                self.shell.status = format!("Saved [{name}]. Export did not finish.");
                self.shell.error = Some(text.clone());
                if saved.wrote {
                    self.record_beatmap_save(BeatmapSaveOutcome::Warning(text));
                }
            }
        }
        // The files dawsu! made that nothing plays now leave the mapset, in a job.
        self.start_sweep(false);
        if let Some(path) = open_next {
            self.save_export.on_save = Some(OnSave { saved, options: ExportOptions::default(), step: Step::Opening(path), open_next: None });
        } else if !saved.newer_edits {
            // Live Sync saves newer edits by itself, and osu! loads the difficulty after that.
            self.on_live_sync_save_finished(&saved.path, true, saved.version);
        }
        self.bump_view_revision();
    }

    /// The open difficulty's name, such as HS.
    pub(crate) fn version_name(&self) -> String {
        self.doc_session.document.as_ref().and_then(|document| document.file.value("Metadata", "Version")).unwrap_or_default()
    }
}

/// "Saved [HS] and exported to 2 difficulties. 34 of 36 hits. 2 keep the sound the map had."
fn message(name: &str, saved: &SavedMap, exported: &Exported) -> String {
    let mut parts = vec![match (saved.wrote, exported.written) {
        (true, 0) => format!("Saved [{name}]."),
        (true, _) => format!("Saved [{name}] and {}.", exported.action()),
        (false, 0) => format!("[{name}] has nothing new to save."),
        (false, _) => format!("[{name}] had nothing new to save. It was {}.", exported.action()),
    }];
    parts.extend(exported.notes());
    parts.extend(saved.notes.iter().cloned());
    if saved.newer_edits {
        parts.push("Newer edits are still open.".into());
    }
    parts.join(" ")
}

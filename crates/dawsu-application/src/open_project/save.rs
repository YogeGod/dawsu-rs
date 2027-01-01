//! Saving an open project: the normal Save with its questions, what follows it (the export to the
//! other difficulties, the sample clean-up), and then the project file, as one sequence.

use super::{Content, SaveAs};
use crate::project_file::{self, EXTENSION, Expected, PackRequest, Packed, links};
use crate::{Application, OpenSource, original_snapshot};
use dawsu_foundation::safe_write::{Warning, WriteOutcome};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

/// Where the sequence is.
pub(crate) enum ProjectSave {
    /// Save project as…: the copy of the map opens.
    Opening,
    /// The normal Save. `done` once the map and its records are written.
    Saving { done: bool },
    /// The project file is being written. The text is what the normal Save had to say.
    Packing(mpsc::Receiver<Result<Written, String>>, String),
}

pub(crate) struct Written {
    content: Content,
    packed: Packed,
    warnings: Vec<String>,
}

impl Application {
    /// The project is being saved: the whole sequence, not only the parts that hold a job. False
    /// while the Save summary waits for the mapper.
    pub fn is_saving_project(&self) -> bool {
        self.doc_session.project_save.is_some() && !self.save_review_pending()
    }

    /// Saves the open map as a new project file and goes on in that project. The map in osu!
    /// keeps its last saved state.
    pub fn save_project_as(&mut self, target: PathBuf) {
        if let Err(error) = self.start_save_as(target) {
            self.shell.error = Some(error);
        }
        self.bump_view_revision();
    }

    fn start_save_as(&mut self, mut target: PathBuf) -> Result<(), String> {
        if self.is_busy() || self.is_mapset_busy() {
            return Err("Wait for the current job to finish.".into());
        }
        if self.is_stroke_open() {
            return Err("Finish or cancel the current drag before saving.".into());
        }
        if self.edit_disputed() {
            return Err("Some hits are different in osu! and dawsu!. Pick Take osu! or Keep dawsu! first.".into());
        }
        let document = self.doc_session.document.as_ref().ok_or("Open a difficulty first.")?;
        if let Some(problem) = &document.project_save_block {
            return Err(problem.clone());
        }
        let map = document.path.clone();
        if crate::practice::is_practice_mapset_path(&map) {
            return Err("The practice map can't be saved as a project. Open one of your own maps first.".into());
        }
        if !project_file::is_project_file(&target) {
            let mut name = target.file_name().ok_or("Choose a name for the project file.")?.to_owned();
            name.push(format!(".{EXTENSION}"));
            target.set_file_name(name);
        }
        if self.project_file().is_some_and(|open| crate::practice::same_normalized_path(open, &target)) {
            self.save();
            return Ok(());
        }
        project_file::check_target(&self.shell.data_root, &map, &target)?;
        self.remember_vst3_instruments();
        self.refresh_recovery_edit();
        self.save_session()?;
        let keysounds = if self.has_dirty_keysounds() {
            self.capture_keysound_vst3_states();
            Some(self.keysound.keysounds.to_json().map_err(|e| e.to_string())?.into_bytes())
        } else {
            None
        };
        let request = SaveAs {
            target,
            map,
            kit: self.document().and_then(super::load::KitCopy::from_document),
            checkpoint: self.recovery.checkpoint.clone().filter(|_| self.has_unsaved_edits()),
            keysounds,
            open_keysounds: self.keysounds_elsewhere(),
            origin: self.doc_session.project_file.as_ref().map(|project| project.state.origin.clone()),
        };
        self.doc_session.project_save = Some(ProjectSave::Opening);
        self.open_now(OpenSource::SaveAs(Box::new(request)));
        if !self.jobs.busy {
            self.doc_session.project_save = None;
        }
        Ok(())
    }

    /// Before a Save by hand, an Export or another reviewed write changes the working folder: from
    /// now on its content differs from the file, also after a crash.
    pub(crate) fn project_save_starts(&mut self) -> Result<(), String> {
        let Some(project) = &mut self.doc_session.project_file else { return Ok(()) };
        // A check that still runs can have read the folder before this write.
        project.check.running = None;
        if project.state.unsaved {
            // Writing this down can have failed when the work was noticed.
            return project.folder.write_state(&project.state);
        }
        self.set_project_unsaved(true)
    }

    /// What became of the Save that was asked for: it runs, it wrote everything already, or it was
    /// refused.
    pub(crate) fn project_save_started(&mut self, done: bool) {
        if self.doc_session.project_file.is_some() {
            self.doc_session.project_save = (self.jobs.busy || done).then_some(ProjectSave::Saving { done });
        }
    }

    /// The Save job ended. `done` when the map and all its records are written.
    pub(crate) fn project_save_wrote(&mut self, done: bool) {
        if let Some(ProjectSave::Saving { done: saved }) = &mut self.doc_session.project_save {
            *saved = done;
        }
    }

    pub(crate) fn poll_project_save(&mut self) {
        let settled = !self.jobs.busy && !self.exports_after_save() && !self.save_export.export.cleaning_up() && self.jobs.sweep.is_none();
        match self.doc_session.project_save.take() {
            None => {}
            Some(ProjectSave::Opening) if settled => {
                // Runs also with nothing changed: it marks the default sounds in an older record,
                // without which Save pauses on a computer with other ones.
                if self.project_file().is_some() {
                    self.save();
                }
            }
            Some(ProjectSave::Saving { done: true }) if settled => {
                if let Err(error) = self.start_pack() {
                    self.project_not_saved(&error);
                }
            }
            // The summary was cancelled, or the Save failed and said why.
            Some(ProjectSave::Saving { done: false }) if settled && !self.save_review_pending() => self.bump_view_revision(),
            Some(ProjectSave::Packing(receive, notes)) => match receive.try_recv() {
                Err(mpsc::TryRecvError::Empty) => self.doc_session.project_save = Some(ProjectSave::Packing(receive, notes)),
                result => {
                    self.jobs.busy = false;
                    self.jobs.job_progress = None;
                    match result.unwrap_or_else(|_| Err("The job stopped unexpectedly.".into())) {
                        Ok(written) => self.project_saved(written, &notes),
                        Err(error) => self.project_not_saved(&error),
                    }
                }
            },
            waiting => self.doc_session.project_save = waiting,
        }
    }

    fn start_pack(&mut self) -> Result<(), String> {
        self.save_session()?;
        let reading = self.project_reading().ok_or("The project is not open any more.")?;
        let map = self.doc_session.document.as_ref().ok_or("The project is not open any more.")?.path.clone();
        let project = self.doc_session.project_file.as_ref().ok_or("The project is not open any more.")?;
        let (target, origin) = (project.state.file.clone(), project.state.origin.clone());
        let expected = Expected::Save(project.state.save_id.clone());
        let (folder, mut state) = (project.folder.path().to_path_buf(), project.state.clone());
        let backups = self.shell.data_root.join("backups").join("projects").join(&origin.project_id);
        let plugins = self.plugins.vst3.scanned_plugins().to_vec();
        let notes = self.shell.status.clone();
        let progress = self.track_progress_with_unit("Saving the project…", "files");
        let cancel = Arc::new(AtomicBool::new(false));
        self.jobs.cancel = cancel.clone();
        self.jobs.busy = true;
        let (send, receive) = mpsc::channel();
        std::thread::spawn(move || {
            let roots = &reading.roots;
            let written = (|| {
                // Another window that saves this map meanwhile would give a mix of the two.
                let _lock = original_snapshot::lock(&roots.data, &reading.folder)?;
                let content = reading.read();
                let request = PackRequest {
                    map: &map,
                    roots: roots.as_ref(),
                    open_keysounds: reading.open_keysounds.as_deref(),
                    origin: Some(&origin),
                    plugins: &plugins,
                };
                let saved = project_file::save_project(&request, &target, &expected, &backups, &|| cancel.load(Ordering::Relaxed), &mut |done, total| {
                    progress.report(done, total);
                })?;
                match saved {
                    (_, WriteOutcome::ChangedOnDisk) => Err("The file was changed by another program or window since you opened it.".into()),
                    (packed, WriteOutcome::Saved { warnings }) => {
                        let mut warnings: Vec<String> = warnings
                            .iter()
                            .map(|Warning::PruneFailed { path, reason }| {
                                format!("An old version of the project could not be deleted: {} ({reason})", dawsu_foundation::display_path(path))
                            })
                            .collect();
                        // Here and not in the window: the disk is still busy with the file, and this waits
                        // for it. A change made meanwhile is found and written down by the next check.
                        state.save_id.clone_from(&packed.save_id);
                        state.origin = packed.origin.clone();
                        state.unsaved = false;
                        warnings.extend(state.write(&folder).err());
                        warnings.extend(links::remember(&roots.data, &origin.project_id, &packed.places).err());
                        Ok(Written { content, packed, warnings })
                    }
                }
            })();
            let _ = send.send(written);
        });
        self.doc_session.project_save = Some(ProjectSave::Packing(receive, notes));
        self.bump_view_revision();
        Ok(())
    }

    fn project_saved(&mut self, written: Written, notes: &str) {
        let Written { content, packed, warnings } = written;
        let Some(project) = &mut self.doc_session.project_file else { return };
        project.state.save_id = packed.save_id;
        project.state.origin = packed.origin;
        project.state.unsaved = false;
        project.packed = Some(content);
        // Compared again soon: the mapper can have changed something meanwhile.
        project.check.seen = None;
        let name = project.name();
        let mut parts = vec![format!("Saved {name}.")];
        parts.extend(save_notes(notes).map(str::to_owned));
        if !packed.missing_sounds.is_empty() {
            parts.push(format!("These sounds are gone and not in it: {}.", packed.missing_sounds.join(", ")));
        }
        if self.has_unsaved_map() {
            parts.push("Newer edits are still open.".into());
        }
        self.shell.warnings.extend(warnings);
        let text = self.told_after_export(parts.join(" "));
        self.record_output_save(text);
        if let Some(path) = self.shell.pending_open.take() {
            // Edits made while it saved get the question again.
            self.resume_open(path);
        }
    }

    fn project_not_saved(&mut self, error: &str) {
        let name = self.project_name().unwrap_or_default();
        self.shell.status = format!("{name} was not saved");
        let text = format!("{name} was not saved: {error}\nYour work is still here. File > Save project as… saves it under another name.");
        self.shell.error = Some(self.told_after_export(text));
        self.shell.pending_open = None;
        self.bump_view_revision();
    }
}

/// What a normal Save's message says besides that it saved.
fn save_notes(status: &str) -> Option<&str> {
    if status == "Saved Keysound project." {
        return None;
    }
    let notes = status.strip_prefix("Saved with backup").unwrap_or(status).trim_start_matches('.').trim();
    (!notes.is_empty()).then_some(notes)
}

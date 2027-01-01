//! `Application` Export preview, listening, run, polling, and background worker actions.

use super::cycle;
use super::slot::{ExportPreview, ExportStatus, PendingManifestCommit, Running};
use super::{CopySwitches, ExportChoices, ExportOptions, ExportWriteMode, PreviewOrigin};
use crate::{Application, export_manifest, output};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

type PreviewCues = (Vec<dawsu_audio::ScheduledSound>, Vec<crate::drum_vst::DrumMidiCue>);

impl Application {
    /// Previews one Export target difficulty's planned hitsounds over the song without writing files.
    pub fn listen_export_target(&mut self, target_path: &std::path::Path) -> Result<(), String> {
        let ((sounds, midi_cues), match_samples) = self.export_target_audio(target_path)?;
        if let Some(vst) = &self.plugins.drum_vst {
            vst.set_schedule(midi_cues);
        }
        if let Some(a) = &self.playback.audio {
            a.load_with_sample_speed(self.active_song_clip(), sounds, self.playback.playback_speed, match_samples);
            a.gains(self.playback_song_gain(), self.shell.preferences.master_gain);
            a.hitsound_gain(self.playback_hitsound_gain());
        }
        self.jobs.async_jobs.mapset_overview.playback.export_preview = true;
        self.play_from(self.position_ms());
        Ok(())
    }

    /// The audio and drum VST MIDI cues of one Export target as the written file sounds
    /// (`cue_schedule::build_export_preview_cues`). A planned target finds the files the plan writes
    /// as if they were in the mapset. The check has decoded them (`check::staged_clips`).
    pub(super) fn export_target_audio(&self, target_path: &Path) -> Result<(PreviewCues, bool), String> {
        // The new hitsound difficulty is only in the plan.
        let preview = self.save_export.export.preview.as_ref();
        let planned = preview.and_then(|p| p.plan.files.iter().find(|f| f.path == target_path));
        let preview = preview.filter(|preview| self.preview_is_current(preview));
        if planned.is_some() && preview.is_none() {
            return Err("The map or the settings changed since the last check. Try again.".into());
        }
        let osu = match planned {
            Some(planned) => planned.file.clone(),
            None if self.export_targets().iter().any(|path| path == target_path) => {
                dawsu_osu_format::OsuFile::read(std::fs::read(target_path).map_err(|e| e.to_string())?).file
            }
            None => return Err("This difficulty is not in the mapset.".into()),
        };
        let mut folder_files = self.doc_session.document.as_ref().map(|d| d.files.clone()).unwrap_or_default();
        if let Some(preview) = preview.filter(|_| planned.is_some()) {
            folder_files.extend(preview.written_names());
            folder_files.sort();
            folder_files.dedup();
        }
        let hits = match dawsu_hitsounding::decompile(&osu, &folder_files, &|| false, &mut |_, _| {}) {
            dawsu_hitsounding::Decompiled::Done(h) => h,
            other => return Err(crate::refusals::open(&other)),
        };
        let cues = crate::app_playback::cue_schedule::build_export_preview_cues(self, &hits, |id| {
            let staged = match id {
                dawsu_foundation::SampleIdentity::File(name) => preview.and_then(|preview| preview.clips.get(&name.to_ascii_lowercase()).cloned()),
                _ => None,
            };
            staged.or_else(|| self.playback.samples.get(id).cloned())
        });
        Ok((cues, hits.samples_match_playback_rate()))
    }

    #[cfg(test)]
    pub(super) fn export_target_cues(&self, target_path: &Path) -> Result<PreviewCues, String> {
        self.export_target_audio(target_path).map(|(cues, _)| cues)
    }

    /// Stops Export target preview playback and restores the open difficulty's audio cues.
    pub fn stop_export_listen(&mut self) {
        if self.is_playing() {
            self.stop();
        }
        self.jobs.async_jobs.mapset_overview.playback.export_preview = false;
        self.sync_audio();
    }

    /// Queues a preview and answers at once with its id. A newer request drops the
    /// finished preview and any running one, so Export is never run on old options.
    pub fn request_export_preview(&mut self, options: ExportOptions) -> Result<u64, String> {
        let source = self.doc_session.document.as_ref().ok_or("Open a difficulty first.")?.path.clone();
        let targets = self.export_targets();
        // Never the source or the difficulty Generate made, whatever the window sends.
        if options.targets.iter().any(|path| !targets.contains(path)) {
            return Err("Export writes only into the other difficulties of this mapset.".into());
        }
        if let Err(reason) = self.check_range(&options) {
            self.save_export.export.refuse(reason);
            self.bump_view_revision();
            return Err(reason.into());
        }
        let left_out = targets
            .iter()
            .filter(|path| !options.targets.contains(path))
            .filter_map(|path| path.file_name().map(|name| name.to_string_lossy().into_owned()))
            .collect();
        let silent = self.silent_hitnormals();
        // A range is for this Export only, and so is all that was chosen with it. The place is kept
        // only after an Export wrote there (`keep_place`).
        if let Some(document) = self.doc_session.document.as_mut().filter(|_| options.copy.range.is_none()) {
            // The switch beside Save goes before the map's own choice, and never replaces it.
            let silences_all = silent == crate::SilentHitnormals::All;
            let own_choice = document.export_choices.as_ref().filter(|_| silences_all).map(|choices| choices.addition_only_normal);
            let on_save = document.export_choices.as_ref().is_some_and(ExportChoices::runs_on_save);
            let before = document.export_choices.take().unwrap_or_default();
            // The list of difficulties is the one of My difficulties. An `.osz` and a folder have their own.
            let (left_out, base) = if options.write_mode == ExportWriteMode::Direct {
                (crate::export::kept_names(&before.left_out, left_out, &targets), options.base)
            } else {
                (before.left_out, before.base)
            };
            let mut choices = ExportChoices {
                left_out,
                match_within: options.copy.leniency,
                copy_volumes: options.copy.copy_volumes,
                base,
                slider_audio: options.slider_audio,
                later_wins: options.copy.collision_policy == dawsu_hitsounding::copy::CopyCollisionPolicy::LaterWins,
                mix_format: options.mix_format,
                slider_end_mute: options.copy.slider_end_mute.clone(),
                fallback_sound: options.copy.fallback_sound,
                auto_fix_staged_mixes: options.auto_fix_staged_mixes,
                write_mode: before.write_mode,
                single_format: options.single_format,
                addition_only_normal: own_choice.unwrap_or(options.addition_only_normal),
                tick_policy: options.tick_policy,
                allow_schema_growth: options.allow_schema_growth,
                auto_cleanup_stale: options.auto_cleanup_stale,
                take_over_samples: options.take_over_samples,
                apply_volume_envelope: options.apply_volume_envelope,
                switches: CopySwitches::of(&options.copy),
                on_save: false,
                on_save_with_switches: false,
            };
            choices.set_runs_on_save(on_save);
            document.export_choices = Some(choices);
        }
        let options = cycle::only_range(silent.export(options));
        self.save_export.export.stop();
        self.save_export.export.preview = None;
        self.save_export.export.problems.clear();
        self.save_export.export.error = None;
        self.save_export.export.last_id += 1;
        let id = self.save_export.export.last_id;
        // Nothing chosen to write: the choice is kept, and there is nothing to preview.
        if !options.targets.is_empty() || options.base {
            self.save_export.export.waiting = Some((id, source, options));
            self.start_export_preview();
        }
        Ok(id)
    }

    pub fn cancel_export_preview(&mut self) {
        self.save_export.export.clear();
    }

    /// The folder the last hitsound-only Export wrote, if one has run this session.
    pub fn last_hitsound_only_export(&self) -> Option<&Path> {
        self.save_export.export.last_hitsound_only_dir.as_deref()
    }

    pub(super) fn preview_is_current(&self, preview: &ExportPreview) -> bool {
        self.doc_session.document.as_ref().is_some_and(|d| {
            preview.origin == PreviewOrigin::Export
                && preview.generation == self.doc_session.document_generation
                && d.path == preview.plan.source
                && d.composer.history.version() == preview.plan.version
                && d.hs_mode == preview.hs_mode
                && self.shell.preferences.clean_redundant_greenlines == preview.clean_redundant_greenlines
                // Merge settings change only what the base difficulty writes; Copy does not use them yet.
                && (preview.plan.generated.is_none() || d.export_settings == preview.settings)
                && self.silent_hitnormals().is_in(&preview.options)
                && self.is_marked(&preview.options)
        })
    }

    /// Whether the finished check found the mapset as it was when the last write was asked for.
    pub fn is_folder_as_before(&self) -> bool {
        let slot = &self.save_export.export;
        slot.stamp.is_some() && slot.stamp == slot.written_stamp
    }

    pub fn export_status(&self) -> ExportStatus<'_> {
        let slot = &self.save_export.export;
        ExportStatus {
            requested: (slot.last_id > 0).then_some(slot.last_id),
            preview: slot.preview.as_ref(),
            stale: slot.preview.as_ref().is_some_and(|preview| !self.preview_is_current(preview)),
            waiting: slot.waiting.is_some(),
            running: slot.running.is_some(),
            progress: slot.running.as_ref().and_then(|running| running.worker.progress.lock().ok().and_then(|current| *current)),
            problems: &slot.problems,
            error: slot.error.as_deref(),
            writing: slot.writing,
            write_id: slot.write_id,
            written: slot.written,
            write_error: slot.write_error.as_deref(),
            cleanup: slot.cleanup.as_ref(),
            cleaning_up: slot.cleaning_up(),
        }
    }

    /// The difficulties Export can write into: the mapset's others, without the source
    /// and without the difficulty Generate made from this source.
    pub fn export_targets(&self) -> Vec<PathBuf> {
        let Some(d) = self.doc_session.document.as_ref() else {
            return Vec::new();
        };
        let generated = self.doc_session.project_root.as_deref().and_then(|projects| crate::generate_receipt::output_path(projects, &d.path));
        d.difficulties.iter().filter(|path| **path != d.path && Some(path.as_path()) != generated.as_deref()).cloned().collect()
    }

    pub fn backups_folder(&self) -> PathBuf {
        self.shell.data_root.join("backups")
    }

    /// Writes the preview with this id. Refused unless it is the latest preview and
    /// the difficulty is still the one, at the same edit, that it was made from.
    pub fn run_export(&mut self, preview_id: u64) -> Result<u64, String> {
        self.run_export_in(preview_id, self.backups_folder())
    }

    /// Answers with the write's id, which the window matches against `write_id`.
    pub(crate) fn run_export_in(&mut self, preview_id: u64, backups: PathBuf) -> Result<u64, String> {
        let (mut preview, exported) = self.take_checked_preview(preview_id, false)?;
        let document = self.doc_session.document.as_ref().filter(|_| preview.options.copy.range.is_none());
        let place = document.map(|document| (document.path.clone(), preview.options.write_mode));
        if preview.options.write_mode == ExportWriteMode::HitsoundOnly {
            // The folder gets every file, also those that did not change.
            let notes = output::Exported { unchanged: 0, ..exported }.notes();
            let id = self.start_hitsound_only_write(preview, notes);
            self.save_export.export.place = place;
            return Ok(id);
        }

        // Direct write: defer ownership manifest commit & stale cleanup until the write succeeds.
        let payload = self.manifest_commit(&mut preview.plan, &preview.options, &backups)?;
        let stamp = self.save_export.export.stamp.take().ok_or("The check is out of date. Try again.")?;
        self.write_reviewed(preview.plan, backups, Some((payload, stamp)));
        self.save_export.export.exported = Some((exported, preview.options.copy.range));
        let id = self.save_export.export.begin_write();
        self.save_export.export.direct_from = self.exported_from(id);
        self.save_export.export.place = place;
        Ok(id)
    }

    /// Keeps where an Export of the whole song went with the map, for the next time the window opens.
    /// Only after a good write.
    pub(crate) fn keep_place(&mut self) {
        if let Some((path, mode)) = self.save_export.export.place.take()
            && let Some(choices) = self.doc_session.document.as_mut().filter(|document| document.path == path).and_then(|d| d.export_choices.as_mut())
        {
            choices.write_mode = mode.kept(choices.write_mode);
        }
    }

    /// Takes the preview with this id for a write, with the default sound copies the mapper chose.
    /// `osz`: the write packs an `.osz`, which needs a check made for one.
    pub(super) fn take_checked_preview(&mut self, preview_id: u64, osz: bool) -> Result<(ExportPreview, output::Exported), String> {
        self.save_export.export.written_stamp = self.save_export.export.stamp.clone();
        if self.is_busy() || self.exports_after_save() {
            return Err("Wait for the current job to finish.".into());
        }
        if self.is_stroke_open() {
            return Err("Finish or cancel the current drag before exporting.".into());
        }
        if self.save_export.export.preview.as_ref().is_some_and(|preview| preview.id == preview_id && !self.is_marked(&preview.options)) {
            return Err(cycle::MOVED.into());
        }
        let matches = self.save_export.export.preview.as_ref().is_some_and(|preview| preview.id == preview_id && self.preview_is_current(preview));
        if !matches {
            return Err("The map or the settings changed since the last check. Try again.".into());
        }
        if self.save_export.export.preview.as_ref().is_some_and(|preview| (preview.options.write_mode == ExportWriteMode::Osz) != osz) {
            return Err("The place to export to changed since the last check. Try again.".into());
        }
        if let Some(reason) = self.save_export.export.preview.as_ref().and_then(|preview| failed_check(&preview.plan)) {
            return Err(reason);
        }
        let mut preview = self.save_export.export.preview.take().expect("checked above");
        let copies = crate::default_copies::put_back(&mut preview.plan, &preview.held_copies, &preview.write_copies);
        let exported = output::Exported::of(&preview.plan, preview.default_copies.len() - copies.len());
        Ok((preview, exported))
    }

    /// What the Direct write of `plan` records once it succeeded, and what it cleans up then.
    pub(super) fn manifest_commit(&self, plan: &mut output::WritePlan, options: &ExportOptions, backups: &Path) -> Result<PendingManifestCommit, String> {
        Ok(PendingManifestCommit {
            mapset_root: plan.source.parent().ok_or("Missing mapset folder")?.to_owned(),
            backups: backups.to_owned(),
            staged_manifest_entries: Vec::new(),
            tick_writes: std::mem::take(&mut plan.tick_writes),
            active_sample_names: BTreeSet::new(),
            retained_names: self.document_keeps(),
            auto_cleanup_stale: options.auto_cleanup_stale,
            take_over_samples: options.take_over_samples,
            keep: self.keep_context(),
        })
    }

    /// Collects a finished preview and starts waiting options once main is free.
    pub(crate) fn poll_export(&mut self) {
        self.poll_hitsound_only_write();
        self.poll_osz_write();
        // A clean-up no sweep worker took (`start_sweep`) gets its own worker.
        if let Some(work) = self.save_export.export.take_cleanup_work() {
            self.spawn_export_cleanup(work);
        }
        // A main job that finished first freed `busy`; the clean-up still holds it.
        if self.save_export.export.cleanup_holds_busy && self.save_export.export.cleaning_up() {
            self.jobs.busy = true;
        }
        let mut changed = self.save_export.export.poll_cleanup();
        // The window closed before the report came (`clear`): the status line shows it. With a Save
        // after this Export, which would write over that line, the message of both does.
        let after_save = self.tells_after_save();
        if changed
            && (after_save || self.save_export.export.written.is_none() && self.save_export.export.write_error.is_none())
            && let Some(report) = self.save_export.export.cleanup.take()
        {
            if after_save {
                // One message: an error line beside it would cover it.
                if let Some(summary) = report.summary() {
                    self.note_cleanup(&summary);
                }
            } else {
                if let Some(summary) = report.summary() {
                    self.shell.status = summary;
                }
                if let Some(error) = report.error {
                    self.shell.error = Some(format!("Export's clean-up stopped: {error}"));
                }
            }
        }
        // An open, close or sweep that started meanwhile holds `busy` for itself.
        if changed
            && std::mem::take(&mut self.save_export.export.cleanup_holds_busy)
            && self.jobs.jobs.is_none()
            && (self.jobs.sweep.is_none() || self.jobs.sweep_detached)
        {
            self.jobs.busy = false;
        }
        if let Some(running) = &self.save_export.export.running {
            match running.worker.receive.try_recv() {
                Ok((result, problems)) => {
                    let (id, generation, hs_mode, clean_redundant_greenlines) =
                        (running.id, running.generation, running.hs_mode, running.clean_redundant_greenlines);
                    let settings = running.settings.clone();
                    let options = running.options.clone();
                    self.save_export.export.running = None;
                    self.save_export.export.problems = problems;
                    match result {
                        Ok((plan, default_copies, held_copies, stale_cleanup, stale_archive_bytes, stamp, clips)) => {
                            self.save_export.export.stamp = Some(stamp);
                            self.save_export.export.preview = Some(ExportPreview {
                                id,
                                origin: PreviewOrigin::Export,
                                plan,
                                options,
                                generation,
                                hs_mode,
                                settings,
                                clean_redundant_greenlines,
                                write_copies: crate::default_copies::carried_over(&self.save_export.export.copies.write, &default_copies),
                                default_copies,
                                held_copies,
                                clips,
                                stale_cleanup,
                                stale_archive_bytes,
                            });
                        }
                        Err(error) => {
                            self.look_after_refusal(&error, self.open_folder());
                            self.save_export.export.error = Some(error);
                        }
                    }
                    changed = true;
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.save_export.export.running = None;
                    self.save_export.export.error = Some("The check stopped unexpectedly. Try again.".into());
                    changed = true;
                }
            }
        }
        if changed {
            self.bump_view_revision();
        }
        self.start_export_preview();
    }

    /// Runs the write's clean-up on its own worker, holding `busy` until `poll_export` collects
    /// its report (or finds the worker gone).
    pub(crate) fn spawn_export_cleanup(&mut self, work: impl FnOnce() + Send + 'static) {
        std::thread::spawn(work);
        self.save_export.export.cleanup_holds_busy = true;
        self.jobs.busy = true;
        self.bump_view_revision();
    }

    /// The sample names the open difficulty still needs: its pending files, its hits' files and
    /// every undo state's. The clean-up never moves these.
    pub(super) fn document_keeps(&self) -> BTreeSet<String> {
        let Some(d) = self.doc_session.document.as_ref() else {
            return BTreeSet::new();
        };
        let mut keeps = d.pending.taken_names();
        keeps.extend(d.kit_files_for_cleanup());
        keeps.extend(crate::pending::hit_files(d.composer.hitsounds()));
        keeps.extend(d.composer.history.states().flat_map(crate::pending::hit_files));
        keeps
    }

    /// What the sweep's keep rules need for the clean-up: the project folder, the open
    /// difficulty and this session's hold on the mapset.
    pub(super) fn keep_context(&self) -> export_manifest::KeepContext {
        export_manifest::KeepContext {
            project_root: self.doc_session.project_root.clone(),
            open: self.doc_session.document.as_ref().map(|d| d.path.clone()).unwrap_or_default(),
            presence: self.doc_session.document.as_ref().and_then(|d| d.presence.clone()),
        }
    }

    fn start_export_preview(&mut self) {
        self.save_export.export.ending.retain(|handle| !handle.is_finished());
        // The clean-up still changes the folder and the manifest the preview reads.
        if self.save_export.export.running.is_some()
            || !self.save_export.export.ending.is_empty()
            || self.jobs.busy
            || self.is_stroke_open()
            || self.save_export.export.cleaning_up()
            || self.exports_after_save()
        {
            return;
        }
        let Some(document) = self.doc_session.document.as_ref() else {
            return;
        };
        let Some((id, asked_for, options)) = self.save_export.export.waiting.take() else {
            return;
        };
        if asked_for != document.path {
            self.save_export.export.error = Some("Another difficulty was opened. Try again.".into());
            self.bump_view_revision();
            return;
        }
        if let Err(reason) = self.check_range(&options) {
            self.save_export.export.refuse(reason);
            self.bump_view_revision();
            return;
        }
        let source = output::Source::from_document(document);
        let (generation, hs_mode) = (self.doc_session.document_generation, document.hs_mode);
        let settings = document.export_settings.clone();
        let clean_redundant_greenlines = self.shell.preferences.clean_redundant_greenlines;
        let worker = self.export_check(source, &options).for_listen().start();
        self.save_export.export.running = Some(Running { id, options, generation, hs_mode, settings, clean_redundant_greenlines, worker });
        self.bump_view_revision();
    }
}

/// Why the plan must not be written, or `None` when its read-back check passed.
pub(super) fn failed_check(plan: &output::WritePlan) -> Option<String> {
    let checked = &plan.verification;
    if checked.passed {
        return None;
    }
    let in_file = || {
        let file = checked.files.iter().find(|file| !file.passed)?;
        let check = file.checks.iter().find(|check| !check.passed)?;
        Some(if check.detail.is_empty() {
            format!("{} ({})", file.file_name, check.label)
        } else {
            format!("{} ({}: {})", file.file_name, check.label, check.detail)
        })
    };
    let reason = checked.first_error.clone().or_else(in_file).unwrap_or_else(|| "Read-back verification failed.".into());
    Some(format!("Read-back check failed before writing: {reason}"))
}

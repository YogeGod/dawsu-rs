use crate::document::last_written;
use crate::{Application, BeatmapSaveOutcome, OpenSource, SaveJob, SaveReport, export::SavedMap, recovery};
use dawsu_foundation::SampleIdentity;

impl Application {
    /// Takes the result of a Save. True when the map and all its records are written.
    pub(super) fn finish_save(&mut self, job: SaveJob, result: Result<Box<SaveReport>, String>) -> bool {
        let SaveJob { document_generation, version, path, then_export, keysound, hs_mode, settings, project, diagnostics, checked_save } = job;
        if document_generation != self.doc_session.document_generation || !self.doc_session.document.as_ref().is_some_and(|d| d.path == path) {
            return false;
        }
        let project = project.map(|p| *p);
        let settings = settings.map(|s| *s);
        self.save_export.output_problems = diagnostics;
        if project.is_some() {
            self.doc_session.project = project;
        }
        match result {
            Ok(report) => {
                let report = *report;
                let keysound_error = keysound.and_then(|(path, revision)| {
                    if self.keysound.keysound_history.revision != revision || !self.has_dirty_keysounds() {
                        return Some("The Keysound project changed. Review Save again.".to_string());
                    }
                    crate::keysound_session::save_dawsuks_to(self, Some(path), false).err()
                });
                let mut archive_error = None;
                // A recovery copy keeps the whole compile input, loose hits included, as
                // the state Undo returns to.
                let compiled = report.written;
                let drawn = report.drawn;
                let mixed = report.mixed;
                let cleaned_greenlines = report.cleaned_greenlines > 0;
                if self.doc_session.document.as_ref().is_some_and(|d| d.path == path) {
                    if let Some(d) = self.doc_session.document.as_mut()
                        && !report.published_mixes.is_empty()
                    {
                        // A mix is only a file for osu!: it never becomes a row of its own.
                        let sound = |name: &String| dawsu_hitsounding::rules::read_sample_file_name(name).unwrap_or_else(|| SampleIdentity::File(name.clone()));
                        let new = report.published_mixes.iter().map(sound).filter(|lane| d.composer.hitsounds().lane(lane).is_none());
                        d.recovered_outputs.extend(new);
                        d.files.extend(report.published_mixes);
                        d.files.sort();
                        d.files.dedup();
                    }
                    self.pending_published(&report.published_pending, &report.pending_kept);
                    if let Some(doc) = self.doc_session.document.as_mut() {
                        doc.pending.returned(&report.skin_returns, &mut doc.files);
                    }
                    // The written difficulty replaces the timed copy, before the sweep.
                    self.drop_autosave();
                }
                if let Some(d) = self.doc_session.document.as_mut().filter(|d| d.path == path) {
                    let saved_div = report.file.value("Editor", "BeatDivisor").as_deref().and_then(crate::live_sync_ops::parse_osu_beat_divisor);
                    if self.plugins.live_sync.pending_beat_divisor.is_some() && self.plugins.live_sync.pending_beat_divisor == saved_div {
                        self.plugins.live_sync.pending_beat_divisor = None;
                    }
                    d.file = report.file;
                    d.last_synced_sha256 = dawsu_foundation::digest::sha256_hex(d.file.original_bytes());
                    self.doc_session.osu_watch.reset_for(&d.path);
                    self.doc_session.external_osu_changed = false;
                    let prev_gen = self.doc_session.document_generation;
                    self.doc_session.document_generation += 1;
                    self.editor_view.editor_volume_line.on_save_generation_bump(prev_gen, self.doc_session.document_generation);
                    self.editor_view.sample_editors_follow(prev_gen, self.doc_session.document_generation);
                    self.save_export.export.clear();
                    let before = std::mem::replace(&mut d.written, last_written(&compiled, hs_mode));
                    let live = self.shell.preferences.live_sync_enabled
                        && !self.plugins.live_sync.paused
                        && self.shell.preferences.live_sync_direction == dawsu_live_sync::SyncDirection::Bidirectional;
                    d.delivery.saved(&before, &d.written, d.composer.hitsounds(), live);
                    d.saved_circles = report.hs_circle_ownership.clone();
                    d.sync_base = mixed.clone().unwrap_or_else(|| d.written.clone());
                    d.left_out = report.left_out;
                    d.silent_hitnormals = report.silent_hitnormals;
                    d.silent_rows.mark_written(settings.as_ref());
                    d.unsaved_lanes.save_wrote();
                    // The difficulty is written, even when a step below returns early.
                    self.recovery.checkpoint = (!crate::practice::is_practice_mapset_path(&path)).then(|| {
                        recovery::Checkpoint::after_save_projected(d, &compiled, &drawn, mixed.as_ref(), cleaned_greenlines, hs_mode, report.projected.as_ref())
                    });
                    if let Some(id) = &self.recovery.restored_recovery {
                        match recovery::archive_line(&self.shell.data_root, id) {
                            Ok(()) => self.recovery.restored_recovery = None,
                            Err(error) => archive_error = Some(error),
                        }
                    }
                }
                self.keep_save_warnings(&path, checked_save);
                let exports = then_export.by_hand && !then_export.after_export && self.export_on_save();
                let with_save_warnings = |mut error: String| {
                    if let Some(reason) = &keysound_error {
                        error.push_str(&format!("\nKeysound project was not saved: {reason}"));
                    }
                    if let Some(archive) = &archive_error {
                        error.push_str(&format!("\nCould not archive the recovery copy: {archive}"));
                    }
                    if exports {
                        error.push_str("\nThe other difficulties were not exported.");
                    }
                    error
                };
                let current = self.doc_session.document.as_ref().is_some_and(|d| d.path == path && d.composer.history.version() == version);
                let stale = "Saved the earlier revision. Newer edits are still open.";
                let partial = |app: &mut Application, summary: String, detail: String| {
                    app.shell.status = if current { summary } else { stale.into() };
                    let message = with_save_warnings(format!("{}\n{detail}", app.shell.status));
                    if current && report.wrote_beatmap {
                        app.record_beatmap_save(BeatmapSaveOutcome::Warning(message.clone()));
                    }
                    app.shell.error = Some(message);
                };
                if let Some(error) = report.gain_recovery_warning {
                    partial(self, format!("Difficulty saved. {}", report.unfinished_record), error);
                    return false;
                }
                if current
                    && self.document().is_some_and(|d| d.has_unsaved_full_kit())
                    && let Err(error) = self.try_save_preferences()
                {
                    partial(self, "Difficulty saved. Could not save Drum Kit defaults. Save again to retry.".into(), error);
                    return false;
                }
                if let (Some(mut settings), Some(project)) = (settings, self.doc_session.project.as_mut()) {
                    settings.hs_circle_ownership = report.hs_circle_ownership;
                    settings.gain_recovery = project.settings.gain_recovery.clone();
                    settings.unwritten = project.settings.unwritten.clone();
                    settings.sound_sets = project.settings.sound_sets.clone();
                    if let Some(d) = self.doc_session.document.as_ref().filter(|d| current || !d.has_unsaved_full_kit()) {
                        settings.silent_rows = d.silent_rows.to_save();
                    }
                    if let Err(error) = project.save(settings) {
                        partial(self, "Difficulty saved. Session settings could not be saved.".into(), format!("Saving session settings: {error}"));
                        return false;
                    }
                }
                let warning = (archive_error.is_some() || keysound_error.is_some()).then(|| with_save_warnings("Difficulty saved.".into()));
                if let Some(message) = &warning {
                    self.shell.error = Some(message.clone());
                }
                // After a clean Save by hand the other difficulties follow, when that is switched on.
                let export = (exports && warning.is_none()).then(|| self.export_on_save_targets());
                let wrote = report.wrote_beatmap || then_export.dropped == Some(true);
                let saved = SavedMap { path: path.clone(), version, wrote, newer_edits: !current, notes: Vec::new() };
                if !matches!(export, Some(Ok(_))) {
                    // The files dawsu! made that nothing plays now leave the mapset, in a job.
                    self.start_sweep(false);
                }
                if !current {
                    match export {
                        Some(Ok(targets)) => self.start_export_on_save(targets, drawn, saved),
                        _ => self.shell.status = stale.into(),
                    }
                    return keysound_error.is_none();
                }
                let document = self.doc_session.document.as_mut().unwrap();
                document.mark_full_kit_written();
                document.composer.mark_saved();
                let saved_version = document.composer.history.version();
                // Marking it saved bumps the version; the Save's own warnings stay shown.
                if self.save_export.output_problem_revision == Some((version, hs_mode)) {
                    self.save_export.output_problem_revision = Some((saved_version, hs_mode));
                }
                self.recovery.checkpoint = (!crate::practice::is_practice_mapset_path(&path)).then(|| {
                    recovery::Checkpoint::after_save_projected(
                        document,
                        &compiled,
                        &drawn,
                        mixed.as_ref(),
                        cleaned_greenlines,
                        hs_mode,
                        report.projected.as_ref(),
                    )
                });
                let left_out = document.left_out.len();
                let cleaned = report.cleaned_greenlines;
                let added = report.added_greenlines;
                self.shell.status = if keysound_error.is_some() && archive_error.is_some() {
                    "Difficulty saved. Keysound project was not saved. Recovery copy is still pending.".into()
                } else if keysound_error.is_some() {
                    "Difficulty saved. Keysound project was not saved.".into()
                } else if archive_error.is_some() {
                    "Difficulty saved. Recovery copy is still pending.".into()
                } else {
                    let plural = |n: usize| if n == 1 { "" } else { "s" };
                    let mut parts = Vec::new();
                    if self.doc_session.project.as_ref().and_then(|p| p.settings.gain_recovery.as_ref()).is_some_and(|r| r.has_collisions()) {
                        parts.push(crate::gain_recovery::DOWNGRADE_WARNING.to_owned());
                    }
                    parts.extend(crate::silent_switch::saved_text(report.silent_hits));
                    if left_out > 0 {
                        parts.push(format!("{left_out} part{} left out.", plural(left_out)));
                    }
                    if added > 0 {
                        parts.push(format!("Added {added} green line{} so every hit plays as drawn.", plural(added)));
                    }
                    if cleaned > 0 {
                        parts.push(format!("Removed {cleaned} redundant greenline{}.", plural(cleaned)));
                    }
                    let has_unbounced_vst_drums = document.composer.hitsounds().moments().iter().flat_map(|m| m.hits()).any(|id| match id {
                        SampleIdentity::File(name) if name.starts_with(crate::app_drum_vst::VST_DRUM_LANE_PREFIX) => {
                            !document.files.iter().any(|f| f.eq_ignore_ascii_case(name)) && document.pending.get(name).is_none()
                        }
                        _ => false,
                    });
                    if has_unbounced_vst_drums {
                        parts.push("Some hits still use live VST3 drum lanes — Bounce VST3 Kit before playing in osu!.".into());
                    }
                    match export {
                        Some(Ok(targets)) => {
                            self.start_export_on_save(targets, drawn, SavedMap { notes: parts, ..saved });
                            return true;
                        }
                        Some(Err(reason)) => parts.push(format!("Not exported: {reason}")),
                        None => {}
                    }
                    // A project tells about the Export once its file is written.
                    if self.save_export.then.is_some() && self.doc_session.project_file.is_none() {
                        parts.insert(0, format!("Saved [{}].", self.version_name()));
                        self.told_after_export(parts.join(" "))
                    } else if parts.is_empty() {
                        "Saved with backup".into()
                    } else {
                        format!("Saved with backup. {}", parts.join(" "))
                    }
                };
                if report.wrote_beatmap {
                    let outcome = match warning {
                        Some(message) => BeatmapSaveOutcome::Warning(message),
                        None => BeatmapSaveOutcome::Clean(self.shell.status.clone()),
                    };
                    self.record_beatmap_save(outcome);
                }
                // A project first writes its file, and then opens it.
                if self.doc_session.project_file.is_none()
                    && let Some(path) = self.shell.pending_open.take()
                    && keysound_error.is_none()
                {
                    self.open_now(OpenSource::Map(path));
                } else {
                    self.on_live_sync_save_finished(&path, true, version);
                }
                keysound_error.is_none()
            }
            Err(e) => {
                if let Some(doc) = &mut self.doc_session.document {
                    doc.unsaved_lanes.save_stopped();
                }
                self.show_notice_after(&e);
                self.shell.error = Some(self.save_ended(then_export, &e));
                self.shell.status = "Save did not complete; edits kept".into();
                self.on_live_sync_save_finished(&path, false, version);
                self.look_after_refusal(&e, self.open_folder());
                false
            }
        }
    }
}

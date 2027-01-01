use super::load::pending_in;
use crate::{Application, ExportSettings, OpenSource, RecoveryOffer, keysound_session, project, recovery};
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

impl Application {
    /// Writes the last completed state, even if the live editor was interrupted mid-edit. Once
    /// it is on disk, this session's timed copy is removed, so one card is left.
    pub fn write_recovery_copy(&mut self) -> Result<Option<RecoveryOffer>, String> {
        let keysounds = recovery::UnsavedKeysounds::of(self);
        let goes_on_from = self.recovery.restored_recovery.as_deref();
        let result = self.recovery.checkpoint.as_ref().map(|copy| copy.write_with(&self.shell.data_root, keysounds, goes_on_from, || Ok(()))).transpose();
        if let Ok(Some(_)) = &result {
            self.drop_autosave();
        }
        result
    }

    /// The timed recovery copy, from every poll: takes a finished write, drops the copy once Undo
    /// returns to the saved state, and starts a write of a changed dirty difficulty when due.
    #[doc(hidden)]
    pub fn autosave_recovery(&mut self, now: std::time::Instant) {
        self.finish_autosave(false);
        if !self.needs_recovery_copy() {
            if self.recovery.autosave_id.is_some() || self.recovery.autosave_job.is_some() {
                self.drop_autosave();
            }
            return;
        }
        if self.recovery.autosave_job.is_none()
            && !self.jobs.busy
            && !self.is_stroke_open()
            && recovery::autosave_due(self.recovery.autosave_last, now, self.shell.preferences.autosave_interval_secs)
        {
            self.start_autosave(now);
        }
    }

    /// Writes the timed recovery copy now, whatever the interval, and waits for it. For tests and
    /// the relaunch smoke check.
    #[doc(hidden)]
    pub fn autosave_recovery_now(&mut self) {
        self.finish_autosave(true);
        if !self.is_stroke_open() {
            self.refresh_recovery_edit();
        }
        if self.needs_recovery_copy() && !self.jobs.busy && !self.is_stroke_open() {
            self.start_autosave(std::time::Instant::now());
            self.finish_autosave(true);
        }
    }

    /// What a recovery copy made now would hold.
    pub(crate) fn autosave_key(&self) -> Option<recovery::AutosaveKey> {
        let keysounds = self.has_dirty_keysounds().then_some(self.keysound.keysound_history.revision);
        self.recovery.checkpoint.as_ref().map(|copy| (copy.autosave_key(), keysounds))
    }

    fn start_autosave(&mut self, now: std::time::Instant) {
        let (Some(checkpoint), Some(key)) = (&self.recovery.checkpoint, self.autosave_key()) else { return };
        if self.recovery.autosaved_key == Some(key) {
            return;
        }
        let keysounds = recovery::UnsavedKeysounds::of(self);
        // A failed write is tried again at the next interval, not on the next poll.
        self.recovery.autosave_last = Some(now);
        let snapshot = checkpoint.clone();
        let goes_on_from = self.recovery.restored_recovery.clone();
        let root = self.shell.data_root.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        #[cfg(test)]
        let hold = self.recovery.autosave_write_hold.clone();
        let (send, rx) = mpsc::channel();
        let handle = std::thread::spawn(move || {
            let result = snapshot.write_with(&root, keysounds, goes_on_from.as_deref(), || {
                if worker_cancel.load(Ordering::Relaxed) {
                    return Err("The recovery copy was cancelled.".into());
                }
                // Tests hold the writer here, past the cancel check, to race it against a drop.
                #[cfg(test)]
                while hold.as_ref().is_some_and(|hold| hold.load(Ordering::Relaxed)) && !worker_cancel.load(Ordering::Relaxed) {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
                Ok(())
            });
            let _ = send.send(result);
        });
        self.recovery.autosave_job = Some(recovery::AutosaveJob { cancel, rx, handle: Some(handle), generation: self.recovery.autosave_generation, key });
    }

    /// Takes the writer's answer: a new copy replaces the one before it, which is removed only
    /// now, so a valid copy is on disk at every moment.
    pub(crate) fn finish_autosave(&mut self, wait: bool) {
        let Some(job) = &self.recovery.autosave_job else { return };
        let result = if wait {
            job.rx.recv().ok()
        } else {
            match job.rx.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => None,
            }
        };
        let Some(mut job) = self.recovery.autosave_job.take() else { return };
        if let Some(handle) = job.handle.take() {
            let _ = handle.join();
        }
        if job.generation != self.recovery.autosave_generation {
            if let Some(Ok(offer)) = result {
                recovery::remove_copy(&self.shell.data_root, &offer.id);
            }
            return;
        }
        match result {
            Some(Ok(offer)) => {
                if let Some(previous) = self.recovery.autosave_id.replace(offer.id)
                    && self.recovery.restored_recovery.as_ref() != Some(&previous)
                {
                    recovery::remove_copy(&self.shell.data_root, &previous);
                }
                self.recovery.autosaved_key = Some(job.key);
                self.recovery.autosave_error_logged = false;
            }
            failed => {
                if !std::mem::replace(&mut self.recovery.autosave_error_logged, true) {
                    let error = match failed {
                        Some(Err(error)) => error,
                        _ => "the writer stopped.".into(),
                    };
                    self.shell.status = format!("Could not write the recovery copy: {error}");
                    self.bump_view_revision();
                }
            }
        }
    }

    /// Cancels and waits for the timed writer, then removes this session's timed copy, also one
    /// the writer just made. A copy the mapper restored stays. Runs before sample cleanup, which
    /// keeps what a recovery copy names.
    pub(crate) fn drop_autosave(&mut self) {
        if let Some(mut job) = self.recovery.autosave_job.take() {
            job.cancel.store(true, Ordering::Relaxed);
            if let Some(handle) = job.handle.take() {
                let _ = handle.join();
            }
            while let Ok(result) = job.rx.try_recv() {
                if let Ok(offer) = result {
                    recovery::remove_copy(&self.shell.data_root, &offer.id);
                }
            }
        }
        if let Some(id) = self.recovery.autosave_id.take()
            && self.recovery.restored_recovery.as_ref() != Some(&id)
        {
            recovery::remove_copy(&self.shell.data_root, &id);
        }
        self.recovery.autosaved_key = None;
        self.recovery.autosave_last = None;
        self.recovery.autosave_generation += 1;
    }
    pub fn recovery_offers(&self) -> Result<Vec<RecoveryOffer>, String> {
        recovery::offers(&self.shell.data_root, &mut self.recovery.known_offers.lock().unwrap_or_else(|e| e.into_inner()))
    }
    pub fn restore_recovery(&mut self, id: &str) -> Result<(), String> {
        if self.jobs.busy || self.doc_session.document.is_some() {
            return Err("Restore a recovery copy from the start screen.".into());
        }
        let path = recovery::pending_path(&self.shell.data_root, id)?;
        self.open_now(OpenSource::Recovery(path, None));
        Ok(())
    }
    /// Moves a stopped session's copy to `recovery/archive/`, so its card leaves the start screen.
    pub fn discard_recovery(&mut self, id: &str) -> Result<(), String> {
        if self.jobs.busy || self.doc_session.document.is_some() {
            return Err("Discard a recovery copy from the start screen.".into());
        }
        recovery::archive(&self.shell.data_root, id)?;
        self.bump_view_revision();
        Ok(())
    }
    pub(crate) fn refresh_recovery_edit(&mut self) {
        if let (Some(copy), Some(document)) = (&mut self.recovery.checkpoint, &self.doc_session.document) {
            copy.refresh(document);
        }
        self.record_shared_base_overrides_if_needed();
    }

    /// Closes the difficulty: its pending files no record still lists are forgotten and their
    /// names released, so the numbers free up. Call after `save_session`.
    pub fn close_document(&mut self) {
        if self.is_mapset_busy() || self.has_disk_write_in_flight() {
            return;
        }
        self.stop_open_map();
        // A cleanup still running after a Save finishes first. One still running past the wait
        // finishes in the background, and this close cleans up nothing: the next one does.
        self.poll_sweep(true);
        let keep = if self.jobs.sweep.is_none() {
            self.start_sweep(true);
            self.poll_sweep(true).flatten()
        } else {
            None
        };
        self.forget_unneeded_pending(keep);
        self.forget_open_map();
    }

    /// Closes the difficulty without waiting synchronously for the unused-sample cleanup sweep;
    /// any started sweep runs detached in the background and finishes in [`Self::poll`].
    pub fn close_document_nonblocking(&mut self) {
        if self.is_mapset_busy() || self.has_disk_write_in_flight() {
            return;
        }
        self.close_without_waiting(true);
    }

    pub(crate) fn close_without_waiting(&mut self, sweep: bool) {
        self.stop_open_map();
        self.poll_sweep(false);
        if sweep && self.jobs.sweep.is_none() {
            self.start_sweep(true);
        }
        if self.jobs.sweep.is_some() {
            self.jobs.sweep_detached = true;
            self.jobs.busy = false;
        }
        // As `close_document` does when its sweep outlives the wait: the records on disk say
        // which pending names to keep, so the unused numbers free up.
        self.forget_unneeded_pending(None);
        self.forget_open_map();
    }

    /// First part of a close: stops the jobs and the sound of the open map. The cleanup of unused
    /// samples comes after it.
    fn stop_open_map(&mut self) {
        self.remember_vst3_instruments();
        self.cancel_media_preview();
        self.editor_view.hit_tail = None;
        self.editor_view.cutoff = None;
        self.close_sample_editor();
        self.jobs.song_cancel.store(true, Ordering::Relaxed);
        self.jobs.song_job = None;
        self.jobs.song_loading = false;
        self.jobs.pending_play_on_song = false;
        self.editor_view.pending_locators = None;
        self.jobs.song_generation += 1;
        self.playback.song = None;
        self.playback.drum_stem_cancel.store(true, Ordering::Relaxed);
        self.playback.drum_stem_job = None;
        self.playback.drum_stem_loading = false;
        self.playback.drum_stem_auto_monitor = false;
        self.playback.drum_stem_generation += 1;
        self.playback.drum_stem_path = None;
        self.playback.drum_stem = None;
        self.playback.drum_stem_waveform = None;
        self.playback.drum_stem_wave_levels = None;
        self.playback.monitor_stem = false;
        self.plugins.drum_vst_cancel.store(true, Ordering::Relaxed);
        self.plugins.drum_vst_job = None;
        self.plugins.drum_vst_loading = false;
        self.plugins.drum_vst_generation = self.plugins.drum_vst_generation.wrapping_add(1);
        self.jobs.async_jobs.drum_vst_load_result = None;
        self.plugins.drum_vst_saved = None;
        self.clear_live_drum_vst();
        self.unload_all_mixer_fx();
        self.playback.waveform.clear();
        self.playback.song_wave_levels = None;
        self.playback.waveform_revision += 1;
        // The timed copy goes before cleanup reads the recovery copies: what it names is kept.
        self.drop_autosave();
    }

    /// Last part of a close: no map is open any more. The cleanup of unused samples may still run.
    fn forget_open_map(&mut self) {
        let drop_restored = std::mem::take(&mut self.recovery.drop_restored_recovery);
        if drop_restored || (self.doc_session.project_file.is_none() && !self.needs_recovery_copy()) {
            self.archive_restored_copy();
        }
        self.close_project();
        self.recovery.restored_recovery = None;
        self.doc_session.document = None;
        self.clear_lane_selection();
        self.invalidate_shared_base();
        self.doc_session.base_layer.guide.reset();
        self.recovery.checkpoint = None;
        self.doc_session.osu_watch.clear();
        self.doc_session.external_osu_changed = false;
        self.plugins.live_sync.on_document_changed(&self.shell.preferences, None);
        self.keysound.tap_recording_armed = false;
        self.drop_take();
        self.editor_view.selection_volume_scope = crate::SelectionVolumeScope::SelectedHits;
        keysound_session::reset_for_map(self, None);
        self.bump_view_revision();
    }

    /// Forgets the pending files no record lists. `keep` are the listed names when a job read them.
    pub(crate) fn forget_unneeded_pending(&mut self, keep: Option<BTreeSet<String>>) {
        let project_root = self.doc_session.project_root.clone();
        let Some(document) = self.doc_session.document.as_mut() else { return };
        let Some(mapset) = document.path.parent().map(Path::to_path_buf) else { return };
        // A recovery copy that can't be read may list any of them: none is forgotten.
        // The difficulty counts also when its file is gone.
        let read = || pending_in(project_root.as_deref(), &self.shell.data_root, &mapset, vec![document.path.clone()]);
        let Some(keep) = keep.or_else(read) else { return };
        document.pending.forget_all_but(&keep);
    }

    pub fn save_session(&mut self) -> Result<(), String> {
        self.write_session(None, None, None, None)
    }

    pub fn set_export_settings(&mut self, settings: ExportSettings) -> Result<(), String> {
        if self.jobs.busy {
            return Err("Wait for the current job before changing export settings.".into());
        }
        settings.checked_bytes()?;
        let doc = self.doc_session.document.as_mut().ok_or("Open a difficulty first.")?;
        doc.export_settings = Some(settings);
        self.save_export.output_review = None;
        self.bump_view_revision();
        Ok(())
    }

    pub(crate) fn session_settings(
        &self,
        saved_hits: Option<Vec<project::ProjectHit>>,
        saved_slots: Option<std::collections::BTreeMap<String, String>>,
        saved_ownership: Option<Option<project::HsCircleOwnership>>,
        saved_drum_vst: Option<Option<project::DrumVstSession>>,
    ) -> Option<project::SessionSettings> {
        let document = self.doc_session.document.as_ref()?;
        // Every session writer, including sound-set Keep, must leave the
        // last good project alone when only the compiled voices are available.
        if document.project_save_block.is_some() {
            return None;
        }
        // Until a Save the map on disk plays the old version of a sound. The project then keeps the
        // fader and effects of that one, also when an unsaved edit has a new version.
        let is_save = saved_slots.is_some();
        let on_disk = if is_save { document.composer.hitsounds() } else { &document.written };
        let mut hit_colors = crate::colors::collect_project_hit_colors(document.composer.hitsounds());
        if !is_save {
            document.unsaved_lanes.keep_saved_colors(&mut hit_colors, self.doc_session.project.as_ref().and_then(|p| p.settings.hit_colors.as_deref()));
        }
        let mut settings = project::SessionSettings {
            choke_rules: if is_save {
                document.composer.hitsounds().choke_rules().clone()
            } else {
                self.doc_session.project.as_ref().map(|p| p.settings.choke_rules.clone()).unwrap_or_default()
            },
            unanchored: saved_hits.or_else(|| self.doc_session.project.as_ref().and_then(|p| p.settings.unanchored.clone())),
            song_offset: self.editor_view.song_offset,
            song_offset_v2: Some(true),
            song_offset_v3: Some(true),
            locator_left: self.editor_view.locator_left,
            locator_right: Some(self.editor_view.locator_right),
            cycle: self.editor_view.cycle,
            zoom: Some(self.editor_view.zoom),
            row_height: Some(self.editor_view.row_height),
            active_slot: self.active_lane_slot().as_ref().map(project::lane_key),
            active_tool: Some(self.tool().command().id),
            view_start: document.composer.view_start,
            bookmarks: document
                .bookmark_override
                .then(|| document.bookmarks.items().iter().map(|mark| project::ProjectBookmark { time: mark.time.ms(), label: mark.label.clone() }).collect()),
            lane_layout: document.lane_layout.clone(),
            hidden_lanes: {
                // Recovered output rows are suppressed on open. Do not turn
                // that into a user layout edit or create a backup on every Save.
                let saved = self.doc_session.project.as_ref().and_then(|p| p.settings.hidden_lanes.as_ref());
                let items: BTreeSet<_> = document
                    .composer
                    .hitsounds()
                    .hidden_lanes()
                    .filter(|lane| !document.recovered_outputs.contains(lane) || saved.is_some_and(|s| s.contains(&project::lane_key(lane))))
                    .map(project::lane_key)
                    .collect();
                (!items.is_empty() || self.doc_session.project.as_ref().is_some_and(|p| p.has_saved_file || p.settings.hidden_lanes.is_some())).then_some(items)
            },
            hs_mode: Some(document.hs_mode),
            starter_mode: document.starter_mode,
            snap_mode: Some(document.composer.snap_mode.into()),
            hs_circle_ownership: saved_ownership.unwrap_or_else(|| self.doc_session.project.as_ref().and_then(|p| p.settings.hs_circle_ownership.clone())),
            gain_recovery: self.doc_session.project.as_ref().and_then(|p| p.settings.gain_recovery.clone()),
            unwritten: self.doc_session.project.as_ref().and_then(|p| p.settings.unwritten.clone()),
            sound_sets: self.doc_session.project.as_ref().and_then(|p| p.settings.sound_sets.clone()),
            pending_samples: self.doc_session.project.as_ref().and_then(|p| p.settings.pending_samples.clone()),
            time_signatures: Some(document.time_signatures.clone()),
            export_settings: document.export_settings.clone(),
            // A look at Export leaves the map's own file as it is.
            export_choices: document
                .export_choices
                .clone()
                .filter(|choices| *choices != Default::default() || self.doc_session.project.as_ref().is_some_and(|p| p.settings.export_choices.is_some())),
            export_index_schema: document.export_index_schema.clone(),
            lane_slots: saved_slots.or_else(|| self.doc_session.project.as_ref().and_then(|p| p.settings.lane_slots.clone())),
            drum_vst: saved_drum_vst.unwrap_or_else(|| {
                self.plugins
                    .drum_vst
                    .as_ref()
                    .map(|h| project::DrumVstSession {
                        plugin_path: h.plugin_path.clone(),
                        plugin_uid: h.plugin_uid.clone(),
                        enabled: h.is_enabled(),
                        state_b64: self.plugins.drum_vst_state_b64.clone(),
                    })
                    .or_else(|| self.plugins.drum_vst_saved.clone())
                    .or_else(|| self.doc_session.project.as_ref().and_then(|p| p.settings.drum_vst.clone()))
            }),
            // The rows go to their new lanes with the Save that writes the hits there.
            drum_map_json: if is_save { document.drum_map_json.clone() } else { document.unsaved_lanes.as_on_disk(document.drum_map_json.as_deref()) },
            drum_view_enabled: document.drum_view_enabled,
            silent_rows: document.silent_rows.to_save(),
            mixer_fx: self.mixer_fx_to_save(on_disk),
            drum_stem_path: match &self.playback.drum_stem_path {
                Some(path) => Some(path.to_string_lossy().into_owned()),
                // A project's stem that is not on this computer keeps its name.
                None => {
                    self.doc_session.project.as_ref().and_then(|p| p.settings.drum_stem_path.clone()).filter(|path| crate::project_file::is_missing_file(path))
                }
            },
            hit_colors,
            wave_gain: crate::wave_gain::saved(self.editor_view.wave_gain),
            lane_gains: self
                .playback
                .lane_gains
                .iter()
                .filter(|(_, gain)| gain.is_finite() && (**gain - 1.0).abs() >= 1e-4)
                .filter(|(sound, _)| !self.is_for_undo_only(on_disk, sound))
                .map(|(lane, gain)| (project::lane_key(lane), gain.clamp(0.0, 2.0)))
                .collect(),
            pending_overwrites: document.pending.files().filter(|f| f.overwrite).map(|f| f.name.to_ascii_lowercase()).collect(),
        };
        let project = self.doc_session.project.as_ref();
        let saved_hidden = project.and_then(|p| p.settings.hidden_lanes.as_ref());
        let always_list = project.is_some_and(|p| p.has_saved_file) || saved_hidden.is_some();
        super::export_lanes::record_choices(document, saved_hidden, always_list, on_disk, &mut settings);
        // A window close or difficulty switch must not pair an unsaved kit with the
        // previous Save's pending files and bindings. Keep the whole saved setup together.
        if !is_save && document.has_unsaved_full_kit() {
            let saved = project.map(|project| &project.settings);
            settings.drum_map_json = saved.and_then(|s| s.drum_map_json.clone());
            settings.drum_view_enabled = saved.and_then(|s| s.drum_view_enabled);
            settings.silent_rows = saved.and_then(|s| s.silent_rows.clone());
            settings.hidden_lanes = saved_hidden.cloned();
            settings.lane_layout = saved.and_then(|s| s.lane_layout.clone());
        }
        Some(settings)
    }

    pub(crate) fn write_session(
        &mut self,
        saved_hits: Option<Vec<project::ProjectHit>>,
        saved_slots: Option<std::collections::BTreeMap<String, String>>,
        saved_ownership: Option<Option<project::HsCircleOwnership>>,
        saved_drum_vst: Option<Option<project::DrumVstSession>>,
    ) -> Result<(), String> {
        let settings = self.session_settings(saved_hits, saved_slots, saved_ownership, saved_drum_vst);
        if let (Some(project), Some(settings)) = (&mut self.doc_session.project, settings) {
            project.save(settings).map_err(|e| format!("Saving session settings: {e}"))?;
        }
        Ok(())
    }

    pub fn save_preferences(&mut self) {
        self.bump_view_revision();
        if !self.shell.keep_settings_file
            && let Err(error) = self.try_save_preferences()
        {
            self.shell.error = Some(error);
        }
    }

    pub(super) fn try_save_preferences(&self) -> Result<(), String> {
        if !self.shell.persist_preferences {
            return Ok(());
        }
        if self.shell.keep_settings_file {
            return Err("The existing settings file could not be read and was left untouched.".into());
        }
        let root = &self.shell.data_root;
        let mut preferences = self.shell.preferences.clone();
        // Default Hitsounding forces Line. The file keeps the mapper's own choice.
        if preferences.default_hitsound_mode
            && let Some(own) = self.editor_view.prev_volume_line_mode
        {
            preferences.volume_lane_line_mode = own;
        }
        std::fs::create_dir_all(root)
            .map_err(|e| e.to_string())
            .and_then(|_| serde_json::to_vec_pretty(&preferences).map_err(|e| e.to_string()))
            .and_then(|bytes| dawsu_foundation::safe_write::write_new(&root.join("preferences.json"), &bytes).map_err(|e| e.to_string()))
            .map(|_| ())
    }
}

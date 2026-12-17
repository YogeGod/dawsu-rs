use super::recorded_pending;
use crate::{Application, ExportSettings, OpenSource, RecoveryOffer, keysound_session, project, recovery};
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

impl Application {
    /// Writes the last completed state, even if the live editor was interrupted mid-edit. Once
    /// it is on disk, this session's timed copy is removed, so one card is left.
    pub fn write_recovery_copy(&mut self) -> Result<Option<RecoveryOffer>, String> {
        let result = self.checkpoint.as_ref().map(|copy| copy.write(&self.data_root)).transpose();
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
        if !self.has_dirty_beatmap() {
            if self.autosave_id.is_some() || self.autosave_job.is_some() {
                self.drop_autosave();
            }
            return;
        }
        if self.autosave_job.is_none()
            && !self.busy
            && !self.is_stroke_open()
            && recovery::autosave_due(self.autosave_last, now, self.preferences.autosave_interval_secs)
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
        if self.has_dirty_beatmap() && !self.busy && !self.is_stroke_open() {
            self.start_autosave(std::time::Instant::now());
            self.finish_autosave(true);
        }
    }

    fn start_autosave(&mut self, now: std::time::Instant) {
        let Some(checkpoint) = &self.checkpoint else { return };
        let key = checkpoint.autosave_key();
        if self.autosaved_key == Some(key) {
            return;
        }
        // A failed write is tried again at the next interval, not on the next poll.
        self.autosave_last = Some(now);
        let snapshot = checkpoint.clone();
        let root = self.data_root.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        #[cfg(test)]
        let hold = self.autosave_write_hold.clone();
        let (send, rx) = mpsc::channel();
        let handle = std::thread::spawn(move || {
            let result = snapshot.write_with(&root, || {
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
        self.autosave_job = Some(recovery::AutosaveJob { cancel, rx, handle: Some(handle), generation: self.autosave_generation, key });
    }

    /// Takes the writer's answer: a new copy replaces the one before it, which is removed only
    /// now, so a valid copy is on disk at every moment.
    pub(crate) fn finish_autosave(&mut self, wait: bool) {
        let Some(job) = &self.autosave_job else { return };
        let result = if wait {
            job.rx.recv().ok()
        } else {
            match job.rx.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => None,
            }
        };
        let Some(mut job) = self.autosave_job.take() else { return };
        if let Some(handle) = job.handle.take() {
            let _ = handle.join();
        }
        if job.generation != self.autosave_generation {
            if let Some(Ok(offer)) = result {
                recovery::remove_copy(&self.data_root, &offer.id);
            }
            return;
        }
        match result {
            Some(Ok(offer)) => {
                if let Some(previous) = self.autosave_id.replace(offer.id)
                    && self.restored_recovery.as_ref() != Some(&previous)
                {
                    recovery::remove_copy(&self.data_root, &previous);
                }
                self.autosaved_key = Some(job.key);
                self.autosave_error_logged = false;
            }
            failed => {
                if !std::mem::replace(&mut self.autosave_error_logged, true) {
                    let error = match failed {
                        Some(Err(error)) => error,
                        _ => "the writer stopped.".into(),
                    };
                    self.status = format!("Could not write the recovery copy: {error}");
                    self.bump_view_revision();
                }
            }
        }
    }

    /// Cancels and waits for the timed writer, then removes this session's timed copy, also one
    /// the writer just made. A copy the mapper restored stays. Runs before sample cleanup, which
    /// keeps what a recovery copy names.
    pub(crate) fn drop_autosave(&mut self) {
        if let Some(mut job) = self.autosave_job.take() {
            job.cancel.store(true, Ordering::Relaxed);
            if let Some(handle) = job.handle.take() {
                let _ = handle.join();
            }
            while let Ok(result) = job.rx.try_recv() {
                if let Ok(offer) = result {
                    recovery::remove_copy(&self.data_root, &offer.id);
                }
            }
        }
        if let Some(id) = self.autosave_id.take()
            && self.restored_recovery.as_ref() != Some(&id)
        {
            recovery::remove_copy(&self.data_root, &id);
        }
        self.autosaved_key = None;
        self.autosave_last = None;
        self.autosave_generation += 1;
    }
    pub fn recovery_offers(&self) -> Result<Vec<RecoveryOffer>, String> {
        recovery::offers(&self.data_root)
    }
    pub fn restore_recovery(&mut self, id: &str) -> Result<(), String> {
        if self.busy || self.document.is_some() {
            return Err("Restore a recovery copy from the start screen.".into());
        }
        let path = recovery::pending_path(&self.data_root, id)?;
        self.open_now(OpenSource::Recovery(path));
        Ok(())
    }
    /// Moves a stopped session's copy to `recovery/archive/`, so its card leaves the start screen.
    pub fn discard_recovery(&mut self, id: &str) -> Result<(), String> {
        if self.busy || self.document.is_some() {
            return Err("Discard a recovery copy from the start screen.".into());
        }
        recovery::archive(&self.data_root, id)?;
        self.bump_view_revision();
        Ok(())
    }
    pub(crate) fn refresh_recovery_edit(&mut self) {
        if let (Some(copy), Some(document)) = (&mut self.checkpoint, &self.document) {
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
        self.remember_vst3_instruments();
        self.cancel_media_preview();
        self.close_sample_editor();
        self.song_cancel.store(true, Ordering::Relaxed);
        self.song_job = None;
        self.song_loading = false;
        self.pending_play_on_song = false;
        self.pending_locators = None;
        self.song_generation += 1;
        self.song = None;
        self.drum_stem_cancel.store(true, Ordering::Relaxed);
        self.drum_stem_job = None;
        self.drum_stem_loading = false;
        self.drum_stem_auto_monitor = false;
        self.drum_stem_generation += 1;
        self.drum_stem_path = None;
        self.drum_stem = None;
        self.drum_stem_waveform = None;
        self.drum_stem_wave_levels = None;
        self.monitor_stem = false;
        self.drum_vst_cancel.store(true, Ordering::Relaxed);
        self.drum_vst_job = None;
        self.drum_vst_loading = false;
        self.drum_vst_generation = self.drum_vst_generation.wrapping_add(1);
        self.async_jobs.drum_vst_load_result = None;
        self.drum_vst_saved = None;
        self.clear_live_drum_vst();
        self.unload_all_mixer_fx();
        self.waveform.clear();
        self.song_wave_levels = None;
        self.waveform_revision += 1;
        // The timed copy goes before cleanup reads the recovery copies: what it names is kept.
        self.drop_autosave();
        // A cleanup still running after a Save finishes first. One still running past the wait
        // finishes in the background, and this close cleans up nothing: the next one does.
        self.poll_sweep(true);
        let keep = if self.sweep.is_none() {
            self.start_sweep(true);
            self.poll_sweep(true).flatten()
        } else {
            None
        };
        self.forget_unneeded_pending(keep);
        self.document = None;
        self.clear_lane_selection();
        self.invalidate_shared_base();
        self.base_layer.guide.reset();
        self.checkpoint = None;
        self.osu_watch.clear();
        self.external_osu_changed = false;
        self.live_sync.on_document_changed(&self.preferences, None);
        self.tap_recording_armed = false;
        self.tap_recorded_hits.clear();
        self.selection_volume_scope = crate::SelectionVolumeScope::SelectedHits;
        keysound_session::reset_for_map(self, None);
        self.bump_view_revision();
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
        self.remember_vst3_instruments();
        self.cancel_media_preview();
        self.close_sample_editor();
        self.song_cancel.store(true, Ordering::Relaxed);
        self.song_job = None;
        self.song_loading = false;
        self.pending_play_on_song = false;
        self.pending_locators = None;
        self.song_generation += 1;
        self.song = None;
        self.drum_stem_cancel.store(true, Ordering::Relaxed);
        self.drum_stem_job = None;
        self.drum_stem_loading = false;
        self.drum_stem_auto_monitor = false;
        self.drum_stem_generation += 1;
        self.drum_stem_path = None;
        self.drum_stem = None;
        self.drum_stem_waveform = None;
        self.drum_stem_wave_levels = None;
        self.monitor_stem = false;
        self.drum_vst_cancel.store(true, Ordering::Relaxed);
        self.drum_vst_job = None;
        self.drum_vst_loading = false;
        self.drum_vst_generation = self.drum_vst_generation.wrapping_add(1);
        self.async_jobs.drum_vst_load_result = None;
        self.drum_vst_saved = None;
        self.clear_live_drum_vst();
        self.unload_all_mixer_fx();
        self.waveform.clear();
        self.song_wave_levels = None;
        self.waveform_revision += 1;
        self.drop_autosave();
        self.poll_sweep(false);
        if sweep && self.sweep.is_none() {
            self.start_sweep(true);
        }
        if self.sweep.is_some() {
            self.sweep_detached = true;
            self.busy = false;
        }
        // As `close_document` does when its sweep outlives the wait: the records on disk say
        // which pending names to keep, so the unused numbers free up.
        self.forget_unneeded_pending(None);
        self.document = None;
        self.clear_lane_selection();
        self.invalidate_shared_base();
        self.base_layer.guide.reset();
        self.checkpoint = None;
        self.osu_watch.clear();
        self.external_osu_changed = false;
        self.live_sync.on_document_changed(&self.preferences, None);
        self.tap_recording_armed = false;
        self.tap_recorded_hits.clear();
        self.selection_volume_scope = crate::SelectionVolumeScope::SelectedHits;
        keysound_session::reset_for_map(self, None);
        self.bump_view_revision();
    }

    /// Forgets the pending files no record lists. `keep` are the listed names when a job read them.
    pub(crate) fn forget_unneeded_pending(&mut self, keep: Option<BTreeSet<String>>) {
        let project_root = self.project_root.clone();
        let Some(document) = self.document.as_mut() else { return };
        let Some(mapset) = document.path.parent().map(Path::to_path_buf) else { return };
        // A recovery copy that can't be read may list any of them: none is forgotten.
        let Some(keep) = keep.or_else(|| recorded_pending(project_root.as_deref(), &self.data_root, &mapset)) else { return };
        document.pending.forget_all_but(&keep);
    }

    pub fn save_session(&mut self) -> Result<(), String> {
        self.write_session(None, None, None, None)
    }

    pub fn set_export_settings(&mut self, settings: ExportSettings) -> Result<(), String> {
        if self.busy {
            return Err("Wait for the current job before changing export settings.".into());
        }
        settings.checked_bytes()?;
        let doc = self.document.as_mut().ok_or("Open a difficulty first.")?;
        doc.export_settings = Some(settings);
        self.output_review = None;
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
        let document = self.document.as_ref()?;
        Some(project::SessionSettings {
            unanchored: saved_hits.or_else(|| self.project.as_ref().and_then(|p| p.settings.unanchored.clone())),
            song_offset: self.song_offset,
            song_offset_v2: Some(true),
            locator_left: self.locator_left,
            locator_right: Some(self.locator_right),
            cycle: self.cycle,
            zoom: Some(self.zoom),
            row_height: Some(self.row_height),
            view_start: document.composer.view_start,
            bookmarks: document
                .bookmark_override
                .then(|| document.bookmarks.items().iter().map(|mark| project::ProjectBookmark { time: mark.time.ms(), label: mark.label.clone() }).collect()),
            lane_layout: document.lane_layout.clone(),
            hidden_lanes: {
                let items: std::collections::BTreeSet<_> = document.composer.hitsounds().hidden_lanes().map(project::lane_key).collect();
                (!items.is_empty() || self.project.as_ref().is_some_and(|p| p.has_saved_file || p.settings.hidden_lanes.is_some())).then_some(items)
            },
            hs_mode: Some(document.hs_mode),
            starter_mode: document.starter_mode,
            snap_mode: Some(document.composer.snap_mode.into()),
            hs_circle_ownership: saved_ownership.unwrap_or_else(|| self.project.as_ref().and_then(|p| p.settings.hs_circle_ownership.clone())),
            gain_recovery: self.project.as_ref().and_then(|p| p.settings.gain_recovery.clone()),
            unwritten: self.project.as_ref().and_then(|p| p.settings.unwritten.clone()),
            sound_sets: self.project.as_ref().and_then(|p| p.settings.sound_sets.clone()),
            pending_samples: self.project.as_ref().and_then(|p| p.settings.pending_samples.clone()),
            time_signatures: Some(document.time_signatures.clone()),
            export_settings: document.export_settings.clone(),
            export_choices: document.export_choices.clone(),
            export_index_schema: document.export_index_schema.clone(),
            lane_slots: saved_slots.or_else(|| self.project.as_ref().and_then(|p| p.settings.lane_slots.clone())),
            drum_vst: saved_drum_vst.unwrap_or_else(|| {
                self.drum_vst
                    .as_ref()
                    .map(|h| project::DrumVstSession {
                        plugin_path: h.plugin_path.clone(),
                        plugin_uid: h.plugin_uid.clone(),
                        enabled: h.is_enabled(),
                        state_b64: self.drum_vst_state_b64.clone(),
                    })
                    .or_else(|| self.drum_vst_saved.clone())
                    .or_else(|| self.project.as_ref().and_then(|p| p.settings.drum_vst.clone()))
            }),
            drum_map_json: document.drum_map_json.clone(),
            drum_view_enabled: document.drum_view_enabled,
            mixer_fx: (!self.mixer_fx.session().is_empty()).then(|| self.mixer_fx.session().clone()),
            drum_stem_path: self.drum_stem_path.as_ref().map(|p| p.to_string_lossy().into_owned()),
            hit_colors: crate::colors::collect_project_hit_colors(document.composer.hitsounds()),
            wave_gain: crate::wave_gain::saved(self.wave_gain),
        })
    }

    pub(crate) fn write_session(
        &mut self,
        saved_hits: Option<Vec<project::ProjectHit>>,
        saved_slots: Option<std::collections::BTreeMap<String, String>>,
        saved_ownership: Option<Option<project::HsCircleOwnership>>,
        saved_drum_vst: Option<Option<project::DrumVstSession>>,
    ) -> Result<(), String> {
        let settings = self.session_settings(saved_hits, saved_slots, saved_ownership, saved_drum_vst);
        if let (Some(project), Some(settings)) = (&mut self.project, settings) {
            project.save(settings).map_err(|e| format!("Saving session settings: {e}"))?;
        }
        Ok(())
    }

    pub fn save_preferences(&mut self) {
        self.bump_view_revision();
        if !self.persist_preferences {
            return;
        }
        let root = &self.data_root;
        let result = std::fs::create_dir_all(root)
            .map_err(|e| e.to_string())
            .and_then(|_| serde_json::to_vec_pretty(&self.preferences).map_err(|e| e.to_string()))
            .and_then(|bytes| dawsu_foundation::safe_write::write_new(&root.join("preferences.json"), &bytes).map_err(|e| e.to_string()));
        if let Err(e) = result {
            self.error = Some(e);
        }
        self.bump_view_revision();
    }
}

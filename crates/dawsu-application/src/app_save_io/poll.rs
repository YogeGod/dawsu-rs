use crate::document::last_written;
use crate::{Application, DEFAULT_SONG_OFFSET_MS, JobResult, MIN_ZOOM, OpenSource, keysound_session, recovery, sample_watch, sweep};
use crate::{BeatmapSaveOutcome, SaveJob};
use dawsu_foundation::SampleIdentity;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

impl Application {
    pub fn take_audio_disconnect(&mut self) -> bool {
        std::mem::take(&mut self.async_jobs.audio_disconnected)
    }

    pub fn poll(&mut self) {
        if self.audio.as_ref().is_some_and(|audio| audio.take_stream_loss()) {
            self.async_jobs.audio_disconnected = true;
            self.bump_view_revision();
        }
        let stroke_open = self.is_stroke_open();
        if !stroke_open {
            // Edits made outside the refreshing entry points still reach the recovery checkpoint.
            self.refresh_recovery_edit();
        }
        self.autosave_recovery(std::time::Instant::now());
        self.poll_sweep(false);
        self.check_set_versions_when_read();
        self.poll_media_preview();
        self.poll_sample_editor();
        self.poll_stem_separation();
        self.poll_async_jobs();
        self.poll_preview_skin_audio();
        self.poll_keysound_cue_clips();
        self.keysound_live.drain_retired();
        self.poll_keysound_live_assets();
        let clock_snap = self.clock_snapshot();
        let midi_events =
            self.midi_recorder.poll_with_snapshot(clock_snap, self.position_ms(), self.is_playing(), self.playback_speed, std::time::Instant::now());
        if let Some(err) = self.midi_recorder.listener.last_error.take() {
            self.status = err;
            self.bump_view_revision();
        }
        if !self.busy {
            for ev in midi_events {
                self.monitor_live_midi_event(&ev);
            }
        }
        // Before main's job: its arms can return early.
        self.poll_export();
        let song_result = match self.song_job.as_ref().map(|r| r.try_recv()) {
            Some(Ok(result)) => {
                self.song_job = None;
                Some(result)
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.song_job = None;
                self.song_loading = false;
                self.pending_play_on_song = false;
                self.pending_locators = None;
                self.bump_view_revision();
                None
            }
            _ => None,
        };
        if let Some(result) = song_result {
            self.apply_song_job_result(result);
        }
        let stem_result = match self.drum_stem_job.as_ref().map(|r| r.try_recv()) {
            Some(Ok(result)) => {
                self.drum_stem_job = None;
                Some(result)
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.drum_stem_job = None;
                self.drum_stem_loading = false;
                self.drum_stem_auto_monitor = false;
                self.bump_view_revision();
                None
            }
            _ => None,
        };
        if let Some(result) = stem_result {
            self.apply_drum_stem_job_result(result);
        }
        let drum_vst_result = match self.drum_vst_job.as_ref().map(|r| r.try_recv()) {
            Some(Ok(result)) => {
                self.drum_vst_job = None;
                Some(result)
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.drum_vst_job = None;
                self.drum_vst_loading = false;
                self.set_drum_vst_unavailable_status("background load stopped");
                self.async_jobs.drum_vst_load_result = Some(Err("background load stopped".into()));
                self.bump_view_revision();
                None
            }
            _ => None,
        };
        if let Some(result) = drum_vst_result {
            self.apply_drum_vst_job_result(result);
            self.bump_view_revision();
        }
        if !self.cancel.load(Ordering::Relaxed)
            && let Some((done, total, label, unit)) = self
                .job_progress
                .as_ref()
                .and_then(|progress| progress.current.try_lock().ok().and_then(|mut c| c.take()).map(|(d, t)| (d, t, progress.label, progress.unit)))
        {
            self.status = format!("{label} {done} / {total} {unit}");
            self.bump_view_revision();
        }
        let result = match self.jobs.as_ref().map(|r| r.try_recv()) {
            Some(Ok(result)) => Some(result),
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.jobs = None;
                self.busy = self.export.cleaning_up();
                self.job_progress = None;
                self.error = Some("The background job stopped unexpectedly. Your open edits are kept.".into());
                self.bump_view_revision();
                None
            }
            _ => None,
        };
        if let Some(result) = result {
            self.job_progress = None;
            self.jobs = None;
            self.busy = self.export.cleaning_up();
            self.bump_view_revision();
            self.mapset_overview_after_job(&result);
            match result {
                JobResult::Restore(generation, path, result) => {
                    if generation == self.document_generation {
                        self.finish_restore(path, *result);
                    }
                }
                JobResult::Created(generation, request, result) => {
                    if self.document_generation == generation && Arc::ptr_eq(&request, &self.cancel) {
                        match result {
                            Ok(path) => {
                                if self.is_mapset_busy() {
                                    self.status = format!("Created {}. Open it after the current operation finishes.", path.display());
                                } else {
                                    self.request_open(path.clone());
                                    if self.jobs.is_some() || self.pending_open.as_ref() == Some(&path) {
                                        self.restore.created_path = Some(path);
                                    }
                                }
                            }
                            Err(e) => {
                                self.status = "Creation failed".into();
                                self.error = Some(e);
                            }
                        }
                    }
                }
                JobResult::Open(outgoing, keep_settings, preserve, Ok(loaded)) => {
                    let loaded = *loaded;
                    if self.document.as_ref().map(|d| d.composer.history.version()) != outgoing {
                        self.sweep_after_open = false;
                        if preserve.as_ref().is_some_and(|p| !p.forced) {
                            // The mapper started editing while an automatic reload was in flight.
                            // Never discard their new edits — surface the external-change notice.
                            self.external_osu_changed = true;
                            self.status = "Map changed on disk. Reload or keep your edits.".into();
                            return;
                        }
                        self.pending_open = Some(loaded.document.path);
                        self.status = "The outgoing difficulty changed. Review your edits before switching.".into();
                        return;
                    }
                    if keep_settings && let Err(error) = self.save_session() {
                        self.sweep_after_open = false;
                        self.error = Some(error);
                        return;
                    }
                    let path = loaded.document.path.clone();
                    let is_practice = crate::practice::is_practice_mapset_path(&path);
                    self.has_original_snapshot = loaded.snapshot_ready;
                    self.created_difficulty = self.restore.created_path.as_ref() == Some(&path);
                    self.restore = Default::default();
                    self.restore.legacy = loaded.undo_legacy == Some(true);
                    self.can_undo_revert = Arc::new(AtomicBool::new(!is_practice && loaded.undo_legacy.is_some()));
                    // The outgoing difficulty closes here. Its timed copy goes first: the names
                    // read on the open thread may include what that copy listed.
                    let had_autosave = self.autosave_id.is_some() || self.autosave_job.is_some();
                    self.drop_autosave();
                    let keep = if had_autosave { None } else { loaded.outgoing_keep };
                    self.forget_unneeded_pending(keep);
                    let mut checkpoint = (!is_practice || loaded.recovery.is_some()).then(|| recovery::Checkpoint::new(&loaded.document));
                    let restored_id = match (loaded.recovery, checkpoint.as_mut()) {
                        (Some(copy), Some(checkpoint)) => Some(copy.resume(checkpoint, &mut self.tick_overrides, self.opens + 1)),
                        _ => None,
                    };
                    self.document = Some(loaded.document);
                    self.close_sample_editor();
                    self.base_layer.guide.on_mapset_open(path.parent().map(Path::to_path_buf));
                    self.sync_shared_base_track();
                    // Reviews of the outgoing load must not match this one: history versions restart.
                    self.document_generation += 1;
                    self.opens += 1;
                    self.output_review = None;
                    self.export.clear();
                    self.pending_save_review = None;
                    self.last_endpoint_jump = None;
                    if preserve.is_none() {
                        self.selection_volume_scope = crate::SelectionVolumeScope::SelectedHits;
                    }
                    self.output_problems.clear();
                    self.output_problem_revision = None;
                    self.save_problem_review = false;
                    self.external_osu_changed = false;
                    self.sample_watch = sample_watch::Watch::default();
                    self.osu_watch.reset_for(&path);
                    self.live_sync.on_document_changed(&self.preferences, self.document.as_ref());
                    self.request_shared_base_scan(crate::base_layer::DEFAULT_LENIENCY_MS);
                    if let Some(d) = self.document.as_mut() {
                        d.composer.protect_normals = self.preferences.protect_hitnormals;
                        if let Some(keep_view) = &preserve {
                            d.composer.snap_mode = keep_view.snap_mode;
                            d.composer.snap_enabled = keep_view.snap_enabled;
                            d.composer.spacing = keep_view.spacing;
                            d.composer.history.update_external(|hits| {
                                hits.restore_hidden_lanes(keep_view.hidden_lanes.iter().cloned());
                            });
                        }
                    }
                    let keep_song = preserve.as_ref().is_some_and(|p| p.song_path == loaded.song_path && (self.song.is_some() || self.song_loading));
                    if !keep_song {
                        self.song_generation = self.document_generation;
                        self.waveform_revision += 1;
                        self.song_cancel.store(true, Ordering::Relaxed);
                        self.song_job = None;
                        self.song_loading = false;
                        self.pending_play_on_song = false;
                        self.pending_locators = None;
                        self.song = None;
                        self.waveform.clear();
                        self.song_wave_levels = None;
                        self.drum_stem_generation = self.document_generation;
                        self.drum_stem_cancel.store(true, Ordering::Relaxed);
                        self.drum_stem_job = None;
                        self.drum_stem_loading = false;
                        self.drum_stem_auto_monitor = false;
                        self.drum_stem_path = None;
                        self.drum_stem = None;
                        self.drum_stem_waveform = None;
                        self.drum_stem_wave_levels = None;
                        self.monitor_stem = false;
                    }
                    let keep_drum_vst = preserve.is_some() && self.drum_vst.is_some();
                    if !keep_drum_vst {
                        self.drum_vst_generation = self.drum_vst_generation.wrapping_add(1);
                        self.drum_vst_cancel.store(true, Ordering::Relaxed);
                        self.drum_vst_job = None;
                        self.drum_vst_loading = false;
                        self.async_jobs.drum_vst_load_result = None;
                        self.drum_vst_saved = None;
                        self.clear_live_drum_vst();
                    }
                    if preserve.is_none() {
                        keysound_session::reset_for_map(self, Some(&path));
                    }
                    self.samples = loaded.samples;
                    self.warnings = loaded.warnings;
                    self.sync_default_hitsound_mode_on_document();
                    if preserve.is_none() {
                        self.playback_speed = 1.0;
                        self.muted.clear();
                        self.solo.clear();
                        self.clear_lane_selection();
                        self.song_solo = false;
                        self.hitsounds_solo = false;
                        self.lane_gains.clear();
                        self.active_lane = 0;
                        self.restore_active_lane(None);
                    } else {
                        self.restore_active_lane(None);
                        self.reconcile_selection_after_reload();
                    }
                    let keep_mixer_fx = preserve.is_some() && !self.mixer_fx.session().is_empty();
                    if !keep_mixer_fx {
                        self.unload_all_mixer_fx();
                    }
                    if !is_practice {
                        for extra in loaded.extra_imported.iter().rev() {
                            crate::preferences::remember_recent(&mut self.preferences.recent, extra.clone());
                        }
                        crate::preferences::remember_recent(&mut self.preferences.recent, path);
                    }
                    self.project = loaded.project;
                    let settings = self.project.as_ref().map(|project| project.settings.clone()).unwrap_or_default();
                    let duration = self.duration_ms();
                    self.locator_left = settings.locator_left.clamp(0.0, duration);
                    self.locator_right = settings.locator_right.unwrap_or(duration).clamp(0.0, duration);
                    self.cycle = settings.cycle && self.locator_left != self.locator_right;
                    self.song_offset = if self.project.is_some() { settings.song_offset } else { DEFAULT_SONG_OFFSET_MS };
                    if let Some(keep_view) = &preserve {
                        self.zoom = keep_view.zoom.clamp(MIN_ZOOM, 3.0);
                        self.row_height = keep_view.row_height.clamp(20.0, 65.0);
                        self.set_view_start(keep_view.view_start.clamp(0.0, duration));
                        self.playback_speed = keep_view.playback_speed;
                        if !keep_view.was_playing {
                            self.set_playback_position(keep_view.position_ms.clamp(0.0, duration));
                        }
                    } else {
                        self.zoom = settings.zoom.unwrap_or(0.12).clamp(MIN_ZOOM, 3.0);
                        self.row_height = settings.row_height.unwrap_or(30.0).clamp(20.0, 65.0);
                        self.set_view_start(settings.view_start.clamp(0.0, duration));
                        self.wave_gain = crate::wave_gain::clamp(settings.wave_gain.unwrap_or(1.0));
                        self.set_playback_position(0.0);
                    }
                    self.cycle_changed();
                    let base_status: String = if let Some(keep_view) = &preserve {
                        keep_view.status_note.to_string()
                    } else if restored_id.is_some() {
                        "Recovery copy restored. Save the difficulty to clear the offer.".into()
                    } else if !loaded.extra_imported.is_empty() {
                        format!("Imported {} maps (others added to Recent)", loaded.extra_imported.len() + 1)
                    } else {
                        "Difficulty loaded".into()
                    };
                    let mut vst_status_note: Option<String> = None;
                    if !keep_drum_vst {
                        if let Some(saved_vst) = settings.drum_vst.clone() {
                            self.drum_vst_saved = Some(saved_vst.clone());
                            if !Path::new(&saved_vst.plugin_path).exists() {
                                vst_status_note = Some(format!("Drum VST3 unavailable: plugin not found at {}", saved_vst.plugin_path));
                            } else {
                                self.spawn_drum_vst_restore(saved_vst);
                                vst_status_note = Some("Loading drum kit…".into());
                            }
                        } else {
                            self.drum_vst_saved = None;
                            if self.drum_vst.is_some() {
                                self.clear_live_drum_vst();
                            }
                        }
                    }
                    if !keep_mixer_fx {
                        self.spawn_restore_mixer_fx_from_session(settings.mixer_fx.clone());
                    }
                    self.sync_audio();
                    if !keep_song && let Some(song_path) = loaded.song_path {
                        if settings.locator_left > duration || settings.locator_right.is_none_or(|r| r > duration) {
                            self.pending_locators =
                                Some(((self.locator_left, self.locator_right), (settings.locator_left, settings.locator_right, settings.cycle)));
                        }
                        self.spawn_song_decode(song_path);
                    }
                    if let Some(stem_path_str) = settings.drum_stem_path.clone() {
                        let stem_path = PathBuf::from(&stem_path_str);
                        if stem_path.exists() {
                            self.drum_stem_path = Some(stem_path.clone());
                            self.spawn_drum_stem_decode(stem_path, false);
                        }
                    }
                    self.status = match vst_status_note {
                        Some(note) => format!("{base_status} ({note})"),
                        None => base_status,
                    };
                    if self.sweep_detached {
                        self.status = sweep::with_note(&self.status, sweep::STILL_RUNNING);
                    }
                    if !is_practice {
                        self.save_preferences();
                    }
                    self.checkpoint = checkpoint;
                    self.restored_recovery = restored_id;
                    // The restored copy already holds this state: no timed copy until an edit.
                    if self.restored_recovery.is_some() {
                        self.autosaved_key = self.checkpoint.as_ref().map(recovery::Checkpoint::autosave_key);
                    }
                    self.ask_about_set_versions();
                    if std::mem::take(&mut self.sweep_after_open) {
                        self.start_sweep(false);
                    }
                }
                JobResult::SongReady { .. } => {
                    self.apply_song_job_result(result);
                }
                JobResult::DrumStemReady { .. } => {
                    self.apply_drum_stem_job_result(result);
                }
                JobResult::DrumVstReady { .. } => {
                    self.apply_drum_vst_job_result(result);
                }
                JobResult::Open(_, _, _, Err(e)) => {
                    if self.restore.reopening {
                        self.restore_failed_open(e);
                        return;
                    }
                    self.sweep_after_open = false;
                    self.error = Some(e);
                    self.status = "Open failed; previous document kept".into();
                    if self.sweep_detached {
                        self.status = sweep::with_note(&self.status, sweep::STILL_RUNNING);
                    }
                }
                JobResult::Review(result, diagnostics) => {
                    self.output_problems = diagnostics;
                    self.save_problem_review = false;
                    match result {
                        Ok(plan) => {
                            let (plan, copies) = *plan;
                            (self.output_review, self.output_copies) = (Some(plan), copies);
                            self.status = "Review the output before writing".into();
                        }
                        Err(e) => {
                            self.error = Some(e);
                            self.status = "Output planning stopped; no files written".into();
                        }
                    }
                }
                JobResult::SaveCheck { document_generation, version, path, hs, result, diagnostics } => {
                    if self.document_generation != document_generation
                        || !self.document.as_ref().is_some_and(|d| d.path == path && d.composer.history.version() == version && d.hs_mode == hs)
                    {
                        self.status = "The difficulty changed. Review Save again.".into();
                    } else {
                        self.output_problems = diagnostics;
                        match result {
                            Ok(plan) => {
                                let plan = *plan;
                                if !plan.plan.left_out.is_empty() {
                                    self.save_problem_review = true;
                                    self.status = "Review the moments Save leaves out".into();
                                } else {
                                    self.status = "Review Save before writing".into();
                                }
                                self.pending_save_review = Some(plan);
                            }
                            Err(_) if !self.output_problems.is_empty() => {
                                self.status = "Review problems before saving".into();
                                self.save_problem_review = true;
                            }
                            Err(error) => {
                                self.error = Some(error);
                                self.status = "Save review did not complete".into();
                            }
                        }
                    }
                }
                JobResult::Output(result) => match result {
                    Err(e) => {
                        self.export.pending_manifest = None;
                        self.publish_kept_after_failed_write();
                        if self.export.take_write(&Err(e.clone())) {
                            self.status = "Output did not complete".into();
                        } else {
                            self.error = Some(e);
                            self.status = "Output did not complete".into();
                        }
                    }
                    Ok((count, tracking_warning, published, index_schema, cleanup)) => {
                        self.export.cleanup_work = cleanup;
                        self.export.take_write(&Ok(count));
                        self.pending_published(&published, &[]);
                        // The folder watch skips the new mixes: their clips load here for a listen, with no lane and no edit.
                        self.load_published_clips(&published);
                        self.status = format!("Wrote {count} reviewed files with backups");
                        if let Some(warning) = tracking_warning {
                            self.warnings.push(warning);
                            self.status = format!("Wrote {count} reviewed files. Generate replacement could not be recorded.");
                        }
                        self.start_sweep(false);
                        if let Some(d) = self.document.as_mut() {
                            // A mix-aware write replaces the schema (an empty one clears it); `None` keeps it.
                            if let Some(schema) = index_schema {
                                d.export_index_schema = schema;
                            }
                            if let Ok(entries) = std::fs::read_dir(d.path.parent().unwrap()) {
                                let difficulties: Vec<PathBuf> = entries
                                    .filter_map(Result::ok)
                                    .map(|e| e.path())
                                    .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("osu")))
                                    .collect();
                                let hs_difficulties = difficulties.iter().filter(|p| crate::desktop_services::is_osu_hs_diff(p)).cloned().collect();
                                d.set_difficulties(difficulties, hs_difficulties);
                            }
                        }
                    }
                },
                JobResult::ExportOsz { target, result } => {
                    self.finish_export_osz(target, result);
                }
                JobResult::Save { job, result } => {
                    let SaveJob { document_generation, version, path, keysound, hs_mode, settings, project, diagnostics } = job;
                    if document_generation != self.document_generation || !self.document.as_ref().is_some_and(|d| d.path == path) {
                        return;
                    }
                    let project = project.map(|p| *p);
                    let settings = settings.map(|s| *s);
                    self.output_problems = diagnostics;
                    if project.is_some() {
                        self.project = project;
                    }
                    match result {
                        Ok(report) => {
                            let report = *report;
                            let keysound_error = keysound.and_then(|(path, revision)| {
                                if self.keysound_history.revision != revision || !self.has_dirty_keysounds() {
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
                            if self.document.as_ref().is_some_and(|d| d.path == path) {
                                if let Some(d) = self.document.as_mut()
                                    && !report.published_mixes.is_empty()
                                {
                                    d.files.extend(report.published_mixes);
                                    d.files.sort();
                                    d.files.dedup();
                                }
                                self.pending_published(&report.published_pending, &report.pending_kept);
                                // The written difficulty replaces the timed copy, before the sweep.
                                self.drop_autosave();
                            }
                            if let Some(d) = self.document.as_mut().filter(|d| d.path == path) {
                                let saved_div = report.file.value("Editor", "BeatDivisor").as_deref().and_then(crate::live_sync_ops::parse_osu_beat_divisor);
                                if self.live_sync.pending_beat_divisor.is_some() && self.live_sync.pending_beat_divisor == saved_div {
                                    self.live_sync.pending_beat_divisor = None;
                                }
                                d.file = report.file;
                                d.last_synced_sha256 = dawsu_foundation::digest::sha256_hex(d.file.original_bytes());
                                self.osu_watch.reset_for(&d.path);
                                self.external_osu_changed = false;
                                let prev_gen = self.document_generation;
                                self.document_generation += 1;
                                if let Some((cached_gen, _, _)) = &mut self.editor_volume_line
                                    && *cached_gen == prev_gen
                                {
                                    *cached_gen = self.document_generation;
                                }
                                self.export.clear();
                                d.written = last_written(&compiled, hs_mode);
                                let next = mixed.clone().unwrap_or_else(|| d.written.clone());
                                if self.preferences.live_sync_enabled && self.preferences.live_sync_direction == dawsu_live_sync::SyncDirection::Bidirectional {
                                    d.delivery.saved(&d.sync_base, &next);
                                }
                                d.sync_base = next;
                                d.left_out = report.left_out;
                                // The difficulty is written, even when a step below returns early.
                                self.checkpoint = (!crate::practice::is_practice_mapset_path(&path))
                                    .then(|| recovery::Checkpoint::after_save(d, &compiled, &drawn, mixed.as_ref(), cleaned_greenlines, hs_mode));
                                if let Some(id) = &self.restored_recovery {
                                    match recovery::archive(&self.data_root, id) {
                                        Ok(()) => self.restored_recovery = None,
                                        Err(error) => archive_error = Some(error),
                                    }
                                }
                            }
                            let with_save_warnings = |mut error: String| {
                                if let Some(reason) = &keysound_error {
                                    error.push_str(&format!("\nKeysound project was not saved: {reason}"));
                                }
                                if let Some(archive) = &archive_error {
                                    error.push_str(&format!("\nCould not archive the recovery copy: {archive}"));
                                }
                                error
                            };
                            let current = self.document.as_ref().is_some_and(|d| d.path == path && d.composer.history.version() == version);
                            let stale = "Saved the earlier revision. Newer edits are still open.";
                            let partial = |app: &mut Application, summary: String, detail: String| {
                                app.status = if current { summary } else { stale.into() };
                                let message = with_save_warnings(format!("{}\n{detail}", app.status));
                                if current && report.wrote_beatmap {
                                    app.record_beatmap_save(BeatmapSaveOutcome::Warning(message.clone()));
                                }
                                app.error = Some(message);
                            };
                            if let Some(error) = report.gain_recovery_warning {
                                partial(self, format!("Difficulty saved. {}", report.unfinished_record), error);
                                return;
                            }
                            if let (Some(mut settings), Some(project)) = (settings, self.project.as_mut()) {
                                settings.hs_circle_ownership = report.hs_circle_ownership;
                                settings.gain_recovery = project.settings.gain_recovery.clone();
                                settings.unwritten = project.settings.unwritten.clone();
                                settings.sound_sets = project.settings.sound_sets.clone();
                                if let Err(error) = project.save(settings) {
                                    partial(self, "Difficulty saved. Session settings could not be saved.".into(), format!("Saving session settings: {error}"));
                                    return;
                                }
                            }
                            let warning = (archive_error.is_some() || keysound_error.is_some()).then(|| with_save_warnings("Difficulty saved.".into()));
                            if let Some(message) = &warning {
                                self.error = Some(message.clone());
                            }
                            // The files dawsu! made that nothing plays now leave the mapset, in a job.
                            self.start_sweep(false);
                            if !current {
                                self.status = stale.into();
                                return;
                            }
                            let document = self.document.as_mut().unwrap();
                            document.composer.mark_saved();
                            let saved_version = document.composer.history.version();
                            // Marking it saved bumps the version; the Save's own warnings and edited volume line stay shown.
                            if self.output_problem_revision == Some((version, hs_mode)) {
                                self.output_problem_revision = Some((saved_version, hs_mode));
                            }
                            if let Some((cached_gen, cached_ver, _)) = &mut self.editor_volume_line
                                && *cached_gen == self.document_generation
                                && *cached_ver == version
                            {
                                *cached_ver = saved_version;
                            }
                            self.checkpoint = (!crate::practice::is_practice_mapset_path(&path))
                                .then(|| recovery::Checkpoint::after_save(document, &compiled, &drawn, mixed.as_ref(), cleaned_greenlines, hs_mode));
                            let left_out = document.left_out.len();
                            let cleaned = report.cleaned_greenlines;
                            let added = report.added_greenlines;
                            self.status = if keysound_error.is_some() && archive_error.is_some() {
                                "Difficulty saved. Keysound project was not saved. Recovery copy is still pending.".into()
                            } else if keysound_error.is_some() {
                                "Difficulty saved. Keysound project was not saved.".into()
                            } else if archive_error.is_some() {
                                "Difficulty saved. Recovery copy is still pending.".into()
                            } else {
                                let plural = |n: usize| if n == 1 { "" } else { "s" };
                                let mut parts = Vec::new();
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
                                if parts.is_empty() { "Saved with backup".into() } else { format!("Saved with backup. {}", parts.join(" ")) }
                            };
                            if report.wrote_beatmap {
                                let outcome = match warning {
                                    Some(message) => BeatmapSaveOutcome::Warning(message),
                                    None => BeatmapSaveOutcome::Clean(self.status.clone()),
                                };
                                self.record_beatmap_save(outcome);
                            }
                            if let Some(path) = self.pending_open.take()
                                && keysound_error.is_none()
                            {
                                self.open_now(OpenSource::Map(path));
                            } else {
                                self.on_live_sync_save_finished(&path, true, version);
                            }
                        }
                        Err(e) => {
                            self.error = Some(e);
                            self.status = "Save did not complete; edits kept".into();
                            self.on_live_sync_save_finished(&path, false, version);
                        }
                    }
                }
            }
        }
        self.poll_sample_folder();
        self.poll_osu_watch();
        self.poll_live_sync();
        if !self.is_stroke_open()
            && self
                .document
                .as_ref()
                .is_some_and(|d| d.composer.history.version() != self.cached_version || d.composer.listen_version != self.cached_listen_version)
        {
            self.sync_audio();
        }
        let requests = self.document.as_mut().map(|d| std::mem::take(&mut d.composer.audition_requests)).unwrap_or_default();
        if self.preferences.audition {
            for (lane, gain) in self.plan_audition_burst(&requests) {
                self.audition_lane(&lane, gain);
            }
        }
    }

    /// Deduplicates queued audition requests by resolved underlying sample and applies equal-power
    /// gain normalization (capped at `MAX_BURST_AUDITIONS`) so bulk moves across lanes never clip.
    pub(crate) fn plan_audition_burst(&self, requests: &[SampleIdentity]) -> Vec<(SampleIdentity, f32)> {
        const MAX_BURST_AUDITIONS: usize = 4;
        if requests.is_empty() {
            return Vec::new();
        }
        let hits = self.document().map(|d| d.composer.hitsounds());
        let mut seen = HashSet::new();
        let mut unique = Vec::new();
        for lane in requests {
            let vst_routed = self.drum_vst.as_ref().is_some_and(|v| v.routed_note_for(lane).is_some());
            let resolved = if vst_routed { lane.clone() } else { hits.and_then(|h| h.lane(lane)).map(|m| m.plays_as()).unwrap_or_else(|| lane.clone()) };
            if seen.insert(resolved) {
                unique.push(lane.clone());
                if unique.len() >= MAX_BURST_AUDITIONS {
                    break;
                }
            }
        }
        let gain = 1.0 / (unique.len() as f32).sqrt();
        unique.into_iter().map(|lane| (lane, gain)).collect()
    }
}

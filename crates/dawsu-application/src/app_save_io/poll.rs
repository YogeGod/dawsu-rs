use crate::document::last_written;
use crate::{Application, DEFAULT_SONG_OFFSET_MS, JobResult, MIN_ZOOM, OpenSource, keysound_session, recovery, sample_watch, sweep};
use crate::{BeatmapSaveOutcome, SaveJob, export::SavedMap};
use dawsu_foundation::SampleIdentity;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

impl Application {
    pub fn take_audio_disconnect(&mut self) -> bool {
        std::mem::take(&mut self.jobs.async_jobs.audio_disconnected)
    }

    pub fn poll(&mut self) {
        if self.playback.audio.as_ref().is_some_and(|audio| audio.take_stream_loss()) {
            self.jobs.async_jobs.audio_disconnected = true;
            self.bump_view_revision();
        }
        // Drain timestamped taps before maintenance and disk-job completions.
        let clock_snap = self.clock_snapshot();
        let midi_events = self.keysound.midi_recorder.poll_with_snapshot(
            clock_snap,
            self.position_ms(),
            self.is_playing(),
            self.playback.playback_speed,
            std::time::Instant::now(),
        );
        let routes = self
            .editor_view
            .drum_inputs
            .as_ref()
            .filter(|(generation, _)| self.editor_view.drum_row_groups.is_some() && *generation == self.document_generation())
            .map(|(_, routes)| routes);
        let selected = self.doc_session.document.as_ref().and_then(|d| d.composer.lanes.get(self.editor_view.active_lane));
        self.keysound.midi_recorder.pin_rows(routes, selected);
        if let Some(err) = self.keysound.midi_recorder.listener.last_error.take() {
            self.shell.status = err;
            self.bump_view_revision();
        }
        if !self.jobs.busy {
            for ev in midi_events {
                self.monitor_live_midi_event(&ev);
            }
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
        self.poll_mixer_write();
        self.poll_stem_separation();
        self.poll_async_jobs();
        self.poll_preview_skin_audio();
        self.poll_keysound_cue_clips();
        self.keysound.keysound_live.drain_retired();
        let _ = self.collect_retired_audio();
        self.poll_keysound_live_assets();
        // Before main's job: its arms can return early.
        self.poll_export();
        self.poll_export_on_save();
        let song_result = match self.jobs.song_job.as_ref().map(|r| r.try_recv()) {
            Some(Ok(result)) => {
                self.jobs.song_job = None;
                Some(result)
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.jobs.song_job = None;
                self.jobs.song_loading = false;
                self.jobs.pending_play_on_song = false;
                self.editor_view.pending_locators = None;
                self.bump_view_revision();
                None
            }
            _ => None,
        };
        if let Some(result) = song_result {
            self.apply_song_job_result(result);
        }
        let stem_result = match self.playback.drum_stem_job.as_ref().map(|r| r.try_recv()) {
            Some(Ok(result)) => {
                self.playback.drum_stem_job = None;
                Some(result)
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.playback.drum_stem_job = None;
                self.playback.drum_stem_loading = false;
                self.playback.drum_stem_auto_monitor = false;
                self.bump_view_revision();
                None
            }
            _ => None,
        };
        if let Some(result) = stem_result {
            self.apply_drum_stem_job_result(result);
        }
        let drum_vst_result = match self.plugins.drum_vst_job.as_ref().map(|r| r.try_recv()) {
            Some(Ok(result)) => {
                self.plugins.drum_vst_job = None;
                Some(result)
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.plugins.drum_vst_job = None;
                self.plugins.drum_vst_loading = false;
                self.set_drum_vst_unavailable_status("background load stopped");
                self.jobs.async_jobs.drum_vst_load_result = Some(Err("background load stopped".into()));
                self.bump_view_revision();
                None
            }
            _ => None,
        };
        if let Some(result) = drum_vst_result {
            self.apply_drum_vst_job_result(result);
            self.bump_view_revision();
        }
        if !self.jobs.cancel.load(Ordering::Relaxed)
            && let Some((done, total, label, unit)) = self
                .jobs
                .job_progress
                .as_ref()
                .and_then(|progress| progress.current.try_lock().ok().and_then(|mut c| c.take()).map(|(d, t)| (d, t, progress.label, progress.unit)))
        {
            self.shell.status = format!("{label} {done} / {total} {unit}");
            self.bump_view_revision();
        }
        let result = match self.jobs.jobs.as_ref().map(|r| r.try_recv()) {
            Some(Ok(result)) => Some(result),
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.jobs.jobs = None;
                self.jobs.busy = self.save_export.export.cleaning_up();
                self.jobs.job_progress = None;
                self.shell.error = Some("The background job stopped unexpectedly. Your open edits are kept.".into());
                self.wrote_after_save(Some("The write stopped unexpectedly.".into()));
                self.bump_view_revision();
                None
            }
            _ => None,
        };
        if let Some(result) = result {
            self.jobs.job_progress = None;
            self.jobs.jobs = None;
            self.jobs.busy = self.save_export.export.cleaning_up();
            self.bump_view_revision();
            self.mapset_overview_after_job(&result);
            self.mapset_peek_after_job(&result);
            match result {
                JobResult::Restore(generation, path, result) => {
                    if generation == self.doc_session.document_generation {
                        self.finish_restore(path, *result);
                    }
                }
                JobResult::Created(generation, request, result) => {
                    if self.doc_session.document_generation == generation && Arc::ptr_eq(&request, &self.jobs.cancel) {
                        match result {
                            Ok(path) => {
                                if self.is_mapset_busy() {
                                    self.shell.status = format!("Created {}. Open it after the current operation finishes.", path.display());
                                } else {
                                    self.request_open(path.clone());
                                    if self.jobs.jobs.is_some() || self.shell.pending_open.as_ref() == Some(&path) {
                                        self.doc_session.restore.created_path = Some(path);
                                    }
                                }
                            }
                            Err(e) => {
                                self.shell.status = "Creation failed".into();
                                self.shell.error = Some(e);
                            }
                        }
                    }
                }
                JobResult::Open(outgoing, keep_settings, preserve, Ok(loaded)) => {
                    let loaded = *loaded;
                    if self.doc_session.document.as_ref().map(|d| d.composer.history.version()) != outgoing {
                        self.jobs.sweep_after_open = false;
                        if preserve.as_ref().is_some_and(|p| !p.forced) {
                            // The mapper started editing while an automatic reload was in flight.
                            // Never discard their new edits — surface the external-change notice.
                            self.doc_session.external_osu_changed = true;
                            self.shell.status = "Map changed on disk. Reload or keep your edits.".into();
                            return;
                        }
                        self.shell.pending_open = Some(loaded.document.path);
                        self.shell.status = "The outgoing difficulty changed. Review your edits before switching.".into();
                        return;
                    }
                    if keep_settings && let Err(error) = self.save_session() {
                        self.jobs.sweep_after_open = false;
                        self.shell.error = Some(error);
                        return;
                    }
                    let path = loaded.document.path.clone();
                    let is_practice = crate::practice::is_practice_mapset_path(&path);
                    self.doc_session.has_original_snapshot = loaded.snapshot_ready;
                    self.doc_session.created_difficulty = self.doc_session.restore.created_path.as_ref() == Some(&path);
                    self.doc_session.restore = Default::default();
                    self.doc_session.restore.legacy = loaded.undo_legacy == Some(true);
                    self.doc_session.can_undo_revert = Arc::new(AtomicBool::new(!is_practice && loaded.undo_legacy.is_some()));
                    // The outgoing difficulty closes here. Its timed copy goes first: the names
                    // read on the open thread may include what that copy listed.
                    let had_autosave = self.recovery.autosave_id.is_some() || self.recovery.autosave_job.is_some();
                    self.drop_autosave();
                    let keep = if had_autosave { None } else { loaded.outgoing_keep };
                    self.forget_unneeded_pending(keep);
                    let mut checkpoint = (!is_practice || loaded.recovery.is_some()).then(|| recovery::Checkpoint::new(&loaded.document));
                    let restored_id = match (loaded.recovery, checkpoint.as_mut()) {
                        (Some(copy), Some(checkpoint)) => Some(copy.resume(checkpoint, &mut self.editor_view.tick_overrides, self.doc_session.opens + 1)),
                        _ => None,
                    };
                    // An external edit can reorder the sample lanes. Preserve the
                    // logical slot, not the outgoing document's row number.
                    let reload_slot = preserve.as_ref().and_then(|_| self.active_lane_slot());
                    self.doc_session.document = Some(loaded.document);
                    if let Some(document) = &mut self.doc_session.document {
                        document.silent_hitnormals = self.shell.preferences.silent_hitnormals;
                    }
                    self.close_sample_editor();
                    self.doc_session.base_layer.guide.on_mapset_open(path.parent().map(Path::to_path_buf));
                    self.sync_shared_base_track();
                    // Reviews of the outgoing load must not match this one: history versions restart.
                    self.doc_session.document_generation += 1;
                    self.doc_session.opens += 1;
                    self.save_export.output_review = None;
                    self.save_export.export.clear();
                    self.save_export.pending_save_review = None;
                    self.playback.last_endpoint_jump = None;
                    if preserve.is_none() {
                        self.editor_view.selection_volume_scope = crate::SelectionVolumeScope::SelectedHits;
                    }
                    self.save_export.output_problems.clear();
                    self.save_export.output_problem_revision = None;
                    self.save_export.save_problem_review = false;
                    self.doc_session.external_osu_changed = false;
                    self.doc_session.sample_watch = sample_watch::Watch::default();
                    self.doc_session.osu_watch.reset_for(&path);
                    self.plugins.live_sync.on_document_changed(&self.shell.preferences, self.doc_session.document.as_ref());
                    self.request_shared_base_scan(crate::base_layer::DEFAULT_LENIENCY_MS);
                    if let Some(d) = self.doc_session.document.as_mut() {
                        d.composer.protect_normals = self.shell.preferences.protect_hitnormals;
                        if let Some(keep_view) = &preserve {
                            d.composer.snap_mode = keep_view.snap_mode;
                            d.composer.snap_enabled = keep_view.snap_enabled;
                            d.composer.spacing = keep_view.spacing;
                            d.composer.history.update_external(|hits| {
                                hits.restore_hidden_lanes(keep_view.hidden_lanes.iter().cloned());
                            });
                        }
                    }
                    let keep_song =
                        preserve.as_ref().is_some_and(|p| p.song_path == loaded.song_path && (self.playback.song.is_some() || self.jobs.song_loading));
                    if !keep_song {
                        self.jobs.song_generation = self.doc_session.document_generation;
                        self.playback.waveform_revision += 1;
                        self.jobs.song_cancel.store(true, Ordering::Relaxed);
                        self.jobs.song_job = None;
                        self.jobs.song_loading = false;
                        self.jobs.pending_play_on_song = false;
                        self.editor_view.pending_locators = None;
                        self.playback.song = None;
                        self.playback.waveform.clear();
                        self.playback.song_wave_levels = None;
                        // Stem loads and clears advance independently of document switches.
                        self.playback.drum_stem_generation += 1;
                        self.playback.drum_stem_cancel.store(true, Ordering::Relaxed);
                        self.playback.drum_stem_job = None;
                        self.playback.drum_stem_loading = false;
                        self.playback.drum_stem_auto_monitor = false;
                        self.playback.drum_stem_path = None;
                        self.playback.drum_stem = None;
                        self.playback.drum_stem_waveform = None;
                        self.playback.drum_stem_wave_levels = None;
                        self.playback.monitor_stem = false;
                    }
                    let keep_drum_vst = preserve.is_some() && self.plugins.drum_vst.is_some();
                    if !keep_drum_vst {
                        self.plugins.drum_vst_generation = self.plugins.drum_vst_generation.wrapping_add(1);
                        self.plugins.drum_vst_cancel.store(true, Ordering::Relaxed);
                        self.plugins.drum_vst_job = None;
                        self.plugins.drum_vst_loading = false;
                        self.jobs.async_jobs.drum_vst_load_result = None;
                        self.plugins.drum_vst_saved = None;
                        self.clear_live_drum_vst();
                    }
                    if preserve.is_none() {
                        keysound_session::reset_for_map(self, Some(&path));
                    }
                    self.playback.samples = loaded.samples;
                    self.shell.warnings = loaded.warnings;
                    self.sync_default_hitsound_mode_on_document();
                    if preserve.is_none() {
                        self.playback.playback_speed = 1.0;
                        self.playback.muted.clear();
                        self.playback.solo.clear();
                        self.clear_lane_selection();
                        self.playback.song_solo = false;
                        self.playback.hitsounds_solo = false;
                        self.playback.lane_gains.clear();
                        self.editor_view.active_lane = 0;
                    } else {
                        self.restore_active_lane(reload_slot);
                        self.reconcile_selection_after_reload();
                    }
                    let keep_mixer_fx = preserve.is_some() && !self.plugins.mixer_fx.session().is_empty();
                    if !keep_mixer_fx {
                        self.unload_all_mixer_fx();
                    }
                    if !is_practice {
                        for extra in loaded.extra_imported.iter().rev() {
                            crate::preferences::remember_recent(&mut self.shell.preferences.recent, extra.clone());
                        }
                        crate::preferences::remember_recent(&mut self.shell.preferences.recent, path);
                    }
                    self.doc_session.project = loaded.project;
                    let settings = self.doc_session.project.as_ref().map(|project| project.settings.clone()).unwrap_or_default();
                    if preserve.is_none() {
                        self.restore_active_lane(settings.active_slot.as_deref().and_then(crate::project::lane_identity));
                        if let Some(id) = settings.active_tool.as_deref()
                            && let Some(tool) = dawsu_editor::tools::ToolKind::ALL.into_iter().find(|t| t.command().id == id)
                            && tool != self.tool()
                        {
                            self.set_tool(tool);
                        }
                        for (key, gain) in &settings.lane_gains {
                            if gain.is_finite()
                                && let Some(lane) = crate::project::lane_identity(key)
                            {
                                let clamped = gain.clamp(0.0, 2.0);
                                if (clamped - 1.0).abs() >= 1e-4 {
                                    self.playback.lane_gains.insert(lane, clamped);
                                }
                            }
                        }
                    }
                    let duration = self.duration_ms();
                    // Until decoding finishes, duration only reflects the last
                    // object (two seconds on an empty hitsound difficulty).
                    let view_limit = if !keep_song && loaded.song_path.is_some() { duration.max(600_000.) * 10. } else { duration };
                    self.editor_view.locator_left = settings.locator_left.clamp(0.0, duration);
                    self.editor_view.locator_right = settings.locator_right.unwrap_or(duration).clamp(0.0, duration);
                    self.editor_view.cycle = settings.cycle && self.editor_view.locator_left != self.editor_view.locator_right;
                    self.editor_view.song_offset = if self.doc_session.project.is_some() { settings.song_offset } else { DEFAULT_SONG_OFFSET_MS };
                    if let Some(keep_view) = &preserve {
                        self.editor_view.zoom = keep_view.zoom.clamp(MIN_ZOOM, 20.0);
                        self.editor_view.row_height = keep_view.row_height.clamp(20.0, 65.0);
                        self.set_view_start(keep_view.view_start.clamp(-1000.0, view_limit));
                        self.playback.playback_speed = keep_view.playback_speed;
                        if !keep_view.was_playing {
                            self.set_playback_position(keep_view.position_ms.clamp(0.0, duration));
                        }
                    } else {
                        self.editor_view.zoom = settings.zoom.unwrap_or(0.2).clamp(MIN_ZOOM, 20.0);
                        self.editor_view.row_height = settings.row_height.unwrap_or(30.0).clamp(20.0, 65.0);
                        // Only a new timeline starts one second before its first hit.
                        let start = if settings.zoom.is_none() && settings.view_start == 0.0 {
                            self.document()
                                .and_then(|d| {
                                    d.composer.hitsounds().moments().iter().filter(|m| m.hits().next().is_some()).map(|m| m.time().ms()).min_by(f64::total_cmp)
                                })
                                .map_or(0.0, |time| time - 1000.0)
                        } else {
                            settings.view_start
                        };
                        self.set_view_start(start.clamp(-1000.0, view_limit));
                        self.editor_view.wave_gain = crate::wave_gain::clamp(settings.wave_gain.unwrap_or(1.0));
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
                            self.plugins.drum_vst_saved = Some(saved_vst.clone());
                            let path = Path::new(&saved_vst.plugin_path);
                            if !path.is_absolute() || !path.exists() {
                                vst_status_note = Some(format!("Drum VST3 unavailable: plugin not found at {}", saved_vst.plugin_path));
                            } else {
                                self.spawn_drum_vst_restore(saved_vst);
                                vst_status_note = Some("Loading drum kit…".into());
                            }
                        } else {
                            self.plugins.drum_vst_saved = None;
                            if self.plugins.drum_vst.is_some() {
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
                            self.editor_view.pending_locators = Some((
                                (self.editor_view.locator_left, self.editor_view.locator_right),
                                (settings.locator_left, settings.locator_right, settings.cycle),
                            ));
                        }
                        self.spawn_song_decode(song_path);
                    }
                    if let Some(stem_path) = loaded.stem_path
                        && self.playback.drum_stem_path.as_ref() != Some(&stem_path)
                    {
                        self.playback.drum_stem_path = Some(stem_path.clone());
                        self.spawn_drum_stem_decode(stem_path, false);
                    }
                    self.shell.status = match vst_status_note {
                        Some(note) => format!("{base_status} ({note})"),
                        None => base_status,
                    };
                    if self.jobs.sweep_detached {
                        self.shell.status = sweep::with_note(&self.shell.status, sweep::STILL_RUNNING);
                    }
                    if !is_practice {
                        self.save_preferences();
                    }
                    self.recovery.checkpoint = checkpoint;
                    self.recovery.restored_recovery = restored_id;
                    // The restored copy already holds this state: no timed copy until an edit.
                    if self.recovery.restored_recovery.is_some() {
                        self.recovery.autosaved_key = self.recovery.checkpoint.as_ref().map(recovery::Checkpoint::autosave_key);
                    }
                    self.ask_about_set_versions();
                    if std::mem::take(&mut self.jobs.sweep_after_open) {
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
                    if self.doc_session.restore.reopening {
                        self.restore_failed_open(e);
                        return;
                    }
                    self.jobs.sweep_after_open = false;
                    self.shell.error = Some(e);
                    self.shell.status = "Open failed; previous document kept".into();
                    if self.jobs.sweep_detached {
                        self.shell.status = sweep::with_note(&self.shell.status, sweep::STILL_RUNNING);
                    }
                }
                JobResult::Review(result, diagnostics) => {
                    self.save_export.output_problems = diagnostics;
                    self.save_export.save_problem_review = false;
                    match result {
                        Ok(plan) => {
                            let (plan, copies) = *plan;
                            (self.save_export.output_review, self.save_export.output_copies) = (Some(plan), copies);
                            self.shell.status = "Review the output before writing".into();
                        }
                        Err(e) => {
                            self.shell.error = Some(e);
                            self.shell.status = "Output planning stopped; no files written".into();
                        }
                    }
                }
                JobResult::SaveCheck { document_generation, version, path, hs, result, diagnostics } => {
                    if self.doc_session.document_generation != document_generation
                        || !self.doc_session.document.as_ref().is_some_and(|d| d.path == path && d.composer.history.version() == version && d.hs_mode == hs)
                    {
                        let text = "The difficulty changed. Review Save again.";
                        self.shell.status = result.map_or_else(|_| text.into(), |plan| self.save_ended(plan.then_export, text));
                    } else {
                        self.save_export.output_problems = diagnostics;
                        match result {
                            Ok(plan) => {
                                let plan = *plan;
                                if !plan.plan.left_out.is_empty() {
                                    self.save_export.save_problem_review = true;
                                    self.shell.status = "Review the moments Save leaves out".into();
                                } else {
                                    self.shell.status = "Review Save before writing".into();
                                }
                                self.save_export.pending_save_review = Some(plan);
                            }
                            Err(_) if !self.save_export.output_problems.is_empty() => {
                                self.shell.status = "Review problems before saving".into();
                                self.save_export.save_problem_review = true;
                            }
                            Err(error) => {
                                self.shell.error = Some(error);
                                self.shell.status = "Save review did not complete".into();
                            }
                        }
                    }
                }
                JobResult::Output(result) => match result {
                    Err(e) => {
                        self.save_export.export.pending_manifest = None;
                        self.save_export.export.exported = None;
                        self.publish_kept_after_failed_write();
                        self.shell.status = "Output did not complete".into();
                        if !self.save_export.export.take_write(&Err(e.clone())) {
                            self.shell.error = Some(e.clone());
                        }
                        self.wrote_after_save(Some(e));
                    }
                    Ok((count, tracking_warning, published, index_schema, cleanup)) => {
                        self.save_export.export.cleanup_work = cleanup;
                        self.save_export.export.take_write(&Ok(count));
                        self.pending_published(&published, &[]);
                        // The folder watch skips the new mixes: their clips load here for a listen, with no lane and no edit.
                        self.load_published_clips(&published);
                        match self.save_export.export.exported.take() {
                            Some(exported) => self.record_output_save(exported.message()),
                            None => self.shell.status = format!("Wrote {count} reviewed files with backups"),
                        }
                        if let Some(warning) = tracking_warning {
                            self.shell.warnings.push(warning);
                            self.shell.status = format!("Wrote {count} reviewed files. Generate replacement could not be recorded.");
                        }
                        self.start_sweep(false);
                        if let Some(d) = self.doc_session.document.as_mut() {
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
                        self.wrote_after_save(None);
                    }
                },
                JobResult::ExportOsz { target, result } => {
                    self.finish_export_osz(target, result);
                }
                JobResult::Save { job, result } => {
                    let SaveJob { document_generation, version, path, then_export, keysound, hs_mode, settings, project, diagnostics } = job;
                    if document_generation != self.doc_session.document_generation || !self.doc_session.document.as_ref().is_some_and(|d| d.path == path) {
                        return;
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
                                    d.files.extend(report.published_mixes);
                                    d.files.sort();
                                    d.files.dedup();
                                }
                                self.pending_published(&report.published_pending, &report.pending_kept);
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
                                self.save_export.export.clear();
                                d.written = last_written(&compiled, hs_mode);
                                let next = mixed.clone().unwrap_or_else(|| d.written.clone());
                                if self.shell.preferences.live_sync_enabled
                                    && self.shell.preferences.live_sync_direction == dawsu_live_sync::SyncDirection::Bidirectional
                                {
                                    d.delivery.saved(&d.sync_base, &next);
                                }
                                d.sync_base = next;
                                d.left_out = report.left_out;
                                d.silent_hitnormals = report.silent_hitnormals;
                                // The difficulty is written, even when a step below returns early.
                                self.recovery.checkpoint = (!crate::practice::is_practice_mapset_path(&path))
                                    .then(|| recovery::Checkpoint::after_save(d, &compiled, &drawn, mixed.as_ref(), cleaned_greenlines, hs_mode));
                                if let Some(id) = &self.recovery.restored_recovery {
                                    match recovery::archive(&self.shell.data_root, id) {
                                        Ok(()) => self.recovery.restored_recovery = None,
                                        Err(error) => archive_error = Some(error),
                                    }
                                }
                            }
                            let exports = then_export.by_hand && self.export_on_save();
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
                                return;
                            }
                            if let (Some(mut settings), Some(project)) = (settings, self.doc_session.project.as_mut()) {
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
                                return;
                            }
                            let document = self.doc_session.document.as_mut().unwrap();
                            document.composer.mark_saved();
                            let saved_version = document.composer.history.version();
                            // Marking it saved bumps the version; the Save's own warnings stay shown.
                            if self.save_export.output_problem_revision == Some((version, hs_mode)) {
                                self.save_export.output_problem_revision = Some((saved_version, hs_mode));
                            }
                            self.recovery.checkpoint = (!crate::practice::is_practice_mapset_path(&path))
                                .then(|| recovery::Checkpoint::after_save(document, &compiled, &drawn, mixed.as_ref(), cleaned_greenlines, hs_mode));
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
                                        return;
                                    }
                                    Some(Err(reason)) => parts.push(format!("Not exported: {reason}")),
                                    None => {}
                                }
                                if parts.is_empty() { "Saved with backup".into() } else { format!("Saved with backup. {}", parts.join(" ")) }
                            };
                            if report.wrote_beatmap {
                                let outcome = match warning {
                                    Some(message) => BeatmapSaveOutcome::Warning(message),
                                    None => BeatmapSaveOutcome::Clean(self.shell.status.clone()),
                                };
                                self.record_beatmap_save(outcome);
                            }
                            if let Some(path) = self.shell.pending_open.take()
                                && keysound_error.is_none()
                            {
                                self.open_now(OpenSource::Map(path));
                            } else {
                                self.on_live_sync_save_finished(&path, true, version);
                            }
                        }
                        Err(e) => {
                            self.shell.error = Some(self.save_ended(then_export, &e));
                            self.shell.status = "Save did not complete; edits kept".into();
                            self.on_live_sync_save_finished(&path, false, version);
                        }
                    }
                }
            }
        }
        self.poll_sample_folder();
        self.poll_osu_watch();
        self.poll_live_sync();
        // While paused, audition requests below still play immediately. Build
        // the song schedule once at playback start, using the latest edit.
        if self.is_playing() {
            self.sync_edited_schedule();
        }
        let requests = self.doc_session.document.as_mut().map(|d| std::mem::take(&mut d.composer.audition_requests)).unwrap_or_default();
        if self.shell.preferences.audition {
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
            let vst_routed = self.plugins.drum_vst.as_ref().is_some_and(|v| v.routed_note_for(lane).is_some());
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

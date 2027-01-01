use crate::async_jobs::try_take_channel;
use crate::project_file::moved::is_same_path;
use crate::{Application, DEFAULT_SONG_OFFSET_MS, JobResult, MIN_ZOOM, keysound_session, recovery, sample_watch, sweep};
use dawsu_audio_instruments::MidiInputEvent;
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
        for ev in midi_events {
            // A key let go during a job still ends its note.
            if !self.jobs.busy || !matches!(ev, MidiInputEvent::NoteOn { velocity: 1.., .. }) {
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
        self.poll_song_listen();
        self.poll_sample_editor();
        self.poll_mixer_write();
        self.poll_stem_separation();
        self.poll_async_jobs();
        self.poll_preview_skin_audio();
        crate::keysound_session::reference::poll(self);
        self.poll_keysound_cue_clips();
        self.keysound.keysound_live.drain_retired();
        let _ = self.collect_retired_audio();
        self.poll_keysound_live_assets();
        // Before main's job: its arms can return early.
        self.poll_export();
        self.poll_export_on_save();
        self.poll_cut_off();
        match try_take_channel(&mut self.jobs.song_job) {
            Some(Ok(result)) => self.apply_song_job_result(result),
            Some(Err(())) => {
                self.jobs.song_loading = false;
                self.jobs.pending_play_on_song = false;
                self.editor_view.pending_locators = None;
                self.switched_song_settled();
                self.bump_view_revision();
            }
            None => {}
        }
        match try_take_channel(&mut self.playback.drum_stem_job) {
            Some(Ok(result)) => self.apply_drum_stem_job_result(result),
            Some(Err(())) => {
                self.playback.drum_stem_loading = false;
                self.playback.drum_stem_auto_monitor = false;
                self.bump_view_revision();
            }
            None => {}
        }
        match try_take_channel(&mut self.plugins.drum_vst_job) {
            Some(Ok(result)) => {
                self.apply_drum_vst_job_result(result);
                self.bump_view_revision();
            }
            Some(Err(())) => {
                self.plugins.drum_vst_loading = false;
                self.set_drum_vst_unavailable_status("background load stopped");
                self.jobs.async_jobs.drum_vst_load_result = Some(Err("background load stopped".into()));
                self.bump_view_revision();
            }
            None => {}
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
                if let Some(doc) = &mut self.doc_session.document {
                    doc.unsaved_lanes.save_stopped();
                }
                self.jobs.jobs = None;
                self.jobs.busy = self.save_export.export.cleaning_up();
                self.jobs.job_progress = None;
                self.shell.error = Some("The background job stopped unexpectedly. Your open edits are kept.".into());
                self.wrote_after_save(Some("The write stopped unexpectedly.".into()));
                self.project_open_stopped();
                self.doc_session.switch = None;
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
                                    // Before the open, which does not ask about a map that was just made.
                                    self.doc_session.restore.created_path = Some(path.clone());
                                    self.request_open(path.clone());
                                    if self.jobs.jobs.is_none() && self.shell.pending_open.as_ref() != Some(&path) {
                                        self.doc_session.restore.created_path = None;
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
                    let mut loaded = *loaded;
                    let moved = std::mem::take(&mut loaded.moved);
                    // The session of the open difficulty can have moved along: written again, it would
                    // come back under the old name.
                    let session_moved = self.records_moved(&loaded.document.path, &moved);
                    // A reload keeps the keysounds, unless another difficulty has this name now.
                    let name_taken = moved.maps.iter().any(|(_, new)| is_same_path(new, &loaded.document.path));
                    let same = self.is_open_difficulty(&loaded.document.path, &moved);
                    if !same {
                        // Played since dawsu! asked, or while this one loaded.
                        self.place_take_before_leaving();
                    }
                    let now = self.outgoing_edits();
                    let drew_notes = now.map(|e| e.keysounds) != outgoing.map(|e| e.keysounds) && self.has_dirty_keysounds();
                    let drew_hits = now.map(|e| e.hits) != outgoing.map(|e| e.hits);
                    if drew_hits || drew_notes && (preserve.is_none() || name_taken) || !same && self.take_waits() {
                        self.jobs.sweep_after_open = false;
                        if preserve.as_ref().is_some_and(|p| !p.forced) {
                            // The mapper started editing while an automatic reload was in flight.
                            // Never discard their new edits — surface the external-change notice.
                            self.doc_session.external_osu_changed = true;
                            self.shell.status = "Map changed on disk. Reload or keep your edits.".into();
                            return;
                        }
                        self.put_off_open(loaded);
                        return;
                    }
                    if keep_settings
                        && !session_moved
                        && let Err(error) = self.save_session()
                    {
                        self.jobs.sweep_after_open = false;
                        if !self.give_up_open(loaded, &error) {
                            self.shell.error = Some(error);
                        }
                        return;
                    }
                    let path = loaded.document.path.clone();
                    // Another difficulty has this name now, with its own lanes and keysounds.
                    let preserve = preserve.filter(|_| !name_taken);
                    let is_practice = crate::practice::is_practice_mapset_path(&path);
                    self.carry_copied_hits(&mut loaded.document, loaded.song_path.as_deref(), &moved.maps);
                    self.doc_session.has_original_snapshot = loaded.snapshot_ready;
                    self.doc_session.created_difficulty = self.doc_session.restore.created_path.as_ref() == Some(&path);
                    self.doc_session.restore.start_over();
                    self.doc_session.restore.legacy = loaded.undo_legacy == Some(true);
                    self.doc_session.can_undo_revert = Arc::new(AtomicBool::new(!is_practice && loaded.undo_legacy.is_some()));
                    // The outgoing difficulty closes here. Its timed copy goes first: the names
                    // read on the open thread may include what that copy listed.
                    let had_autosave = self.recovery.autosave_id.is_some() || self.recovery.autosave_job.is_some();
                    self.drop_autosave();
                    let drop_restored = std::mem::take(&mut self.recovery.drop_restored_recovery);
                    let keep_restored_on_reload = preserve.as_ref().is_some_and(|p| !p.forced || self.has_dirty_keysounds());
                    let outgoing_clean = self.doc_session.project_file.is_none() && !self.needs_recovery_copy();
                    let had_restored = self.recovery.restored_recovery.is_some();
                    if !keep_restored_on_reload && (drop_restored || outgoing_clean) {
                        self.archive_restored_copy();
                    }
                    let archived_restored = had_restored && self.recovery.restored_recovery.is_none();
                    let keep = if had_autosave || archived_restored { None } else { loaded.outgoing_keep };
                    self.forget_unneeded_pending(keep);
                    self.enter_project(loaded.belongs);
                    let mut checkpoint = (!is_practice || loaded.recovery.is_some()).then(|| recovery::Checkpoint::new(&loaded.document));
                    let unsaved_keysounds = loaded.recovery.as_ref().and_then(recovery::RecoveryCopy::unsaved_keysounds);
                    let mut restored_id = match (loaded.recovery, checkpoint.as_mut()) {
                        (Some(copy), Some(checkpoint)) => Some(copy.resume(checkpoint, &mut self.editor_view.tick_overrides, self.doc_session.opens + 1)),
                        _ => None,
                    };
                    // An external edit can reorder the sample lanes. Preserve the
                    // logical slot, not the outgoing document's row number.
                    let reload_slot = preserve.as_ref().and_then(|_| self.active_lane_slot());
                    let passage = if preserve.is_none() && !same { self.take_passage(&path, loaded.song_path.as_deref()) } else { None };
                    self.doc_session.document = Some(loaded.document);
                    let silent_hitnormals = self.silent_hitnormals();
                    if let Some(document) = &mut self.doc_session.document {
                        document.silent_hitnormals = silent_hitnormals;
                    }
                    self.editor_view.hit_tail = None;
                    self.editor_view.cutoff = None;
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
                    self.save_export.old_output_problems = false;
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
                            // A lane that only this load found, or checked again, stays as it left it.
                            let hits = d.composer.hitsounds();
                            let new =
                                hits.lanes().iter().map(|lane| &lane.identity).filter(|lane| hits.is_lane_hidden(lane) && !keep_view.lanes.contains(lane));
                            let hidden: Vec<_> = keep_view.hidden_lanes.iter().chain(new).cloned().collect();
                            d.composer.history.update_external(|hits| {
                                hits.restore_hidden_lanes(hidden.iter().cloned());
                                for lane in &keep_view.hidden_by_hand {
                                    if hits.lane_slot(lane).is_none() && hits.is_lane_hidden(lane) {
                                        hits.hide_lane_by_hand(lane);
                                    }
                                }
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
                        self.jobs.switched_song_ms = None;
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
                    if !same {
                        self.drop_take();
                    }
                    self.shell.warnings = loaded.warnings;
                    if preserve.is_none() {
                        keysound_session::reset_for_map(self, Some(&path));
                    }
                    self.playback.samples = loaded.samples;
                    self.playback.drum_sounds = loaded.drum_sounds;
                    if unsaved_keysounds.is_some_and(|saved| !keysound_session::restore_unsaved_keysounds(self, &saved)) {
                        restored_id = None;
                    }
                    self.shell.opened = Some(loaded.note);
                    self.shell.notices = moved.notices;
                    if let Some(error) = preserve.as_ref().and_then(|p| p.unsaved_session.as_ref()) {
                        self.shell.warnings.push(format!("The session could not be saved before the reload: {error}"));
                    }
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
                        self.remember_opened(path);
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
                        let recent: Vec<_> = self.shell.preferences.recent.iter().map(|path| crate::preferences::recent_key(path)).collect();
                        let imported = loaded.extra_imported.len() + 1;
                        let kept = 1 + loaded.extra_imported.iter().filter(|path| recent.contains(&crate::preferences::recent_key(path))).count();
                        if kept < imported {
                            format!("Imported {imported} maps. Recent keeps {kept} of them.")
                        } else {
                            format!("Imported {imported} maps (others added to Recent)")
                        }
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
                    if let Some(passage) = passage {
                        self.land_on(passage);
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
                    // The restored copy already holds this state: no timed copy until an edit.
                    if restored_id.is_some() {
                        self.recovery.autosaved_key = self.autosave_key();
                    }
                    // A reload keeps the restored keysounds, so their copy still goes away at Save.
                    if preserve.as_ref().is_none_or(|p| p.forced && !self.has_dirty_keysounds()) {
                        self.recovery.restored_recovery = restored_id;
                    }
                    self.project_difficulty_opened();
                    self.cut_off_on_open(loaded.cut_off);
                    self.ask_about_set_versions();
                    // Its session is the answer: with one, the next open does not ask again.
                    if moved.starts_new
                        && let Err(error) = self.save_session()
                    {
                        self.shell.warnings.push(error);
                    }
                    self.restore_save_warnings(loaded.checked_save);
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
                JobResult::Open(_, _, _, Err(failed)) => {
                    let Some(e) = self.project_open_failed(failed) else { return };
                    self.doc_session.switch = None;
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
                    self.save_export.old_output_problems = false;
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
                    // A normal Save can also stop to ask about hits that would be left out.
                    if let Some(doc) = &mut self.doc_session.document {
                        doc.unsaved_lanes.save_stopped();
                    }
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
                                self.show_notice_after(&error);
                                self.shell.error = Some(error);
                                self.shell.status = "Save review did not complete".into();
                            }
                        }
                    }
                }
                JobResult::Output(result) => match result {
                    Err(e) => {
                        (self.save_export.export.exported, self.save_export.then) = (None, None);
                        self.publish_kept_after_failed_write();
                        self.shell.status = "Output did not complete".into();
                        if !self.save_export.export.take_write(&Err(e.clone())) {
                            self.shell.error = Some(e.clone());
                        }
                        self.wrote_after_save(Some(e.clone()));
                        self.look_after_refusal(&e, self.open_folder());
                    }
                    Ok((count, tracking_warning, published, index_schema, cleanup)) => {
                        self.save_export.export.cleanup_work = cleanup;
                        self.save_export.export.take_write(&Ok(count));
                        self.note_exported_lanes(&published);
                        let published: Vec<_> = published.into_iter().map(|file| file.name).collect();
                        self.pending_published(&published, &[]);
                        // The folder watch skips the new mixes: their clips load here for a listen, with no lane and no edit.
                        self.load_published_clips(&published);
                        let cycle = match self.save_export.export.exported.take() {
                            Some((exported, range)) => {
                                self.exported(exported.message());
                                range.is_some()
                            }
                            None => {
                                self.shell.status = format!("Wrote {count} reviewed files with backups");
                                false
                            }
                        };
                        if let Some(warning) = tracking_warning {
                            self.shell.warnings.push(warning);
                            self.shell.status = format!("Wrote {count} reviewed files. Generate replacement could not be recorded.");
                        }
                        if !cycle {
                            self.start_sweep(false);
                        }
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
                JobResult::CutOff(job) => self.finish_cut_off(*job),
                JobResult::ExportOsz { target, result } => {
                    self.finish_export_osz(target, result);
                }
                JobResult::Save { job, result } => {
                    let done = self.finish_save(job, result);
                    self.project_save_wrote(done);
                    if !done {
                        self.settle_then();
                    }
                }
            }
        }
        self.poll_sample_folder();
        self.poll_osu_watch();
        self.poll_live_sync();
        self.poll_project();
        self.poll_then();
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

//! `Application` Export preview, listening, run, polling, and background worker actions.

use super::slot::{ExportPreview, ExportStatus, PendingManifestCommit, Running};
use super::{ExportChoices, ExportOptions, ExportWriteMode, PreviewOrigin, Stale, transaction, volume_curves};
use crate::{Application, export_manifest, output};
use dawsu_hitsounding::index_packing::AdditionOnlyNormal;
use dawsu_hitsounding::tick_render::TickPolicy;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};

impl Application {
    /// Previews one Export target difficulty's planned hitsounds over the song without writing files.
    pub fn listen_export_target(&mut self, target_path: &std::path::Path) -> Result<(), String> {
        let (sounds, midi_cues) = self.export_target_cues(target_path)?;
        if let Some(vst) = &self.plugins.drum_vst {
            vst.set_schedule(midi_cues);
        }
        if let Some(a) = &self.playback.audio {
            a.load_at_speed(self.active_song_clip(), sounds, self.playback.playback_speed);
            a.gains(self.playback_song_gain(), self.shell.preferences.master_gain);
            a.hitsound_gain(self.playback_hitsound_gain());
        }
        self.jobs.async_jobs.mapset_overview.playback.export_preview = true;
        self.play_from(self.position_ms());
        Ok(())
    }

    /// The audio and drum VST MIDI cues of one Export target as the written file sounds
    /// (`cue_schedule::build_export_preview_cues`), with the preview's staged sample mixes first.
    pub(super) fn export_target_cues(
        &self,
        target_path: &std::path::Path,
    ) -> Result<(Vec<dawsu_audio::ScheduledSound>, Vec<crate::drum_vst::DrumMidiCue>), String> {
        let targets = self.export_targets();
        let canonical_target =
            targets.into_iter().find(|p| p == target_path).ok_or_else(|| "Choose a target difficulty in this mapset to preview.".to_string())?;
        let osu = if let Some(planned) = self.save_export.export.preview.as_ref().and_then(|p| p.plan.files.iter().find(|f| f.path == canonical_target)) {
            planned.file.clone()
        } else {
            let bytes = std::fs::read(&canonical_target).map_err(|e| e.to_string())?;
            dawsu_osu_format::OsuFile::read(bytes).file
        };
        let folder_files = self.doc_session.document.as_ref().map(|d| d.files.clone()).unwrap_or_default();
        let hits = match dawsu_hitsounding::decompile(&osu, &folder_files, &|| false, &mut |_, _| {}) {
            dawsu_hitsounding::Decompiled::Done(h) => h,
            other => return Err(crate::refusals::open(&other)),
        };
        let mut staged_clips: std::collections::HashMap<String, Arc<dawsu_audio::AudioClip>> = std::collections::HashMap::new();
        if let Some(preview) = self.save_export.export.preview.as_ref() {
            for mix in preview.plan.mixes.iter().chain(preview.plan.pending.iter()) {
                if let Some(name) = mix.path.file_name().and_then(|n| n.to_str()) {
                    staged_clips.insert(name.to_ascii_lowercase(), Arc::new(mix.clip()));
                }
            }
        }
        Ok(crate::app_playback::cue_schedule::build_export_preview_cues(self, &hits, |id| {
            let staged = match id {
                dawsu_foundation::SampleIdentity::File(name) => staged_clips.get(&name.to_ascii_lowercase()).cloned(),
                _ => None,
            };
            staged.or_else(|| self.playback.samples.get(id).cloned())
        }))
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
        let left_out = targets
            .iter()
            .filter(|path| !options.targets.contains(path))
            .filter_map(|path| path.file_name().map(|name| name.to_string_lossy().into_owned()))
            .collect();
        if let Some(document) = self.doc_session.document.as_mut() {
            document.export_choices = Some(ExportChoices {
                left_out,
                match_within: options.copy.leniency,
                copy_volumes: options.copy.copy_volumes,
                base: options.base,
                slider_audio: options.slider_audio,
                later_wins: options.copy.collision_policy == dawsu_hitsounding::copy::CopyCollisionPolicy::LaterWins,
                mix_format: options.mix_format,
                slider_end_mute: options.copy.slider_end_mute.clone(),
                fallback_sound: options.copy.fallback_sound,
                auto_fix_staged_mixes: options.auto_fix_staged_mixes,
                write_mode: options.write_mode,
                single_format: options.single_format,
                addition_only_normal: options.addition_only_normal,
                tick_policy: options.tick_policy,
                allow_schema_growth: options.allow_schema_growth,
                auto_cleanup_stale: options.auto_cleanup_stale,
                take_over_samples: options.take_over_samples,
                apply_volume_envelope: options.apply_volume_envelope,
            });
        }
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
        self.staleness(preview).is_none()
    }

    fn staleness(&self, preview: &ExportPreview) -> Option<Stale> {
        let document = self.doc_session.document.as_ref().filter(|d| {
            preview.origin == PreviewOrigin::Export
                && preview.generation == self.doc_session.document_generation
                && d.path == preview.plan.source
                && d.composer.history.version() == preview.plan.version
                && d.hs_mode == preview.hs_mode
                && self.shell.preferences.clean_redundant_greenlines == preview.clean_redundant_greenlines
        });
        match document {
            None => Some(Stale::Map),
            // Merge settings change only what the base difficulty writes; Copy does not use them yet.
            Some(d) if preview.plan.generated.is_some() && d.export_settings != preview.settings => Some(Stale::MergeSettings),
            Some(_) => None,
        }
    }

    pub fn export_status(&self) -> ExportStatus<'_> {
        let slot = &self.save_export.export;
        ExportStatus {
            requested: (slot.last_id > 0).then_some(slot.last_id),
            preview: slot.preview.as_ref(),
            stale: slot.preview.as_ref().is_some_and(|preview| !self.preview_is_current(preview)),
            stale_reason: slot.preview.as_ref().and_then(|preview| self.staleness(preview)),
            waiting: slot.waiting.is_some(),
            running: slot.running.is_some(),
            progress: slot.running.as_ref().and_then(|running| running.progress.lock().ok().and_then(|current| *current)),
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
        if self.is_busy() {
            return Err("Wait for the current job to finish.".into());
        }
        if self.is_stroke_open() {
            return Err("Finish or cancel the current drag before exporting.".into());
        }
        let matches = self.save_export.export.preview.as_ref().is_some_and(|preview| preview.id == preview_id && self.preview_is_current(preview));
        if !matches {
            return Err("The map or the options changed since this preview. Preview again.".into());
        }
        if !self.save_export.export.preview.as_ref().is_some_and(|p| p.plan.verification.passed) {
            let reason = self
                .save_export
                .export
                .preview
                .as_ref()
                .and_then(|p| {
                    p.plan.verification.first_error.clone().or_else(|| {
                        p.plan.verification.files.iter().find(|f| !f.passed).and_then(|f| {
                            f.checks.iter().find(|c| !c.passed).map(|c| {
                                if c.detail.is_empty() {
                                    format!("{} ({})", f.file_name, c.label)
                                } else {
                                    format!("{} ({}: {})", f.file_name, c.label, c.detail)
                                }
                            })
                        })
                    })
                })
                .unwrap_or_else(|| "Read-back verification failed.".into());
            return Err(format!("Read-back check failed before writing: {reason}"));
        }
        let mut preview = self.save_export.export.preview.take().expect("checked above");
        let copies = crate::default_copies::put_back(&mut preview.plan, &preview.held_copies, &preview.write_copies);
        self.save_export.export.copies.written = (!preview.default_copies.is_empty()).then_some(copies);
        if preview.options.write_mode == ExportWriteMode::HitsoundOnly {
            return Ok(self.start_hitsound_only_write(preview));
        }

        // Direct write: defer ownership manifest commit & stale cleanup until the write succeeds.
        let mapset_root = preview.plan.source.parent().ok_or("Missing mapset folder")?.to_owned();
        let stamp = self.save_export.export.stamp.take().ok_or("Preview Export again.")?;
        let retained_names = self.document_keeps();
        let tick_writes = std::mem::take(&mut preview.plan.tick_writes);
        let payload = PendingManifestCommit {
            mapset_root,
            backups: backups.clone(),
            staged_manifest_entries: Vec::new(),
            tick_writes,
            active_sample_names: BTreeSet::new(),
            retained_names,
            auto_cleanup_stale: preview.options.auto_cleanup_stale,
            take_over_samples: preview.options.take_over_samples,
            keep: self.keep_context(),
        };
        self.write_reviewed(preview.plan, backups, Some((payload, stamp)));
        Ok(self.save_export.export.begin_write())
    }

    /// Collects a finished preview and starts waiting options once main is free.
    pub(crate) fn poll_export(&mut self) {
        self.poll_hitsound_only_write();
        // A clean-up no sweep worker took (`start_sweep`) gets its own worker.
        if let Some(work) = self.save_export.export.take_cleanup_work() {
            self.spawn_export_cleanup(work);
        }
        // A main job that finished first freed `busy`; the clean-up still holds it.
        if self.save_export.export.cleanup_holds_busy && self.save_export.export.cleaning_up() {
            self.jobs.busy = true;
        }
        let mut changed = self.save_export.export.poll_cleanup();
        // The window closed before the report came (`clear`): the status line shows it.
        if changed
            && self.save_export.export.written.is_none()
            && self.save_export.export.write_error.is_none()
            && let Some(report) = self.save_export.export.cleanup.take()
        {
            if let Some(summary) = report.summary() {
                self.shell.status = summary;
            }
            if let Some(error) = report.error {
                self.shell.error = Some(format!("Export's clean-up stopped: {error}"));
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
            match running.receive.try_recv() {
                Ok((result, problems)) => {
                    let (id, generation, hs_mode, clean_redundant_greenlines) =
                        (running.id, running.generation, running.hs_mode, running.clean_redundant_greenlines);
                    let settings = running.settings.clone();
                    let options = running.options.clone();
                    self.save_export.export.running = None;
                    self.save_export.export.problems = problems;
                    match result {
                        Ok((plan, default_copies, held_copies, stale_cleanup, stale_archive_bytes, stamp)) => {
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
                                stale_cleanup,
                                stale_archive_bytes,
                            });
                        }
                        Err(error) => self.save_export.export.error = Some(error),
                    }
                    changed = true;
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.save_export.export.running = None;
                    self.save_export.export.error = Some("The preview stopped unexpectedly. Preview again.".into());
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
            self.save_export.export.error = Some("Another difficulty was opened. Preview again.".into());
            self.bump_view_revision();
            return;
        }
        let source = output::Source::from_document(document);
        let defaults = self.shell.preferences.default_samples.clone();
        let clean_redundant_greenlines = self.shell.preferences.clean_redundant_greenlines;
        // As Generate in main: the map's merge settings, and the receipts in the project folder.
        let settings = document.export_settings.clone();
        let projects = self.doc_session.project_root.clone();
        let thread_settings = settings.clone();
        let envelopes = self.export_envelopes(&options);
        let prev_schema_len = document.export_index_schema.len();
        let data = self.shell.data_root.clone();
        // The Direct write's clean-up, listed in the review: the open difficulty's names now,
        // the folder check in the worker.
        let cleanup_keeps = (options.auto_cleanup_stale && options.write_mode == ExportWriteMode::Direct)
            .then(|| (self.document_keeps(), self.shell.data_root.clone(), self.keep_context()));
        let thread_options = options.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(Mutex::new(None));
        let (send, receive) = mpsc::channel();
        let generation = self.doc_session.document_generation;
        let hs_mode = document.hs_mode;
        let (thread_cancel, thread_progress) = (cancel.clone(), progress.clone());
        let handle = std::thread::spawn(move || {
            let (cancel, progress) = (thread_cancel, thread_progress);
            let (envelopes, thread_options) = volume_curves::read_levels(envelopes, thread_options);
            let mut problems = Vec::new();
            let result = (|| {
                let root = source.path.parent().ok_or("Missing mapset folder")?;
                let _guard = crate::original_snapshot::lock(&data, root)?;
                let stamp = transaction::fingerprint(&data, root)?;
                let manifest = transaction::strict(&data, root)?;
                let manifest_history = manifest.slider_history.clone();
                output::export_report(
                    &source,
                    &output::ExportConfig { defaults: &defaults, settings: thread_settings.as_ref(), projects: projects.as_deref(), options: &thread_options },
                    &|| cancel.load(Ordering::Relaxed),
                    &mut problems,
                    &mut |done, total| {
                        if let Ok(mut current) = progress.lock() {
                            *current = Some((done, total));
                        }
                    },
                )
                .map_err(|e| envelopes.refused(e))
                .and_then(|mut plan| {
                    if !thread_options.allow_schema_growth && prev_schema_len > 0 && plan.export_index_schema.as_ref().map_or(0, |s| s.len()) > prev_schema_len
                    {
                        return Err(
                            "Export needed new custom sample indices, but schema growth is locked. Turn on Allow schema growth to allocate new indices.".into(),
                        );
                    }
                    let pre_envelope_errors = volume_curves::apply(&mut plan, &envelopes, &thread_options, &|| cancel.load(Ordering::Relaxed))?;
                    if thread_options.addition_only_normal != AdditionOnlyNormal::Difficulty {
                        plan.details.push(format!("Addition-only hitnormal policy: {:?}.", thread_options.addition_only_normal));
                    }
                    if thread_options.tick_policy == TickPolicy::Render
                        && let Some(root) = source.path.parent()
                    {
                        render_slider_ticks(&mut plan, &source, root, &defaults, &thread_options, &manifest_history, &|| cancel.load(Ordering::Relaxed))?;
                    }
                    if thread_options.write_mode == ExportWriteMode::HitsoundOnly {
                        plan.details.push("Hitsound-only folder export: real mapset files will not be modified.".into());
                    }
                    // Leave it out is the default: the read-back check runs on the plan without them.
                    let (copies, held) = crate::default_copies::hold_back(&mut plan, &source.path, &mut problems);
                    if clean_redundant_greenlines {
                        plan.clean_redundant_greenlines();
                    }
                    let is_hitsound_only = thread_options.write_mode == ExportWriteMode::HitsoundOnly;
                    let _ = plan.verify_and_finalize(&source, &pre_envelope_errors, is_hitsound_only);
                    let cleanup = cleanup_keeps
                        .map(|(keeps, data_root, keep)| {
                            let take_over = thread_options.take_over_samples;
                            export_manifest::preview_cleanup(&data_root, &plan, &held, &manifest, keeps, take_over, &keep)
                        })
                        .unwrap_or_default();
                    let stale_archive_bytes = source.path.parent().map_or(0, |root| {
                        crate::osz_budget::sum_named_files_bytes(root, cleanup.stale_mixes.iter().chain(&cleanup.mapper_samples).map(String::as_str))
                    });
                    Ok((plan, copies, held, cleanup, stale_archive_bytes, stamp))
                })
            })();
            let _ = send.send((result, problems));
        });
        self.save_export.export.running =
            Some(Running { id, options, generation, hs_mode, settings, clean_redundant_greenlines, handle, cancel, receive, progress });
        self.bump_view_revision();
    }
}

fn render_slider_ticks(
    plan: &mut output::WritePlan,
    source: &output::Source,
    root: &Path,
    defaults: &Path,
    options: &ExportOptions,
    manifest_history: &dawsu_hitsounding::tick_render::SliderEditHistory,
    cancel: &dyn Fn() -> bool,
) -> Result<(), String> {
    let mut occupied = crate::mixes::occupied_indexes(root, &source.pending)?;
    for mix in &plan.mixes {
        if let Some(fname) = mix.path.file_name().and_then(|n| n.to_str())
            && let Some(dawsu_foundation::SampleIdentity::Standard { index, .. }) = dawsu_hitsounding::rules::read_sample_file_name(fname)
        {
            occupied.insert(index.get());
        }
    }
    let mut next_tick_idx = dawsu_hitsounding::tick_render::DEFAULT_BODY_SAMPLE_FIRST_INDEX.max(options.copy.start_index);
    let mut tick_idx_by_digest: std::collections::HashMap<String, u32> = std::collections::HashMap::new();
    let mut total_ticks = 0usize;
    let mut source_moments: Vec<&dawsu_hitsounding::Moment> = source.hits.moments().iter().collect();
    source_moments.sort_by(|a, b| a.time().ms().total_cmp(&b.time().ms()));

    for planned_file in &mut plan.files {
        let diff_name = planned_file.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let (restored, removed) = manifest_history.restore_ticks(&diff_name, &planned_file.file);
        planned_file.replace_file(restored);

        let target_hits = match dawsu_hitsounding::decompile(&planned_file.file, &source.folder_files, cancel, &mut |_, _| {}) {
            dawsu_hitsounding::Decompiled::Done(h) => h,
            _ => continue,
        };
        let node_times: Vec<f64> = target_hits.moments().iter().map(|m| m.time().ms()).collect();
        let mut writes: Vec<dawsu_hitsounding::tick_render::TickWrite> = Vec::new();
        for body in target_hits.bodies() {
            for tick in body.ticks() {
                let tick_ms = tick.ms();
                if node_times.iter().any(|&nt| (nt - tick_ms).abs() <= options.copy.leniency) {
                    continue;
                }
                let mut layers: Vec<(dawsu_foundation::SampleIdentity, i32)> = Vec::new();
                let mut max_vol = 0i32;
                for sm in &source_moments {
                    if (sm.time().ms() - tick_ms).abs() <= options.copy.leniency {
                        for lane in sm.hits() {
                            let v = sm.hit_volume(lane).clamp(5, 100);
                            max_vol = max_vol.max(v);
                            layers.push((lane.clone(), v));
                        }
                    }
                }
                if layers.is_empty() {
                    continue;
                }
                let norm_layers: Vec<(dawsu_foundation::SampleIdentity, i32)> = layers
                    .iter()
                    .map(|(l, v)| {
                        let rel = ((*v as f64 / max_vol.max(5) as f64) * 100.0).round().clamp(5.0, 100.0) as i32;
                        (l.clone(), rel)
                    })
                    .collect();
                let (ext, bytes) = crate::mixes::render_tick_sample(
                    &source.hits,
                    &norm_layers,
                    root,
                    &source.pending,
                    defaults,
                    options.mix_format,
                    options.auto_fix_staged_mixes,
                    options.single_format,
                    cancel,
                )?;
                let digest = dawsu_foundation::digest::sha256_hex(&bytes);
                let custom_index = if let Some(&existing_idx) = tick_idx_by_digest.get(&digest) {
                    existing_idx
                } else {
                    while next_tick_idx <= i32::MAX as u32 && occupied.contains(&next_tick_idx) {
                        next_tick_idx += 1;
                    }
                    if next_tick_idx > i32::MAX as u32 {
                        return Err("No free custom sample index available for slider tick audio.".into());
                    }
                    let idx = next_tick_idx;
                    occupied.insert(idx);
                    next_tick_idx += 1;
                    tick_idx_by_digest.insert(digest, idx);
                    plan.mixes.push(crate::mixes::StagedMix::indexed_bytes(root, &format!("normal-slidertick{idx}.{ext}"), idx, bytes));
                    crate::default_copies::mark_tick(&mut plan.mixes, &norm_layers, &source.hits);
                    idx
                };
                writes.push(dawsu_hitsounding::tick_render::TickWrite {
                    time_ms: tick_ms,
                    sample_set: dawsu_foundation::SampleSet::Normal,
                    custom_index,
                    volume: max_vol.clamp(5, 100),
                });
            }
        }
        if removed > 0 || !writes.is_empty() {
            total_ticks += crate::tick_sounds::render(planned_file, manifest_history, &diff_name, &target_hits, &writes);
            plan.tick_writes.insert(diff_name, writes);
        }
    }
    plan.details.push(format!("Rendered {total_ticks} slider tick green line(s) (with +5 ms revert)."));
    Ok(())
}

use super::{left_out_problem, project_hits};
use crate::document::{PrepareSaveInput, prepare_save};
use crate::save_job::ThenExport;
use crate::{Application, JobResult, OpenSource, OutputProblem, PendingSave, generate_receipt, keysound_session, output, project, roll_back};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

impl Application {
    /// The problems of the last check of this revision, then each moment the last Save left out,
    /// which stays listed after other edits.
    pub fn output_problems(&self) -> Vec<OutputProblem> {
        let revision = self.doc_session.document.as_ref().map(|doc| (doc.composer.history.version(), doc.hs_mode));
        let mut problems = if revision == self.save_export.output_problem_revision { self.save_export.output_problems.clone() } else { Vec::new() };
        if let Some(doc) = &self.doc_session.document {
            let hits = doc.composer.hitsounds();
            let checked = problems.len();
            for entry in roll_back::still_held(&doc.left_out, hits, &doc.compile_base, doc.hs_mode) {
                let problem = left_out_problem(entry, &doc.path);
                // A newer check of the same time replaces the entry; two left-out parts can share one.
                if !problems[..checked].iter().any(|p| p.target == problem.target && p.time == problem.time) {
                    problems.push(problem);
                }
            }
        }
        problems
    }

    pub fn save_problem_review(&self) -> bool {
        self.save_export.save_problem_review && !self.output_problems().is_empty()
    }

    /// Whether the Save hitsounds problem summary was requested, before checking if any problems remain.
    pub fn save_problem_review_requested(&self) -> bool {
        self.save_export.save_problem_review
    }

    /// True while a reviewed Save waits for the mapper's answer.
    pub fn save_review_pending(&self) -> bool {
        self.save_export.pending_save_review.is_some()
    }

    /// Cancel or Show in the Save hitsounds summary: the reviewed plan is dropped with it.
    pub fn dismiss_save_problem_review(&mut self) {
        self.save_export.save_problem_review = false;
        if let Some(review) = self.save_export.pending_save_review.take()
            && review.then_export.dropped.is_some()
        {
            self.shell.status = self.save_ended(review.then_export, "Save cancelled.");
        }
        self.settle_then();
        self.bump_view_revision();
    }

    pub fn review_save(&mut self) {
        let backups = self.default_save_backups_dir();
        self.begin_save(backups, true, ThenExport { by_hand: true, ..Default::default() });
    }

    pub fn save_review_files(&self) -> Option<Vec<(&'static str, &Path)>> {
        let review = self.save_export.pending_save_review.as_ref()?;
        let plan = &review.plan;
        let mut files = Vec::new();
        if let Some((path, _)) = &review.keysound {
            files.push(("Save Keysound project", path.as_path()));
        }
        if plan.map_changed {
            files.push(("Replace difficulty", plan.path.as_path()));
            files.push(("Backup folder", plan.backups.as_path()));
        }
        for mix in &plan.mix_files.staged {
            files.push((if mix.is_reused() { "Reuse WAV" } else { "Create WAV" }, mix.path.as_path()));
        }
        for file in plan.pending_writes.iter().filter(|file| !file.is_reused()) {
            files.push(("Add sample file", file.path.as_path()));
        }
        for sample in &plan.skin_returns {
            files.push(("Restore skin sound", std::path::Path::new(&sample.name)));
        }
        if let (Some(project), Some(settings)) = (&review.project, &review.settings)
            && (plan.recovery_revision.is_some() || plan.unwritten.is_some() || plan.sound_sets.is_some() || *settings != project.settings)
        {
            files.push(("Write editor project", project.path()));
        }
        Some(files)
    }

    pub fn answer_save_review(&mut self, apply: bool) {
        if self.is_busy() {
            return;
        }
        let Some(mut review) = self.save_export.pending_save_review.take() else {
            return;
        };
        self.save_export.save_problem_review = false;
        if !apply {
            self.shell.status = self.save_ended(review.then_export, "Save review cancelled.");
            self.settle_then();
            self.bump_view_revision();
            return;
        }
        let changed = self.is_stroke_open()
            || self.doc_session.document_generation != review.document_generation
            || !self
                .doc_session
                .document
                .as_ref()
                .is_some_and(|doc| doc.path == review.plan.path && doc.composer.history.version() == review.version && doc.hs_mode == review.hs)
            || self.silent_hitnormals() != review.plan.silent_hitnormals;
        let keysounds_changed =
            review.keysound.as_ref().is_some_and(|(_, revision)| self.keysound.keysound_history.revision != *revision || !self.has_dirty_keysounds());
        let refused = [
            (self.edit_disputed(), "Some hits are different in osu! and dawsu!. Pick Take osu! or Keep dawsu! first."),
            (changed, "The difficulty changed. Review Save again."),
            (keysounds_changed, "The Keysound project changed. Review Save again."),
        ];
        if let Some((_, reason)) = refused.into_iter().find(|(refused, _)| *refused) {
            self.shell.error = Some(self.save_ended(review.then_export, reason));
            self.settle_then();
            self.bump_view_revision();
            return;
        }
        // The answer is given by hand, also when Live Sync's own Save asked.
        if let Some(doc) = &mut self.doc_session.document {
            doc.unsaved_lanes.save_starts();
        }
        review.then_export = ThenExport { by_hand: true, dropped: self.drop_export_on_save().or(review.then_export.dropped), ..review.then_export };
        let (send, receive) = mpsc::channel();
        self.jobs.jobs = Some(receive);
        self.jobs.busy = true;
        self.shell.status = "Writing reviewed Save…".into();
        let cancel = Arc::new(AtomicBool::new(false));
        self.jobs.cancel = cancel.clone();
        self.bump_view_revision();
        std::thread::spawn(move || {
            let _ = send.send(review.finish(&|| cancel.load(Ordering::Relaxed)));
        });
    }

    pub fn save(&mut self) {
        let backups = self.default_save_backups_dir();
        self.save_with_backups(backups);
    }

    /// Live Sync's own Save after an edit. It never exports.
    pub(crate) fn save_for_live_sync(&mut self) {
        let backups = self.default_save_backups_dir();
        self.begin_save(backups, false, ThenExport::default());
    }

    fn default_save_backups_dir(&self) -> PathBuf {
        if let Some(doc) = &self.doc_session.document
            && crate::practice::is_practice_mapset_path(&doc.path)
            && let Some(dir) = crate::practice::practice_backups_dir_for(&doc.path)
        {
            return dir;
        }
        self.shell.data_root.join("backups")
    }

    pub(crate) fn save_with_backups(&mut self, backups: PathBuf) {
        self.begin_save(backups, false, ThenExport { by_hand: true, ..Default::default() });
    }

    /// The Save after an Export, which is by hand as well: the mapper clicked Export.
    pub(crate) fn save_exported(&mut self) {
        let backups = self.default_save_backups_dir();
        self.begin_save(backups, false, ThenExport { by_hand: true, after_export: true, dropped: None });
    }

    fn begin_save(&mut self, backups: PathBuf, review: bool, then_export: ThenExport) {
        if self.is_busy() {
            return;
        }
        self.record_shared_base_overrides_if_needed();
        let done = self.start_save(backups, review, then_export);
        self.project_save_started(done);
    }

    /// Starts the Save job, or refuses. True when there was only a keysound project to save, and
    /// that is done.
    fn start_save(&mut self, backups: PathBuf, review: bool, then_export: ThenExport) -> bool {
        if self.is_stroke_open() {
            self.shell.error = Some("Finish or cancel the current drag before saving.".into());
            self.bump_view_revision();
            return false;
        }
        if self.edit_disputed() {
            self.shell.error = Some("Some hits are different in osu! and dawsu!. Pick Take osu! or Keep dawsu! first.".into());
            self.bump_view_revision();
            return false;
        }
        if let Err(error) = self.project_save_starts() {
            self.shell.error = Some(error);
            self.bump_view_revision();
            return false;
        }
        self.remember_vst3_instruments();
        if !review && self.has_dirty_keysounds() {
            if let Err(err) = keysound_session::save_dawsuks_to(self, None, false) {
                self.shell.error = Some(err);
                self.bump_view_revision();
                return false;
            }
            if !self.has_dirty_beatmap() {
                if self.doc_session.project_file.is_some() {
                    // After an Export there is one message, once the project file is written.
                    self.shell.status = if self.save_export.then.is_some() { "Saved with backup" } else { "Saved Keysound project." }.into();
                    return true;
                }
                self.record_output_save("Saved Keysound project.".into());
                if let Some(path) = self.shell.pending_open.take() {
                    self.open_now(OpenSource::Map(path));
                }
                return true;
            }
        }
        let Some(d) = &self.doc_session.document else {
            return false;
        };
        if let Some(problem) = &d.project_save_block {
            self.shell.error = Some(problem.clone());
            self.bump_view_revision();
            return false;
        }
        if d.has_unsaved_full_kit() && self.doc_session.project.is_none() {
            self.shell.error = Some("This Drum Kit needs a writable editor project to keep its assignments.".into());
            self.bump_view_revision();
            return false;
        }
        let keysound = (review && self.has_dirty_keysounds()).then(|| {
            let path = self
                .keysound
                .keysound_history
                .project_path
                .clone()
                .unwrap_or_else(|| keysound_session::default_dawsuks_path_for(&self.shell.data_root, &d.path));
            (path, self.keysound.keysound_history.revision)
        });
        let file = crate::volume_line::compile_base_for_save(d);
        let expected = d.file.original_bytes().to_vec();
        let hits = d.composer.hitsounds().clone();
        let written = d.written.clone();
        let path = d.path.clone();
        let version = d.composer.history.version();
        let document_generation = self.doc_session.document_generation;
        let hs = d.hs_mode;
        let owned = d.owned_hs_circles.clone();
        let recovered_outputs = d.recovered_outputs.clone();
        let project = self.doc_session.project.clone();
        let settings = project.as_ref().and_then(|_| {
            let saved_hits = if hs { Vec::new() } else { project_hits(d) };
            let saved_slots = hits.lane_slots().map(|(source, slot)| (project::lane_key(source), project::lane_key(slot))).collect();
            self.session_settings(Some(saved_hits), Some(saved_slots), None, None)
        });
        let defaults = self.shell.preferences.default_samples.clone();
        let clean_redundant_greenlines = self.shell.preferences.clean_redundant_greenlines;
        let silent_hitnormals = self.silent_hitnormals();
        let beat_divisor_override =
            self.plugins.live_sync.pending_beat_divisor.or_else(|| crate::live_sync_ops::changed_osu_file_beat_divisor(&d.compile_base, &d.file));
        let pending = d.output_pending();
        if !review && let Some(d) = &mut self.doc_session.document {
            d.unsaved_lanes.save_starts();
        }
        // A question about the Save before this one goes, and what that one knew comes along.
        let waiting = self.save_export.pending_save_review.take().and_then(|review| review.then_export.dropped);
        let dropped = if review { None } else { self.drop_export_on_save() }.or(waiting);
        // Another Save can take the place of one that asks. The difficulties have these hits still.
        let after_export = then_export.after_export || self.saves_what_was_exported();
        let then_export = ThenExport { dropped, after_export, ..then_export };
        let (send, receive) = mpsc::channel();
        self.jobs.jobs = Some(receive);
        self.jobs.busy = true;
        self.save_export.save_problem_review = false;
        self.save_export.output_problems.clear();
        self.save_export.output_problem_revision = Some((version, hs));
        self.save_export.old_output_problems = false;
        let last_saves = self.save_export.last_saves.clone();
        let label = if review { "Preparing Save review…" } else { "Compiling and saving…" };
        let progress = self.track_progress(label);
        let cancel = Arc::new(AtomicBool::new(false));
        self.jobs.cancel = cancel.clone();
        self.bump_view_revision();
        let data_root = self.shell.data_root.clone();
        std::thread::spawn(move || {
            let cancelled = || cancel.load(Ordering::Relaxed);
            let mut diagnostics = Vec::new();
            let result = prepare_save(
                PrepareSaveInput {
                    file,
                    hits: &hits,
                    written: &written,
                    expected,
                    path: &path,
                    backups,
                    hs,
                    owned: &owned,
                    defaults: &defaults,
                    pending: &pending,
                    project: project.as_ref(),
                    review,
                    clean_redundant_greenlines,
                    silent_hitnormals,
                    beat_divisor_override,
                },
                &cancelled,
                &mut diagnostics,
                &mut |done, total| progress.report(done, total),
            )
            .and_then(|mut plan| {
                plan.keep_kit_samples(&pending, settings.as_ref().and_then(|saved| saved.drum_map_json.as_deref()))?;
                // The Save check lists what mastering could not fix; Save still goes through.
                diagnostics.extend(crate::mix_notes::problems(&plan.mix_files.staged, &plan.verify_expected, &path));
                let settings = settings.map(|mut settings| {
                    settings.hs_circle_ownership = plan.ownership.clone();
                    // A sibling may still reserve a retired mix. Carry its hidden
                    // state past replacement of the recovery record, without
                    // hiding any lane the mapper has made visible.
                    if plan.recovery_revision.is_some() {
                        for lane in recovered_outputs.iter().filter(|lane| hits.is_lane_hidden(lane)) {
                            let key = project::lane_key(lane);
                            plan.hidden_outputs.push(key.clone());
                            settings.hidden_lanes.get_or_insert_with(Default::default).insert(key);
                        }
                    }
                    // Bulk edits can occupy a previously hidden slot. Match
                    // restore_hidden_lanes on the first Save, not the next one.
                    if let Some(hidden) = &mut settings.hidden_lanes {
                        for lane in hits.moments().iter().flat_map(|m| m.hits()).filter(|lane| hits.is_lane_hidden(lane)) {
                            let slot = hits.lane_slot(lane).unwrap_or(lane);
                            hidden.remove(&project::lane_key(slot));
                        }
                    }
                    // In HS mode every written loose hit is a circle; a group left out before it
                    // ever was one stays a loose hit in the project.
                    if hs {
                        settings.unanchored = Some(loose_rows(&plan.loose));
                    }
                    settings.pending_samples = (!plan.pending_kept.is_empty()).then(|| plan.pending_kept.clone());
                    settings
                });
                let others = (!pending.is_empty()).then(|| pending.others().clone());
                Ok(PendingSave {
                    data_root,
                    document_generation,
                    version,
                    then_export,
                    hs,
                    plan,
                    project: project.clone(),
                    settings,
                    keysound,
                    last_saves,
                    others,
                })
            });
            // Replaced again, a refused sound goes by the mapset as it is now.
            if result.is_err() && !pending.is_empty() {
                pending.others().look();
            }
            let job = if review {
                JobResult::SaveCheck { document_generation, version, path, hs, result: result.map(Box::new), diagnostics }
            } else {
                match result {
                    // Every Save that leaves moments out shows the Save hitsounds summary first.
                    Ok(plan) if !plan.plan.left_out.is_empty() => {
                        JobResult::SaveCheck { document_generation, version, path, hs, result: Ok(Box::new(plan)), diagnostics }
                    }
                    Ok(plan) => plan.finish(&cancelled),
                    Err(error) => JobResult::Save {
                        job: crate::SaveJob {
                            document_generation,
                            version,
                            path,
                            then_export,
                            hs_mode: hs,
                            keysound: None,
                            project: project.map(Box::new),
                            settings: None,
                            diagnostics,
                            checked_save: None,
                        },
                        result: Err(error),
                    },
                }
            };
            let _ = send.send(job);
        });
        false
    }

    pub fn set_auto_check_updates(&mut self, enabled: bool) {
        if self.shell.preferences.auto_check_updates == enabled {
            return;
        }
        self.shell.preferences.auto_check_updates = enabled;
        self.save_preferences();
    }

    pub fn take_siblings_changed(&mut self) -> bool {
        self.doc_session.osu_watch.take_siblings_changed()
    }

    pub(crate) fn review_job(
        &mut self,
        prepare: impl FnOnce(output::Source, Arc<AtomicBool>, &mut Vec<OutputProblem>, &mut dyn FnMut(usize, usize)) -> Result<output::WritePlan, String>
        + Send
        + 'static,
    ) {
        if self.is_busy() {
            return;
        }
        if self.is_stroke_open() {
            self.shell.error = Some("Finish or cancel the current drag before preparing output.".into());
            self.bump_view_revision();
            return;
        }
        let Some(d) = self.doc_session.document.as_ref() else {
            return;
        };
        let source = output::Source::from_document(d);
        let timeline = source.path.clone();
        self.save_export.output_silent = Some(self.silent_hitnormals());
        self.save_export.output_problems.clear();
        self.save_export.output_problem_revision = Some((source.version, d.hs_mode));
        let cancel = Arc::new(AtomicBool::new(false));
        self.jobs.cancel = cancel.clone();
        let (send, receive) = mpsc::channel();
        self.jobs.jobs = Some(receive);
        self.jobs.busy = true;
        let progress = self.track_progress("Preparing output review…");
        std::thread::spawn(move || {
            let mut diagnostics = Vec::new();
            let result = prepare(source, cancel, &mut diagnostics, &mut |done, total| {
                progress.report(done, total);
            });
            // Default sound copies: Leave it out unless chosen in the review (as in Export).
            let result = result.map(|mut plan| {
                let copies = crate::default_copies::review::hold_back(&mut plan, &timeline, &mut diagnostics);
                Box::new((plan, copies))
            });
            let _ = send.send(JobResult::Review(result, diagnostics));
        });
    }
    pub fn generate(&mut self) {
        self.generate_with_options(false, false);
    }

    pub fn generate_with_options(&mut self, include_slider_audio: bool, auto_fix_staged_mixes: bool) {
        let defaults = self.shell.preferences.default_samples.clone();
        let clean_redundant_greenlines = self.shell.preferences.clean_redundant_greenlines;
        let silent = self.silent_hitnormals();
        let settings = self.doc_session.document.as_ref().and_then(|document| document.export_settings.clone());
        let projects = self.doc_session.document.as_ref().and_then(|document| self.sessions_of(&document.path));
        self.review_job(move |source, cancel, diagnostics, progress| {
            let mut plan = output::generate_report(
                &source,
                &defaults,
                settings.as_ref(),
                projects.as_deref(),
                include_slider_audio,
                auto_fix_staged_mixes,
                crate::MixFormat::Wav16,
                output::Silence::by_sounds(&silent),
                &|| cancel.load(Ordering::Relaxed),
                diagnostics,
                progress,
            )?;
            if clean_redundant_greenlines {
                plan.clean_redundant_greenlines();
            }
            Ok(plan)
        });
    }

    /// Map › Generate hitsound difficulty: writes a `[Hitsounds]` difficulty of centred hit
    /// circles that plays like the open difficulty's saved file (no mixes, no other sample files,
    /// no review) and opens it. Unsaved edits are refused with an error: save first.
    pub fn generate_hitsound_diff(&mut self) {
        match self.begin_generate() {
            Ok(()) => (),
            Err(error) => self.set_error(Some(format!("Could not generate the hitsound difficulty: {error}"))),
        }
    }

    pub fn new_diff(&mut self, name: String) {
        self.review_job(move |source, _, _, _| output::new_diff(&source, &name));
    }

    pub fn copy_hitsounds(&mut self, targets: Vec<PathBuf>, options: dawsu_hitsounding::copy::CopyOptions) {
        let defaults = self.shell.preferences.default_samples.clone();
        let clean_redundant_greenlines = self.shell.preferences.clean_redundant_greenlines;
        let silent = self.silent_hitnormals();
        let addition_only_normal = silent.policy(options.addition_only_normal);
        let options = dawsu_hitsounding::copy::CopyOptions { addition_only_normal, silent_lanes: silent.lanes(), ..options };
        self.review_job(move |source, cancel, diagnostics, progress| {
            let mut plan = output::copy_report(&source, &defaults, &targets, &options, &|| cancel.load(Ordering::Relaxed), diagnostics, progress)?;
            if clean_redundant_greenlines {
                plan.clean_redundant_greenlines();
            }
            Ok(plan)
        });
    }
    pub fn audition_output_mix(&self, index: usize) -> Result<(), String> {
        let clip = self.save_export.output_review.as_ref().and_then(|plan| plan.mix_clip(index)).ok_or("This sample mix is no longer in the review.")?;
        let audio = self.playback.audio.as_ref().ok_or("Audio output is unavailable.")?;
        audio.audition(Arc::new(clip), 1.0);
        Ok(())
    }

    pub fn apply_output(&mut self) {
        self.apply_output_in(self.shell.data_root.join("backups"));
    }

    pub(crate) fn apply_output_in(&mut self, backups: PathBuf) {
        if self.is_busy() {
            return;
        }
        let Some(mut plan) = self.save_export.output_review.take() else {
            return;
        };
        let copies = std::mem::take(&mut self.save_export.output_copies);
        if !self.doc_session.document.as_ref().is_some_and(|d| d.path == plan.source && d.composer.history.version() == plan.version) {
            self.shell.error = Some("The source changed since this review. Prepare the output again.".into());
            self.bump_view_revision();
            return;
        }
        // Only Copy and Generate write hits that the choice decides on.
        let decides = plan.generated.is_some() || !plan.targets.is_empty();
        if decides && self.save_export.output_silent.as_ref().is_some_and(|silent| *silent != self.silent_hitnormals()) {
            self.shell.error = Some("The Silent hitnormals setting changed since this review. Prepare the output again.".into());
            self.bump_view_revision();
            return;
        }
        crate::default_copies::review::put_back(&mut plan, &copies);
        self.write_reviewed(plan, backups, None);
    }

    pub(crate) fn write_reviewed(&mut self, plan: output::WritePlan, backups: PathBuf, direct: Option<(crate::export::PendingManifestCommit, String)>) {
        let cancel = Arc::new(AtomicBool::new(false));
        self.jobs.cancel = cancel.clone();
        let (send, receive) = mpsc::channel();
        self.jobs.jobs = Some(receive);
        self.jobs.busy = true;
        self.shell.status = "Writing reviewed output…".into();
        self.bump_view_revision();
        // The next Save puts what this writes into the project file. A project that can't note
        // that down is not written.
        if let Err(error) = self.project_save_starts() {
            let refused = match plan.starter {
                Some(_) => JobResult::Created(self.document_generation(), cancel, Err(error)),
                None => JobResult::Output(Err(error)),
            };
            let _ = send.send(refused);
            return;
        }
        let project_root = self.sessions_of(&plan.source);
        if plan.starter.is_some() {
            let generation = self.document_generation();
            let data = self.shell.data_root.clone();
            std::thread::spawn(move || {
                let result =
                    crate::export::transaction::write(&data, &plan, &backups, &|| cancel.load(Ordering::Relaxed), None).map(|_| plan.files[0].path.clone());
                let _ = send.send(JobResult::Created(generation, cancel, result));
            });
            return;
        }
        let published = crate::export::published::names(&plan); // The folder watch never takes these in as an edit.
        self.save_export.export.publishing = published.clone();
        let data = self.shell.data_root.clone();
        let others = self.document().filter(|document| !document.pending.is_empty()).map(|document| document.pending.others().clone());
        std::thread::spawn(move || {
            let result = crate::export::transaction::write(&data, &plan, &backups, &|| cancel.load(Ordering::Relaxed), direct).map(|(count, cleanup)| {
                // Copy and Generate can reuse files that Direct Export still owns.
                let made = super::export_lanes::made_by(&data, &plan);
                let published = crate::export::published::Published::list(published, &made);
                if let Some(root) = project_root.as_deref() {
                    for file in plan.files.iter().filter(|file| plan.hs_mode_targets.contains(&file.path)) {
                        // A session that is there stays as it is: another window can have it open.
                        if let Ok(mut proj) = project::Project::load(root, None, &file.path)
                            && proj.settings.hs_mode.is_none()
                        {
                            let mut next = proj.settings.clone();
                            next.hs_mode = Some(true);
                            // The receipt is about the source, which can be renamed or deleted later.
                            next.hs_circle_ownership = project::HsCircleOwnership::of_generated(&file.file, &file.file.to_bytes());
                            let _ = proj.save(next);
                        }
                    }
                }
                (count, generate_receipt::record(&plan).err(), published, plan.export_index_schema, cleanup)
            });
            if let Some(others) = others.filter(|_| result.is_err()) {
                others.look();
            }
            let _ = send.send(JobResult::Output(result));
        });
    }
}

/// Project rows for loose moments, one group each. Each row names its moment's volume, so a row is
/// never taken for a hit the file already holds.
pub(crate) fn loose_rows(states: &[roll_back::MomentState]) -> Vec<project::ProjectHit> {
    states
        .iter()
        .enumerate()
        .flat_map(|(group, state)| {
            state.hits.iter().map(move |(lane, volume)| project::ProjectHit {
                group: Some(group),
                default_volume: Some(state.volume),
                lane: project::lane_key(lane),
                time: f64::from_bits(state.time_bits),
                volume: Some(*volume),
            })
        })
        .collect()
}

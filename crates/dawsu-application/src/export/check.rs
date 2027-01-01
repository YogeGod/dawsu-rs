//! The check before an Export writes: it plans every difficulty, reads the result back and lists
//! what the clean-up will move. It runs on its own worker, for the Export window and for a Save
//! that also exports (`on_save`).

use super::slot::{PreviewResult, Previewed, StagedClips};
use super::{ExportOptions, ExportWriteMode, cycle, last_export, transaction, volume_curves};
use crate::{Application, OutputProblem, export_manifest, output};
use dawsu_hitsounding::copy::MomentOutcome;
use dawsu_hitsounding::index_packing::AdditionOnlyNormal;
use dawsu_hitsounding::tick_render::TickPolicy;
use dawsu_hitsounding::{Hitsounds, Moment, Place, ProblemKind, SaveProblem};
use dawsu_osu_format::{LineId, OsuFile};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;

/// What the next Save of a hitsound difficulty starts from.
struct BeforeSave {
    file: OsuFile,
    hits: Hitsounds,
    owned_circles: BTreeSet<LineId>,
}

/// Everything a check needs, read from the editor before the worker starts.
pub(super) struct Check {
    source: output::Source,
    /// Only when a hit of a hitsound difficulty was deleted or moved since the last Save, which may have
    /// written a green line for its circle. That line goes with the next Save.
    before_save: Option<BeforeSave>,
    options: ExportOptions,
    defaults: PathBuf,
    clean_redundant_greenlines: bool,
    /// As Generate in main: the map's merge settings, and the receipts in the project folder.
    settings: Option<crate::ExportSettings>,
    projects: Option<PathBuf>,
    envelopes: volume_curves::Envelopes,
    data: PathBuf,
    /// The Direct write's clean-up, listed in the review: the open difficulty's names now, the
    /// folder check in the worker.
    cleanup_keeps: Option<(BTreeSet<String>, export_manifest::KeepContext)>,
    /// The window can play the plan, so its new sample files are decoded too.
    listen: bool,
}

/// A running check.
pub(super) struct Worker {
    pub(super) handle: JoinHandle<()>,
    pub(super) cancel: Arc<AtomicBool>,
    pub(super) receive: mpsc::Receiver<PreviewResult>,
    pub(super) progress: Arc<Mutex<Option<(usize, usize)>>>,
}

impl Application {
    /// The check of an Export of `source`, a state of the open difficulty.
    pub(super) fn export_check(&self, mut source: output::Source, options: &ExportOptions) -> Check {
        let mut before_save = None;
        if let Some(document) = &self.doc_session.document {
            let is_gone = |moment: &Moment| matches!(moment.place(), Place::NoObject | Place::Circle(_)) && moment.hits().next().is_none();
            // A slider end, and a hit that another one cuts off, get green lines that only the Save knows.
            let knows_lines = document.hs_mode && source.hits.bodies().is_empty() && source.hits.choke_rules().is_empty();
            let has_gone = document.composer.history.is_dirty() && source.hits.moments().iter().any(is_gone);
            before_save = (knows_lines && has_gone).then(|| BeforeSave {
                file: crate::volume_line::compile_base_for_save(document),
                hits: source.hits.clone(),
                owned_circles: document.owned_hs_circles.clone(),
            });
            let there: BTreeSet<_> = document.file.hit_objects().iter().map(|object| object.line()).collect();
            source.hits.forget_empty_circles(|circle| !there.contains(&circle) || document.hs_mode && document.owned_hs_circles.contains(&circle));
        }
        let projects = self.sessions_of(&source.path);
        Check {
            source,
            before_save,
            options: options.clone(),
            defaults: self.shell.preferences.default_samples.clone(),
            clean_redundant_greenlines: self.shell.preferences.clean_redundant_greenlines && options.copy.range.is_none(),
            settings: self.doc_session.document.as_ref().and_then(|document| document.export_settings.clone()),
            projects,
            envelopes: self.export_envelopes(options),
            data: self.shell.data_root.clone(),
            cleanup_keeps: (options.auto_cleanup_stale && options.write_mode != ExportWriteMode::HitsoundOnly)
                .then(|| (self.document_keeps(), self.keep_context())),
            listen: false,
        }
    }
}

impl Check {
    pub(super) fn for_listen(self) -> Self {
        Self { listen: true, ..self }
    }

    /// Of hits that were just saved, so the file has their green lines.
    pub(super) fn after_save(self) -> Self {
        Self { before_save: None, ..self }
    }

    pub(super) fn start(self) -> Worker {
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(Mutex::new(None));
        let (send, receive) = mpsc::channel();
        let (thread_cancel, thread_progress) = (cancel.clone(), progress.clone());
        let handle = std::thread::spawn(move || {
            let mut problems = Vec::new();
            let result = self.run(&|| thread_cancel.load(Ordering::Relaxed), &mut problems, &mut |done, total| {
                if let Ok(mut current) = thread_progress.lock() {
                    *current = Some((done, total));
                }
            });
            let _ = send.send((result, problems));
        });
        Worker { handle, cancel, receive, progress }
    }

    fn run(self, cancel: &dyn Fn() -> bool, problems: &mut Vec<OutputProblem>, progress: &mut dyn FnMut(usize, usize)) -> Result<Previewed, String> {
        let Check { mut source, before_save, mut options, defaults, clean_redundant_greenlines, settings, projects, envelopes, data, cleanup_keeps, listen } =
            self;
        if let Some(BeforeSave { file, hits, owned_circles }) = before_save {
            let saved = crate::compile_pass(&file, &hits, true, &owned_circles, false, cancel, &mut |_, _| {})?;
            // A mix changes only its own circle. Anything else the Save puts back as it was, with its green line.
            let is_mix = |problem: &SaveProblem| matches!(&problem.kind, ProblemKind::NeedsSampleMix(layers) if !layers.is_empty());
            if saved.problems.iter().all(is_mix) {
                source.file = saved.out;
            }
        }
        let root = source.path.parent().ok_or("Missing mapset folder")?;
        transaction::settle::look(&data, root, transaction::settle::Clear::All)?;
        let _guard = crate::original_snapshot::lock(&data, root)?;
        let stamp = transaction::fingerprint(&data, root)?;
        let manifest = transaction::strict(&data, root)?;
        source.exported_mixes = manifest.owned_samples.keys().cloned().collect();
        let own = last_export::read(&data, &mut options, &source.folder_files, cancel)?;
        if options.targets.is_empty() && !options.base && !own.skipped.is_empty() {
            // The mapper has to choose first in every difficulty, so nothing is left to plan.
            let mut plan = output::WritePlan::volume_only(&source, Vec::new(), Vec::new());
            (plan.skipped, plan.recorded) = (own.skipped, true);
            let _ = plan.verify_and_finalize(&source, &Default::default(), false);
            return Ok((plan, Vec::new(), Vec::new(), Default::default(), 0, stamp, StagedClips::new()));
        }
        let (envelopes, mut options) = volume_curves::read_levels(envelopes, options);
        options.copy.own_changes = envelopes.leave_volumes(&options, own.changes);
        let config = output::ExportConfig { defaults: &defaults, settings: settings.as_ref(), projects: projects.as_deref(), options: &options };
        let prepared = source.prepare_output(cancel)?;
        let mut plan = output::export_prepared(&prepared, &config, cancel, problems, progress).map_err(|error| envelopes.refused(error))?;
        for (path, hits) in own.unknown {
            plan.own.iter_mut().filter(|own| own.path == path).for_each(|own| own.unknown = hits);
        }
        plan.skipped.extend(own.skipped);
        let from = super::behind::MadeFrom::of(&source.file, &source.hits);
        plan.own.iter_mut().for_each(|own| own.from = Some(from.clone()));
        cycle::remember(&mut plan, own.outside);
        for (path, now, mut sounds) in own.kept_unmatched {
            let reports = plan.moments.iter().filter(|(target, _)| *target == path).flat_map(|(_, reports)| reports);
            let landed = reports
                .filter(|report| !report.lanes.is_empty())
                .filter_map(|report| if let MomentOutcome::Matched { target_place, .. } = report.outcome { Some(target_place) } else { None });
            sounds.forget_places(&now, landed);
            plan.own.iter_mut().filter(|own| own.path == path).for_each(|own| own.changes.merge_outside(sounds.clone()));
        }
        let known = source.export_index_schema.len();
        if !options.allow_schema_growth && known > 0 && plan.export_index_schema.as_ref().map_or(0, |schema| schema.len()) > known {
            return Err("Export needs a sample number this mapset does not have yet. Turn on Allow new sample numbers in Settings.".into());
        }
        let envelope_errors = volume_curves::apply(&mut plan, &envelopes, &options, cancel)?;
        if options.copy.silent_lanes.is_some() {
            plan.details.push("Silent hitnormals: only under the picked drums.".into());
        }
        if options.addition_only_normal != AdditionOnlyNormal::Silent {
            plan.details.push(format!("Addition-only hitnormal policy: {:?}.", options.addition_only_normal));
        }
        if options.tick_policy == TickPolicy::Render && options.copy.copy_hitsounds {
            render_slider_ticks(&mut plan, prepared.source(), root, &defaults, &options, &manifest.slider_history, cancel)?;
        }
        let mut plan = prepared.finish(plan)?;
        let hitsound_only = options.write_mode == ExportWriteMode::HitsoundOnly;
        if hitsound_only {
            plan.details.push("Hitsound-only folder export: real mapset files will not be modified.".into());
        }
        // Leave it out is the default: the read-back check runs on the plan without them.
        let (copies, held) = crate::default_copies::hold_back(&mut plan, &source.path, problems);
        if !hitsound_only {
            crate::pending::shared::check_active_kit(&source.pending.active_kit, &plan.mixes)?;
        }
        if clean_redundant_greenlines {
            plan.clean_redundant_greenlines();
        }
        let _ = plan.verify_and_finalize(&source, &envelope_errors, hitsound_only);
        plan.verify_cycle(&held)?;
        plan.recorded = plan.records()?.iter().all(|(difficulty, record)| last_export::is_current(&data, difficulty, record));
        let cleanup = cleanup_keeps
            .map(|(keeps, keep)| export_manifest::preview_cleanup(&data, &plan, &held, &manifest, keeps, options.take_over_samples, &keep))
            .unwrap_or_default();
        let archived = cleanup.stale_mixes.iter().chain(&cleanup.mapper_samples).map(String::as_str);
        let stale_archive_bytes = crate::osz_budget::sum_named_files_bytes(root, archived);
        let clips = if listen { staged_clips(&plan, &held, cancel)? } else { StagedClips::new() };
        Ok((plan, copies, held, cleanup, stale_archive_bytes, stamp, clips))
    }
}

/// Decodes the sample files `plan` writes and the `held` default copies, which the mapper can still
/// choose. A file of the plan goes before a held one of the same name.
pub(super) fn staged_clips(plan: &output::WritePlan, held: &[crate::mixes::StagedMix], cancel: &dyn Fn() -> bool) -> Result<StagedClips, String> {
    let mut clips = StagedClips::new();
    for mix in plan.pending.iter().chain(&plan.mixes).chain(held) {
        if cancel() {
            return Err("The check was cancelled.".into());
        }
        if let Some(name) = mix.path.file_name() {
            clips.entry(name.to_string_lossy().to_ascii_lowercase()).or_insert_with(|| Arc::new(mix.clip()));
        }
    }
    Ok(clips)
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
        // A hit that became a timed sample here already sounds.
        let reports = plan.moments.iter().filter(|(path, _)| *path == planned_file.path).flat_map(|(_, reports)| reports);
        let timed: Vec<_> = reports.filter(|report| matches!(report.outcome, MomentOutcome::OnSliderBody { .. })).collect();
        let is_timed = |moment: &dawsu_hitsounding::Moment| {
            timed.iter().any(|report| report.source_time.ms().to_bits() == moment.time().ms().to_bits() && report.lanes.iter().eq(moment.hits()))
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
                for sm in source_moments.iter().filter(|moment| !is_timed(moment)) {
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
                    (&layers, max_vol),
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

//! Reviewable map output. Planning reads snapshots; applying checks every target again.
use crate::{Document, OutputProblem, generate_receipt, mixes};
use dawsu_foundation::safe_write::{self, BackupPolicy};
use dawsu_hitsounding::{
    Hitsounds,
    copy::{CopyOptions, CopyOutcome, TargetOutcome},
    generate::{GenerateOutcome, NewDiff},
};
use dawsu_osu_format::{OsuFile, SaveOutcome};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
mod volume_plan;

pub use dawsu_export::osu_diff::*;
pub(crate) use dawsu_export::verify::VerifyExpectation;
pub use dawsu_export::verify::{ExportFileVerificationEntry, ExportVerificationSummary, FileVerificationReport, PlannedFile, VerificationCheckItem};

pub struct Source {
    pub file: OsuFile,
    pub hits: Hitsounds,
    pub path: PathBuf,
    pub folder_files: Vec<String>,
    pub version: u64,
    /// The open document's pending files: mixes read them and allocations skip their names.
    pub(crate) pending: crate::pending::Pending,
    /// Persistent map of mix content SHA-256 hex -> assigned custom index.
    pub(crate) export_index_schema: std::collections::BTreeMap<String, u32>,
}
impl Source {
    pub fn from_document(d: &Document) -> Self {
        Self {
            file: d.file.clone(),
            hits: d.composer.hitsounds().clone(),
            path: d.path.clone(),
            // The mapset's files as the editor sees them, pending ones included.
            folder_files: {
                let mut files = d.files.clone();
                files.extend(d.pending.files().map(|file| file.name.clone()));
                files.sort();
                files.dedup();
                files
            },
            version: d.composer.history.version(),
            pending: d.pending.clone(),
            export_index_schema: d.export_index_schema.clone(),
        }
    }
}
/// What Copy did to one target, counted for the Export window.
#[derive(Clone, Debug, PartialEq)]
pub struct TargetCounts {
    pub path: PathBuf,
    /// Source moments matched to a target moment.
    pub matched: usize,
    /// Source moments with no target moment within Match within.
    pub unmatched: usize,
    /// Target moments given a new sound or volume.
    pub changed: usize,
    /// Target moments where a later source moment replaced an earlier one.
    pub collisions: usize,
    /// Target moments that kept their own sound to avoid a silent hitnormal.
    pub kept_from_silent: usize,
    /// Slider and spinner ends muted.
    pub muted: usize,
    /// Unmuted empty slider (and optional spinner) ends eligible for muting.
    pub mute_candidates: usize,
    /// Unmatched target gameplay object edges given the optional fallback sound.
    pub fallback_applied: usize,
}

pub struct WritePlan {
    pub label: String,
    pub files: Vec<PlannedFile>,
    pub(super) mixes: Vec<mixes::StagedMix>,
    /// The pending files the planned difficulties play, written with the mixes.
    pub(super) pending: Vec<mixes::StagedMix>,
    /// Where the files this plan creates are recorded.
    pub(super) ledger: Option<crate::pending::Ledger>,
    pub(super) combinations: Vec<crate::ExportCombination>,
    pub(super) generation: Option<PathBuf>,
    /// The difficulty Generate makes, and how many of the first `mixes` are Generate's own.
    /// Only these go into Generate's receipt; Copy's files and mixes never do.
    pub(super) generated: Option<(PathBuf, usize)>,
    include_slider_audio: bool,
    pub details: Vec<String>,
    /// Copy's counts per target, in target order. Empty for Generate.
    pub targets: Vec<TargetCounts>,
    /// Copy's per-moment outcomes per target path, in target order. Empty for Generate.
    pub(crate) moments: Vec<(PathBuf, Vec<dawsu_hitsounding::copy::MomentReport>)>,
    /// The target difficulties whose per-difficulty project should start with HS mode on.
    pub(super) hs_mode_targets: Vec<PathBuf>,
    /// Non-blocking osu! Ranking Criteria & playback warnings for newly staged mixes.
    pub sample_warnings: Vec<crate::sample_checks::SampleHealthReport>,
    /// The custom-index schema after this write, which replaces the mapset's; `None` without mixes.
    pub(super) export_index_schema: Option<std::collections::BTreeMap<String, u32>>,
    /// Slider tick green lines injected by `TickPolicy::Render`, keyed by target filename.
    pub(super) tick_writes: std::collections::BTreeMap<String, Vec<dawsu_hitsounding::tick_render::TickWrite>>,
    pub verification: ExportVerificationSummary,
    pub(crate) pending_snapshot: Option<crate::pending::Pending>,
    pub source: PathBuf,
    pub version: u64,
}
impl WritePlan {
    pub fn export_combinations(&self) -> &[crate::ExportCombination] {
        &self.combinations
    }

    pub fn includes_slider_audio(&self) -> bool {
        self.include_slider_audio
    }

    /// The base hitsound difficulty this plan writes, if Generate is part of it.
    pub fn generated_file(&self) -> Option<&Path> {
        self.generated.as_ref().map(|(path, _)| path.as_path())
    }

    pub fn mix_paths(&self) -> impl Iterator<Item = &Path> {
        self.mixes.iter().map(|mix| mix.path.as_path())
    }

    pub fn created_mix_paths(&self) -> impl Iterator<Item = &Path> {
        self.mixes.iter().filter(|mix| !mix.is_reused()).map(|mix| mix.path.as_path())
    }

    pub fn reused_mix_paths(&self) -> impl Iterator<Item = &Path> {
        self.mixes.iter().filter(|mix| mix.is_reused()).map(|mix| mix.path.as_path())
    }

    /// Total uncompressed bytes of newly staged (non-reused) mixes and pending samples.
    pub fn staged_new_bytes(&self) -> u64 {
        self.mixes.iter().chain(self.pending.iter()).filter(|mix| !mix.is_reused()).map(|mix| mix.wav_bytes().len() as u64).fold(0u64, u64::saturating_add)
    }

    /// Plain-English summary of per-object `.osu` volume updates, timing-line changes, and
    /// created vs. reused `.wav` mixes for the Write Review modal.
    pub fn volume_clarity_lines(&self) -> Vec<String> {
        let mut object_changes = 0usize;
        let mut timing_changes = 0usize;
        for target in &self.files {
            let summary = target.file.change_summary();
            object_changes += summary.hit_objects_changed;
            timing_changes += summary.green_lines_added + summary.green_lines_edited + summary.green_lines_removed;
        }
        let created_wav = self.created_mix_paths().count();
        let reused_wav = self.reused_mix_paths().count();
        let mut lines = Vec::new();
        if object_changes > 0 && timing_changes == 0 {
            lines.push(format!("Per-object .osu volumes only: {object_changes} object(s) updated, 0 new timing lines needed."));
        } else if timing_changes > 0 {
            lines.push(format!(
                "Per-object .osu changes: {object_changes} | Timing-line volume changes: {timing_changes} (used where shared moments or slider bodies need distinct volumes)."
            ));
        }
        if created_wav > 0 || reused_wav > 0 {
            let ext = if self.mixes.iter().all(|mix| mix.path.extension().is_some_and(|e| e.eq_ignore_ascii_case("ogg"))) {
                ".ogg"
            } else if self.mixes.iter().all(|mix| mix.path.extension().is_some_and(|e| e.eq_ignore_ascii_case("wav"))) {
                ".wav"
            } else {
                "sample file(s)"
            };
            lines.push(format!("Sample mixes: {created_wav} new {ext} created, {reused_wav} existing {ext} reused."));
        }
        lines
    }

    /// Plain-English osu! Ranking Criteria warnings and auto-fix notes for newly staged sample mixes.
    pub fn sample_warning_lines(&self) -> Vec<String> {
        let mut lines: Vec<String> = self.sample_warnings.iter().flat_map(crate::sample_checks::SampleHealthReport::warnings).collect();
        for mix in self.mixes.iter().filter(|mix| !mix.is_reused()) {
            let trimmed_ms = mix.trimmed_leading_silence_ms();
            if trimmed_ms >= 0.05 {
                let name = mix.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| mix.path.display().to_string());
                lines.push(format!("{name}: auto-fix trimmed {trimmed_ms:.1} ms of leading silence (layered sounds inside this mix moved earlier)."));
            }
        }
        lines
    }

    /// Inspects newly staged mixes in this plan and records any RC health warnings.
    pub(super) fn check_staged_mixes(&mut self) {
        self.sample_warnings.clear();
        for mix in self.mixes.iter().filter(|mix| !mix.is_reused()) {
            let name = mix.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| mix.path.display().to_string());
            if let Some(report) = crate::sample_checks::inspect_wav_bytes(name, mix.wav_bytes())
                && !report.is_healthy()
            {
                self.sample_warnings.push(report);
            }
        }
    }

    pub(super) fn mix_clip(&self, index: usize) -> Option<dawsu_audio::AudioClip> {
        self.mixes.get(index).map(mixes::StagedMix::clip)
    }

    pub(crate) fn clean_redundant_greenlines(&mut self) -> usize {
        let mut total = 0;
        for target in &mut self.files {
            let cleaned = dawsu_hitsounding::cleanup::clean_up_green_lines(&target.file);
            if cleaned.removed > 0 {
                target.replace_file(cleaned.file);
                total += cleaned.removed;
            }
        }
        if total > 0 {
            let noun = if total == 1 { "greenline" } else { "greenlines" };
            self.details.push(format!("Removed {total} redundant {noun}."));
        }
        total
    }

    /// The names of the pending files this plan writes into the mapset.
    pub(crate) fn pending_names(&self) -> Vec<String> {
        self.pending.iter().filter_map(|mix| mix.path.file_name()?.to_str().map(str::to_owned)).collect()
    }

    pub(crate) fn folder_listing_after_writes(&self) -> Vec<String> {
        let pending = crate::pending::Pending::default();
        let mut files = self.source.parent().filter(|root| root.exists()).and_then(|root| crate::pending::listing(root, &pending).ok()).unwrap_or_default();
        for mix in self.mixes.iter().chain(&self.pending) {
            if let Some(name) = mix.path.file_name().and_then(|n| n.to_str()) {
                files.push(name.to_owned());
            }
        }
        files.sort();
        files.dedup();
        files
    }

    /// Runs the full 4-part read-back verification across every planned `.osu` file and pre-warms
    /// every cached `.osu` line diff. Stores the result in `self.verification` even if any check fails.
    pub(crate) fn verify_and_finalize(
        &mut self,
        source: &Source,
        pre_envelope_errors: &HashMap<PathBuf, (Option<f64>, String)>,
        is_hitsound_only: bool,
    ) -> ExportVerificationSummary {
        self.pending_snapshot = Some(source.pending.clone());
        let input = build_verification_input(self.source.parent(), &self.files, &self.mixes, &self.pending, is_hitsound_only, true, Some(&source.pending));
        let summary = dawsu_export::verify::verify_planned_files(&mut self.files, pre_envelope_errors, &input);
        self.verification = summary.clone();
        summary
    }

    /// Hard pre-write verification gate for both `WritePlan::apply` and isolated hitsound-only export.
    pub fn verify_planned_files_for_export(&self, is_hitsound_only: bool) -> Result<(), String> {
        dawsu_export::verify::verify_planned_files_pre_write(&self.files, is_hitsound_only, || {
            build_verification_input(self.source.parent(), &self.files, &self.mixes, &self.pending, is_hitsound_only, false, self.pending_snapshot.as_ref())
        })
    }

    /// Hard pre-write verification gate for Direct `WritePlan::apply`.
    pub fn verify_planned_files_for_apply(&self) -> Result<(), String> {
        self.verify_planned_files_for_export(false)
    }

    /// Adds the pending files the planned difficulties play, then checks that each plays from
    /// the mapset after the write what the editor plays (the Save check).
    pub(super) fn add_pending(&mut self, source: &Source) -> Result<(), String> {
        let root = source.path.parent().ok_or("Missing mapset folder")?;
        let mix_names: Vec<String> = self.mixes.iter().filter_map(|mix| mix.path.file_name()?.to_str().map(str::to_owned)).collect();
        let mut used = std::collections::BTreeMap::new();
        for target in &self.files {
            for (name, bytes) in crate::pending::used(&target.file, root, &source.pending, &mix_names)? {
                used.entry(name.to_ascii_lowercase()).or_insert((name, bytes));
            }
        }
        self.ledger = source.pending.ledger();
        self.pending_snapshot = Some(source.pending.clone());
        self.pending = used.into_values().map(|(name, bytes)| mixes::StagedMix::pending(root, &name, bytes)).collect();
        let pending_names = self.pending_names();
        let skip: Vec<&Path> = self.files.iter().map(|f| f.path.as_path()).collect();
        crate::pending::check_indexes_free_except(root, &skip, &pending_names)?;
        let writes = [mix_names.clone(), pending_names].concat();
        let mut editor = crate::pending::listing(root, &source.pending)?;
        editor.extend(mix_names);
        editor.sort();
        for target in &self.files {
            crate::pending::check_written(&target.file, root, &writes, &editor, &source.pending)?;
        }
        Ok(())
    }
    pub fn apply(&self, backups: &Path, cancel: &dyn Fn() -> bool) -> Result<usize, String> {
        self.verify_planned_files_for_apply()?;
        // One all-or-nothing write: the mixes, then the pending files the difficulties play.
        let publication = mixes::publish(self.mixes.iter().chain(&self.pending), self.ledger.as_ref(), cancel)?;
        let policy = BackupPolicy::new(backups, 20);
        let mut written: Vec<&PlannedFile> = Vec::new();
        for target in &self.files {
            let outcome = if cancel() {
                Err("Write cancelled".into())
            } else {
                let result = if let Some(expected) = &target.expected {
                    target.file.save_over_expected(&target.path, expected, &policy)
                } else {
                    safe_write::create(&target.path, &target.file.to_bytes())
                        .map(|()| SaveOutcome::Saved { warnings: Vec::new() })
                        .map_err(dawsu_osu_format::Error::Write)
                };
                result.map_err(|e| e.to_string()).and_then(|outcome| match outcome {
                    SaveOutcome::Saved { .. } | SaveOutcome::NothingToSave => Ok(()),
                    other => Err(format!("{}: {}", dawsu_foundation::display_path(&target.path), crate::refusals::write(&other))),
                })
            };
            if let Err(error) = outcome {
                let mut kept = Vec::new();
                for previous in written.into_iter().rev() {
                    let now = std::fs::read(&previous.path).ok();
                    if now.as_deref() != Some(previous.file.to_bytes().as_slice()) {
                        kept.push(dawsu_foundation::display_path(&previous.path));
                        continue;
                    }
                    if let Some(original) = &previous.expected {
                        let restore = OsuFile::read(original.clone()).file.save_over_expected(&previous.path, &previous.file.to_bytes(), &policy);
                        if !matches!(restore, Ok(SaveOutcome::Saved { .. } | SaveOutcome::NothingToSave)) {
                            kept.push(dawsu_foundation::display_path(&previous.path));
                        }
                    } else if std::fs::remove_file(&previous.path).is_err() {
                        kept.push(dawsu_foundation::display_path(&previous.path));
                    }
                }
                // A target that could not be restored may still reference these files.
                if kept.is_empty() {
                    return Err(publication.failed(format!("{error}. Previous targets were restored.")));
                }
                publication.keep();
                return Err(format!("{error}. These files had newer changes or could not be restored and were kept: {}", kept.join(", ")));
            }
            written.push(target);
        }
        publication.keep();
        Ok(written.len())
    }
}
fn build_verification_input<'a>(
    root: Option<&'a Path>,
    files: &[PlannedFile],
    mixes: &[mixes::StagedMix],
    pending: &[mixes::StagedMix],
    is_hitsound_only: bool,
    include_mix_indexes: bool,
    pending_snapshot: Option<&'a crate::pending::Pending>,
) -> dawsu_export::verify::VerificationInput<'a> {
    let mix_names: Vec<String> = mixes.iter().filter_map(|mix| mix.path.file_name()?.to_str().map(str::to_owned)).collect();
    let pending_names: Vec<String> = pending.iter().filter_map(|mix| mix.path.file_name()?.to_str().map(str::to_owned)).collect();
    let mut newly_created_mix_names: Vec<String> = if include_mix_indexes {
        mixes.iter().filter(|mix| !mix.is_reused()).filter_map(|mix| mix.path.file_name()?.to_str().map(str::to_owned)).collect()
    } else {
        Vec::new()
    };
    newly_created_mix_names.extend(pending_names.iter().cloned());
    let staged_validity_error = dawsu_export::verify::validate_staged_samples(mixes.iter().chain(pending).map(|mix| (mix.path.as_path(), mix.wav_bytes())));
    let planned_write_names = [mix_names.clone(), pending_names].concat();
    let planned_write_lower: HashSet<String> = planned_write_names.iter().map(|n| n.to_ascii_lowercase()).collect();
    let mut after_disk_files = root
        .filter(|r| r.exists())
        .and_then(|r| {
            let empty_pending = crate::pending::Pending::default();
            crate::pending::listing(r, &empty_pending).ok()
        })
        .unwrap_or_default();
    after_disk_files.extend(planned_write_names.iter().cloned());
    after_disk_files.sort();
    after_disk_files.dedup();

    let mut editor_files = match (root.filter(|r| r.exists()), pending_snapshot) {
        (Some(r), Some(pending)) => crate::pending::listing(r, pending).unwrap_or_else(|_| after_disk_files.clone()),
        _ => after_disk_files.clone(),
    };
    editor_files.extend(mix_names);
    editor_files.sort();
    editor_files.dedup();

    let skip_paths: Vec<PathBuf> = files.iter().map(|f| f.path.clone()).collect();
    dawsu_export::verify::VerificationInput {
        root,
        is_hitsound_only,
        planned_write_names,
        planned_write_lower,
        after_disk_files,
        check_samples: Box::new(move |root, reparsed, planned_write_names| {
            let staged_res = if let Some(ref err) = staged_validity_error { Err(err.clone()) } else { Ok(()) };
            let written_res = if let Some(pending) = pending_snapshot {
                crate::pending::check_written(reparsed, root, planned_write_names, &editor_files, pending)
            } else {
                Ok(())
            };
            let skip: Vec<&Path> = skip_paths.iter().map(PathBuf::as_path).collect();
            let index_res = if is_hitsound_only { Ok(()) } else { crate::pending::check_indexes_free_except(root, &skip, &newly_created_mix_names) };
            staged_res.and(written_res).and(index_res)
        }),
    }
}

fn display_file_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| dawsu_foundation::display_path(path))
}
fn folder(source: &Source) -> Result<Vec<(String, Option<String>)>, String> {
    let root = source.path.parent().ok_or("Missing mapset folder")?;
    let mut result = Vec::new();
    for entry in std::fs::read_dir(root).map_err(|e| e.to_string())? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("osu")) {
            let file = OsuFile::read(std::fs::read(&path).map_err(|e| e.to_string())?).file;
            result.push((display_file_name(&path), file.value("Metadata", "Version")));
        }
    }
    Ok(result)
}
pub fn generate(source: &Source, cancel: &dyn Fn() -> bool) -> Result<WritePlan, String> {
    generate_report(source, Path::new(""), None, None, false, cancel, &mut Vec::new(), &mut |_, _| {})
}
#[allow(clippy::too_many_arguments)]
pub(super) fn generate_report(
    source: &Source,
    defaults: &Path,
    settings: Option<&crate::ExportSettings>,
    projects: Option<&Path>,
    include_slider_audio: bool,
    cancel: &dyn Fn() -> bool,
    diagnostics: &mut Vec<OutputProblem>,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<WritePlan, String> {
    generate_report_with_options_and_format(
        source,
        defaults,
        settings,
        projects,
        include_slider_audio,
        false,
        mixes::MixFormat::Wav16,
        cancel,
        diagnostics,
        progress,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn generate_report_with_options(
    source: &Source,
    defaults: &Path,
    settings: Option<&crate::ExportSettings>,
    projects: Option<&Path>,
    include_slider_audio: bool,
    auto_fix_staged_mixes: bool,
    cancel: &dyn Fn() -> bool,
    diagnostics: &mut Vec<OutputProblem>,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<WritePlan, String> {
    generate_report_with_options_and_format(
        source,
        defaults,
        settings,
        projects,
        include_slider_audio,
        auto_fix_staged_mixes,
        mixes::MixFormat::Wav16,
        cancel,
        diagnostics,
        progress,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn generate_report_with_options_and_format(
    source: &Source,
    defaults: &Path,
    settings: Option<&crate::ExportSettings>,
    projects: Option<&Path>,
    include_slider_audio: bool,
    auto_fix_staged_mixes: bool,
    format: mixes::MixFormat,
    cancel: &dyn Fn() -> bool,
    diagnostics: &mut Vec<OutputProblem>,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<WritePlan, String> {
    generate_report_for_version(
        source,
        dawsu_hitsounding::generate::HITSOUNDS_VERSION,
        defaults,
        settings,
        projects,
        include_slider_audio,
        auto_fix_staged_mixes,
        format,
        cancel,
        diagnostics,
        progress,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn generate_report_for_version(
    source: &Source,
    version: &str,
    defaults: &Path,
    settings: Option<&crate::ExportSettings>,
    projects: Option<&Path>,
    include_slider_audio: bool,
    auto_fix_staged_mixes: bool,
    format: mixes::MixFormat,
    cancel: &dyn Fn() -> bool,
    diagnostics: &mut Vec<OutputProblem>,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<WritePlan, String> {
    let name = source.path.file_name().ok_or("Missing source filename")?.to_string_lossy();
    let root = source.path.parent().ok_or("Missing mapset folder")?;
    let file_name = dawsu_hitsounding::generate::file_name_for(&source.file, &name, version);
    let generation = projects.map(|projects| generate_receipt::path(projects, &source.path));
    let previous = if version.eq_ignore_ascii_case(dawsu_hitsounding::generate::HITSOUNDS_VERSION) {
        generate_receipt::previous(generation.as_deref(), &root.join(&file_name))?
    } else {
        None
    };
    let mut siblings = folder(source)?;
    if previous.is_some() {
        siblings.retain(|(sibling, _)| sibling != &file_name);
    }
    match dawsu_hitsounding::generate::generate_with_version(&source.hits, &source.file, &name, version, &siblings, cancel, progress) {
        GenerateOutcome::Planned { file, file_name, problems, expected_hitsounds } => {
            let target = root.join(file_name);
            let old_bytes = previous.as_ref().map_or(&[][..], |output| output.bytes.as_slice());
            let old_mixes = previous.as_ref().map_or(&[][..], |output| output.mixes.as_slice());
            let can_mix = problems.iter().all(|problem| mixes::can_render(problem, dawsu_hitsounding::Placement::OnObjects));
            let staged = if problems.is_empty() {
                Ok((file, mixes::MixFiles::default()))
            } else if can_mix {
                crate::mixes::stage_in_file_with_options(
                    &source.hits,
                    file,
                    &problems,
                    root,
                    defaults,
                    old_bytes,
                    dawsu_hitsounding::Placement::OnObjects,
                    &[],
                    settings,
                    old_mixes,
                    2,
                    format,
                    &source.pending,
                    auto_fix_staged_mixes,
                    crate::export_manifest::SingleSampleFormat::MatchMixFormat,
                    &source.export_index_schema,
                    None,
                    cancel,
                )
            } else {
                Err(format!("Generate needs fixes at {} places. No files were written.", problems.len()))
            };
            let (mut file, mut mixes) = staged.inspect_err(|error| {
                diagnostics.extend(problems.iter().map(|problem| {
                    let diagnostic = OutputProblem::new(problem, &target, &source.path);
                    if can_mix { diagnostic.with_message(error) } else { diagnostic }
                }));
            })?;
            let mut slider_expected = None;
            if include_slider_audio {
                let (slider_mixes, slider_hits) = crate::slider_export::stage(
                    &crate::slider_export::StageInput { source, root, defaults, previous: old_bytes, already_staged: &mixes.staged, format },
                    &mut file,
                    cancel,
                )?;
                mixes.staged.extend(slider_mixes);
                slider_expected = slider_hits;
            }
            let verify_expectation = match if include_slider_audio {
                slider_expected.or(mixes.verified_hits).or_else(|| expected_hitsounds.map(|h| *h))
            } else {
                mixes.verified_hits.or_else(|| expected_hitsounds.map(|h| *h))
            } {
                Some(hits) => VerifyExpectation::Hitsounds(hits),
                None => VerifyExpectation::NewEmptyDiff,
            };
            let details = if previous.is_some() {
                "The earlier generated difficulty will be replaced after creating a backup."
            } else {
                "A new hitsound difficulty is created. The editing difficulty is unchanged."
            };
            let mut plan = WritePlan {
                label: "Generate hitsound difficulty".into(),
                generated: Some((target.clone(), mixes.staged.len())),
                files: vec![PlannedFile::new(target.clone(), file, previous.map(|output| output.bytes), verify_expectation, true, Some(&source.file), None)],
                pending: Vec::new(),
                ledger: None,
                mixes: mixes.staged,
                combinations: mixes.combinations,
                generation,
                include_slider_audio,
                details: vec![details.into()],
                targets: Vec::new(),
                moments: Vec::new(),
                hs_mode_targets: vec![target.clone()],
                sample_warnings: Vec::new(),
                export_index_schema: Some(mixes.index_schema),
                tick_writes: Default::default(),
                verification: Default::default(),
                pending_snapshot: None,
                source: source.path.clone(),
                version: source.version,
            };
            plan.add_pending(source)?;
            plan.check_staged_mixes();
            Ok(plan)
        }
        other => Err(crate::refusals::generate(&other)),
    }
}
pub fn new_diff(source: &Source, name: &str) -> Result<WritePlan, String> {
    match dawsu_hitsounding::generate::new_hitsound_diff(&source.file, &display_file_name(&source.path), name, &folder(source)?) {
        NewDiff::Planned { mut file, file_name } => {
            // It opens in HS mode, which writes on objects only: its lines must name the skin samples.
            dawsu_hitsounding::generate::skin_index_timing(&mut file);
            let target_path = source.path.parent().ok_or_else(|| "Missing mapset folder".to_string())?.join(file_name);
            Ok(WritePlan {
                label: "New hitsound difficulty".into(),
                mixes: Vec::new(),
                pending: Vec::new(),
                ledger: None,
                combinations: Vec::new(),
                targets: Vec::new(),
                moments: Vec::new(),
                generation: None,
                generated: None,
                include_slider_audio: false,
                files: vec![PlannedFile::new(target_path.clone(), file, None, VerifyExpectation::NewEmptyDiff, false, Some(&source.file), None)],
                details: vec!["All gameplay objects are removed in the new difficulty; the source stays unchanged.".into()],
                hs_mode_targets: vec![target_path],
                sample_warnings: Vec::new(),
                export_index_schema: Default::default(),
                tick_writes: Default::default(),
                verification: Default::default(),
                pending_snapshot: None,
                source: source.path.clone(),
                version: source.version,
            })
        }
        other => Err(crate::refusals::new_difficulty(&other)),
    }
}
pub fn copy(source: &Source, targets: &[PathBuf], options: &CopyOptions, cancel: &dyn Fn() -> bool) -> Result<WritePlan, String> {
    copy_report(source, Path::new(""), targets, options, cancel, &mut Vec::new(), &mut |_, _| {})
}
pub(super) fn copy_report(
    source: &Source,
    defaults: &Path,
    targets: &[PathBuf],
    options: &CopyOptions,
    cancel: &dyn Fn() -> bool,
    diagnostics: &mut Vec<OutputProblem>,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<WritePlan, String> {
    copy_after(
        source,
        defaults,
        targets,
        options,
        Vec::new(),
        false,
        mixes::MixFormat::Wav16,
        crate::export_manifest::SingleSampleFormat::default(),
        dawsu_hitsounding::index_packing::AdditionOnlyNormal::Difficulty,
        cancel,
        diagnostics,
        progress,
    )
}
/// Copy, planned after mixes staged earlier in the same write, so no index or name is taken twice.
#[allow(clippy::too_many_arguments)]
fn copy_after(
    source: &Source,
    defaults: &Path,
    targets: &[PathBuf],
    options: &CopyOptions,
    already_staged: Vec<mixes::StagedMix>,
    auto_fix_staged_mixes: bool,
    format: mixes::MixFormat,
    single_format: crate::export_manifest::SingleSampleFormat,
    addition_only_normal: dawsu_hitsounding::index_packing::AdditionOnlyNormal,
    cancel: &dyn Fn() -> bool,
    diagnostics: &mut Vec<OutputProblem>,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<WritePlan, String> {
    if targets.is_empty() {
        return Err("Choose at least one target difficulty".into());
    }
    let root = source.path.parent().ok_or("Missing mapset folder")?.canonicalize().map_err(|e| e.to_string())?;
    let mut copy_opts = options.clone();
    copy_opts.addition_only_normal = addition_only_normal;
    let reserved_silent_index = if addition_only_normal == dawsu_hitsounding::index_packing::AdditionOnlyNormal::Silent {
        let mut occupied = mixes::occupied_indexes(&root, &source.pending)?;
        occupied.extend(already_staged.iter().filter_map(|m| m.index));
        let mut candidate = copy_opts.start_index.max(2);
        while candidate <= i32::MAX as u32 && occupied.contains(&candidate) {
            candidate += 1;
        }
        if candidate <= i32::MAX as u32 {
            copy_opts.silent_normal_index = Some(candidate);
            Some(candidate)
        } else {
            None
        }
    } else {
        None
    };
    let mut seen = HashSet::new();
    let mut paths = Vec::new();
    let mut files = Vec::new();
    let mut baseline_warnings = Vec::new();
    for target in targets {
        let path = target.canonicalize().map_err(|e| e.to_string())?;
        if path == source.path {
            return Err("The Copy source cannot also be a target".into());
        }
        if path.parent() != Some(root.as_path()) {
            return Err("Copy targets must be difficulties in this mapset".into());
        }
        if !seen.insert(path.clone()) {
            return Err("A Copy target was selected twice".into());
        }
        let read = OsuFile::read(std::fs::read(&path).map_err(|e| e.to_string())?);
        baseline_warnings.push(dawsu_export::verify::warning_counts_from_slice(&read.warnings));
        files.push(read.file);
        paths.push(path);
    }
    let mut silence = std::collections::HashMap::new();
    let mut is_silent = |file: &str| {
        *silence.entry(file.to_owned()).or_insert_with(|| {
            source
                .pending
                .get(file)
                .map(|kept| Ok(kept.path.clone()))
                .unwrap_or_else(|| crate::safe_child(&root, file))
                .and_then(|path| dawsu_audio::decode_with_cancel(&path, cancel))
                .is_ok_and(|clip| clip.samples.iter().all(|sample| sample.abs() < 1.0e-4))
        })
    };
    let mut copy_folder_files = source.folder_files.clone();
    if let Some(silent_idx) = reserved_silent_index {
        let silent_name = format!("normal-hitnormal{silent_idx}.wav");
        if !copy_folder_files.iter().any(|n| n.eq_ignore_ascii_case(&silent_name)) {
            copy_folder_files.push(silent_name);
            copy_folder_files.sort();
        }
    }
    let outcomes = match dawsu_hitsounding::copy::copy_hitsounds_with_silence(
        &source.hits,
        &source.file,
        &files,
        &copy_folder_files,
        &copy_opts,
        &mut is_silent,
        cancel,
        progress,
    ) {
        CopyOutcome::Targets(outcomes) => outcomes,
        other => return Err(crate::refusals::copy(&other)),
    };
    let earlier = already_staged.len();
    let mut plan = WritePlan {
        label: "Copy hitsounds".into(),
        mixes: already_staged,
        pending: Vec::new(),
        ledger: None,
        combinations: Vec::new(),
        generation: None,
        generated: None,
        include_slider_audio: false,
        files: Vec::new(),
        details: Vec::new(),
        targets: Vec::new(),
        moments: Vec::new(),
        hs_mode_targets: Vec::new(),
        sample_warnings: Vec::new(),
        export_index_schema: Some(source.export_index_schema.clone()),
        tick_writes: Default::default(),
        verification: Default::default(),
        pending_snapshot: None,
        source: source.path.clone(),
        version: source.version,
    };
    let mut refused = None;
    for (((outcome, path), original), target_warnings) in outcomes.into_iter().zip(paths).zip(files).zip(baseline_warnings) {
        match outcome {
            TargetOutcome::Planned(target) => {
                let expected = original.original_bytes().to_vec();
                let can_mix = target.problems.iter().all(|problem| mixes::can_render(problem, dawsu_hitsounding::Placement::GreenLines));
                let staged = if target.problems.is_empty() {
                    Ok((target.file, mixes::MixFiles::default()))
                } else if can_mix {
                    mixes::stage_in_file_with_options(
                        &source.hits,
                        target.file,
                        &target.problems,
                        &root,
                        defaults,
                        &expected,
                        dawsu_hitsounding::Placement::GreenLines,
                        &plan.mixes,
                        None,
                        &[],
                        copy_opts.start_index,
                        format,
                        &source.pending,
                        auto_fix_staged_mixes,
                        single_format,
                        plan.export_index_schema.as_ref().unwrap_or(&source.export_index_schema),
                        reserved_silent_index,
                        cancel,
                    )
                } else {
                    Err(format!("{} hits need a sample mix or green-line fix before Copy", target.problems.len()))
                };
                let (mut file, mixes) = match staged {
                    Ok(staged) => staged,
                    Err(error) => {
                        refused.get_or_insert_with(|| format!("{}: {error}", difficulty_label(&original, &path)));
                        diagnostics.extend(target.problems.iter().map(|problem| {
                            let diagnostic = OutputProblem::new(problem, &path, &path);
                            if can_mix { diagnostic.with_message(&error) } else { diagnostic }
                        }));
                        continue;
                    }
                };
                plan.export_index_schema.get_or_insert_default().extend(mixes.index_schema);
                plan.targets.push(TargetCounts {
                    path: path.clone(),
                    matched: target.matched,
                    unmatched: target.dropped.len(),
                    changed: target.changed,
                    collisions: target.collisions.len(),
                    kept_from_silent: target.kept_from_silent,
                    muted: target.muted,
                    mute_candidates: target.mute_candidates,
                    fallback_applied: target.fallback_applied,
                });
                plan.moments.push((path.clone(), target.moments));
                plan.details.push(format!("{}: {} matched, {} unmatched source moments", display_file_name(&path), target.matched, target.dropped.len()));
                for collision in &target.collisions {
                    let displaced = collision.displaced_source_times.iter().map(|time| format!("{} ms", time.ms())).collect::<Vec<_>>().join(", ");
                    plan.details.push(format!(
                        "{} · {} ms: source at {} ms won; replaced {displaced}.",
                        display_file_name(&path),
                        collision.target_time.ms(),
                        collision.winning_source_time.ms(),
                    ));
                }
                if target.merged > 0 {
                    let noun = if target.merged == 1 { "hit point" } else { "hit points" };
                    plan.details.push(format!("{}: {} {noun} merged nearby source hits.", display_file_name(&path), target.merged,));
                }
                if target.kept_from_silent > 0 {
                    plan.details.push(format!(
                        "{}: {} hit points kept their own sound to avoid a silent hitnormal.",
                        display_file_name(&path),
                        target.kept_from_silent,
                    ));
                }
                plan.mixes.extend(mixes.staged);
                mixes::stage_timed_copy_with_options(
                    &source.hits,
                    &mut file,
                    &path,
                    defaults,
                    &target.slider_placements,
                    &mut plan.mixes,
                    &mut plan.details,
                    &source.pending,
                    format,
                    auto_fix_staged_mixes,
                    single_format,
                    cancel,
                    earlier,
                )?;
                let verify_hits = mixes.verified_hits.unwrap_or(target.expected_hitsounds);
                plan.files.push(PlannedFile::new(
                    path,
                    file,
                    Some(expected),
                    VerifyExpectation::Hitsounds(verify_hits),
                    false,
                    Some(&original),
                    Some(target_warnings),
                ));
            }
            other => return Err(format!("{}: {}", path.display(), crate::refusals::copy_target(&other))),
        }
    }
    if let Some(refused) = refused {
        return Err(refused);
    }
    if let Some(silent_idx) = reserved_silent_index {
        let used = plan.files.iter().any(|planned| {
            planned.file.hit_objects().iter().any(|obj| {
                obj.hit_sample().is_some_and(|hs| hs.index as u32 == silent_idx)
                    || matches!(
                        obj.kind(),
                        dawsu_osu_format::ObjectKind::Slider(slider)
                            if slider.edge_sets.as_ref().is_some_and(|edges| {
                                edges.iter().flatten().any(|edge| edge.index as u32 == silent_idx)
                            })
                    )
            }) || planned.file.timing_points().iter().any(|tp| tp.sample_index().is_some_and(|i| i as u32 == silent_idx))
        });
        if used {
            plan.mixes.push(mixes::StagedMix::indexed_bytes(
                &root,
                &format!("normal-hitnormal{silent_idx}.wav"),
                silent_idx,
                dawsu_hitsounding::index_packing::STANDARD_SILENT_WAV.to_vec(),
            ));
        }
    }
    plan.add_pending(source)?;
    plan.check_staged_mixes();
    Ok(plan)
}
/// The Export window's one write: the base hitsound difficulty (Generate) when chosen, then Copy
/// into the included difficulties. Copy is planned after Generate's mixes, and everything is
/// written or rolled back together.
pub(super) struct ExportConfig<'a> {
    pub defaults: &'a Path,
    pub settings: Option<&'a crate::ExportSettings>,
    pub projects: Option<&'a Path>,
    pub options: &'a crate::ExportOptions,
}

pub(super) fn export_report(
    source: &Source,
    config: &ExportConfig<'_>,
    cancel: &dyn Fn() -> bool,
    diagnostics: &mut Vec<OutputProblem>,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<WritePlan, String> {
    let ExportConfig { defaults, settings, projects, options } = *config;
    if !options.base {
        return copy_after(
            source,
            defaults,
            &options.targets,
            &options.copy,
            Vec::new(),
            options.auto_fix_staged_mixes,
            options.mix_format,
            options.single_format,
            options.addition_only_normal,
            cancel,
            diagnostics,
            progress,
        );
    }
    let mut generate_total = 0;
    let mut base = generate_report_with_options_and_format(
        source,
        defaults,
        settings,
        projects,
        options.slider_audio,
        options.auto_fix_staged_mixes,
        options.mix_format,
        cancel,
        diagnostics,
        &mut |done, total| {
            generate_total = total;
            progress(done, total);
        },
    )?;
    if options.targets.is_empty() {
        return Ok(base);
    }
    let generated = base.generated.clone().ok_or("Generate must write one difficulty.")?;
    let base_name = generated.0.file_name().map(|name| name.to_string_lossy().to_lowercase());
    if options.targets.iter().any(|target| target.file_name().map(|name| name.to_string_lossy().to_lowercase()) == base_name) {
        return Err("The base hitsound difficulty cannot also be a Copy target.".into());
    }
    let mut plan = copy_after(
        source,
        defaults,
        &options.targets,
        &options.copy,
        std::mem::take(&mut base.mixes),
        options.auto_fix_staged_mixes,
        options.mix_format,
        options.single_format,
        options.addition_only_normal,
        cancel,
        diagnostics,
        &mut |done, total| progress(generate_total + done, generate_total + total),
    )?;
    let mut files = base.files;
    files.append(&mut plan.files);
    let mut details = base.details;
    details.append(&mut plan.details);
    let mut merged_schema = base.export_index_schema;
    merged_schema.get_or_insert_default().extend(plan.export_index_schema.unwrap_or_default());
    let mut export = WritePlan {
        label: "Export hitsounds".into(),
        files,
        mixes: plan.mixes,
        // Recomputed below over every difficulty the export writes.
        pending: Vec::new(),
        ledger: None,
        combinations: base.combinations,
        generation: base.generation,
        generated: Some(generated),
        include_slider_audio: base.include_slider_audio,
        details,
        targets: plan.targets,
        moments: plan.moments,
        hs_mode_targets: base.hs_mode_targets,
        sample_warnings: Vec::new(),
        export_index_schema: merged_schema,
        tick_writes: Default::default(),
        verification: Default::default(),
        pending_snapshot: None,
        source: plan.source,
        version: plan.version,
    };
    export.add_pending(source)?;
    export.check_staged_mixes();
    Ok(export)
}

/// The name a mapper knows a difficulty by: its `Version`, else its file name.
fn difficulty_label(file: &OsuFile, path: &Path) -> String {
    file.value("Metadata", "Version")
        .filter(|version| !version.trim().is_empty())
        .unwrap_or_else(|| path.file_stem().map_or_else(|| path.display().to_string(), |stem| stem.to_string_lossy().into_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refused_copy_target_is_named_by_its_difficulty_not_its_path() {
        // `\` separates folders only on Windows, so other systems get a path in their own spelling.
        let path = if cfg!(windows) {
            Path::new(r"\\?\F:\osu!\Songs\1 A - B\A - B (C) [Insane].osu")
        } else {
            Path::new("/osu!/Songs/1 A - B/A - B (C) [Insane].osu")
        };
        let named = OsuFile::read(b"osu file format v14\n[Metadata]\nVersion:Akitoshi's Insane\n".to_vec()).file;
        assert_eq!(difficulty_label(&named, path), "Akitoshi's Insane");
        let unnamed = OsuFile::read(b"osu file format v14\n[Metadata]\nVersion: \n".to_vec()).file;
        assert_eq!(difficulty_label(&unnamed, path), "A - B (C) [Insane]");
    }

    #[test]
    fn volume_clarity_lines_reports_created_and_reused_mixes() {
        let dir = std::env::temp_dir().join("dawsu-output-clarity-test");
        let plan = WritePlan {
            label: "Test".into(),
            files: Vec::new(),
            mixes: vec![mixes::StagedMix::pending(&dir, "new_mix.wav", vec![1, 2, 3])],
            pending: Vec::new(),
            ledger: None,
            combinations: Vec::new(),
            generation: None,
            generated: None,
            include_slider_audio: false,
            details: Vec::new(),
            targets: Vec::new(),
            moments: Vec::new(),
            hs_mode_targets: Vec::new(),
            sample_warnings: Vec::new(),
            export_index_schema: Default::default(),
            tick_writes: Default::default(),
            verification: Default::default(),
            pending_snapshot: None,
            source: dir.join("map.osu"),
            version: 1,
        };
        let lines = plan.volume_clarity_lines();
        assert_eq!(plan.created_mix_paths().count(), 1);
        assert_eq!(plan.reused_mix_paths().count(), 0);
        assert!(lines.iter().any(|l| l.contains("1 new .wav created, 0 existing .wav reused")));
    }

    #[test]
    fn verify_and_finalize_blocks_tampered_output_and_apply_writes_nothing() {
        let scratch = dawsu_test_support::Scratch::new("verify-tamper");
        let map_path = scratch.path("src.osu");
        let target_path = scratch.path("dst.osu");
        let src_bytes = b"osu file format v14\n\n[General]\nMode:0\nAudioFilename:a.mp3\n\n[Metadata]\nVersion:Src\n\n[Events]\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,2,0:0:0:0:\n";
        let dst_bytes = b"osu file format v14\n\n[General]\nMode:0\nAudioFilename:a.mp3\n\n[Metadata]\nVersion:Dst\n\n[Events]\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";
        std::fs::write(&map_path, src_bytes).unwrap();
        std::fs::write(&target_path, dst_bytes).unwrap();
        let mut doc = crate::Document::read(&map_path).unwrap();
        let source = Source::from_document(&doc);
        let mut diagnostics = Vec::new();
        let mut plan =
            copy_report(&source, Path::new(""), std::slice::from_ref(&target_path), &CopyOptions::default(), &|| false, &mut diagnostics, &mut |_, _| {})
                .unwrap();
        // Tamper with the planned file so verification catches the hitsound mismatch.
        let tampered_bytes = b"osu file format v14\n\n[General]\nMode:0\nAudioFilename:a.mp3\n\n[Metadata]\nVersion:Dst\n\n[Events]\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";
        plan.files[0].replace_file(OsuFile::read(tampered_bytes.to_vec()).file);
        let summary = plan.verify_and_finalize(&source, &HashMap::new(), false);
        assert!(!summary.passed);
        assert_eq!(summary.failed_files, 1);
        let err = plan.apply(&scratch.path("backups"), &|| false).unwrap_err();
        assert!(err.contains("Save verification stopped"), "unexpected error: {err}");
        assert_eq!(std::fs::read(&target_path).unwrap(), dst_bytes);
        let _ = &mut doc;
    }
}

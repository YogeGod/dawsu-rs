//! Copy planning, pending-file attachment, verification input building, and transactional `WritePlan::apply`.

use super::plan::{difficulty_label, display_file_name};
use super::{PlannedFile, Source, TargetCounts, VerifyExpectation, WritePlan};
use crate::{OutputProblem, mixes};
use dawsu_foundation::safe_write::{self, BackupPolicy};
use dawsu_hitsounding::copy::{CopyOptions, CopyOutcome, TargetOutcome};
use dawsu_osu_format::{OsuFile, SaveOutcome};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

impl WritePlan {
    /// Adds the pending files the planned difficulties play, then checks that each plays from
    /// the mapset after the write what the editor plays (the Save check).
    pub(crate) fn add_pending(&mut self, source: &Source) -> Result<(), String> {
        let root = source.path.parent().ok_or("Missing mapset folder")?;
        let mix_names: Vec<String> = self.mixes.iter().filter_map(|mix| mix.path.file_name()?.to_str().map(str::to_owned)).collect();
        let mut used = std::collections::BTreeMap::new();
        for target in &self.files {
            for (name, bytes, overwrite) in crate::pending::used(&target.file, root, &source.pending, &mix_names)? {
                used.entry(name.to_ascii_lowercase()).or_insert((name, bytes, overwrite));
            }
        }
        self.ledger = source.pending.ledger();
        self.pending_snapshot = Some(source.pending.clone());
        self.pending = used
            .into_values()
            .map(|(name, bytes, overwrite)| mixes::StagedMix::checked_pending(root, &source.pending, &name, bytes, overwrite))
            .collect::<Result<_, _>>()?;
        let pending_names = self.pending_names();
        let non_overwrite_pending_names: Vec<String> =
            self.pending.iter().filter(|mix| mix.overwrite_digest.is_none()).filter_map(|mix| mix.path.file_name()?.to_str().map(str::to_owned)).collect();
        let skip: Vec<&Path> = self.files.iter().map(|f| f.path.as_path()).collect();
        crate::pending::check_indexes_free_except(root, &skip, &non_overwrite_pending_names)?;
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

pub(super) fn build_verification_input<'a>(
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

pub fn copy(source: &Source, targets: &[PathBuf], options: &CopyOptions, cancel: &dyn Fn() -> bool) -> Result<WritePlan, String> {
    copy_report(source, Path::new(""), targets, options, cancel, &mut Vec::new(), &mut |_, _| {})
}

pub(crate) fn copy_report(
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
pub(super) fn copy_after(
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
                .and_then(|path| dawsu_export::rc_master::decode_or_blank(&path, cancel))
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
        starter: None,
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

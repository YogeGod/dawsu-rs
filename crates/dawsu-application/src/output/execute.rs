//! Copy planning, pending-file attachment, verification input building, and transactional `WritePlan::apply`.

use super::cycle;
use super::left_out::{SkippedTarget, Sounds, stage_target};
use super::plan::{difficulty_label, display_file_name};
use super::{OwnHits, PlannedFile, Silence, Source, TargetCounts, VerifyExpectation, WritePlan};
use crate::mixes::Rule;
use crate::{AdditionOnlyNormal, OutputProblem, SilentHitnormals, mixes};
use dawsu_foundation::SampleIdentity;
use dawsu_foundation::safe_write::{self, BackupPolicy};
use dawsu_hitsounding::copy::{CopyOptions, CopyOutcome, TargetOutcome, TargetPlan};
use dawsu_osu_format::{OsuFile, SaveOutcome};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};

impl WritePlan {
    /// Adds the pending files the planned difficulties play, then checks that each plays from
    /// the mapset after the write what the editor plays (the Save check).
    pub(crate) fn add_pending(&mut self, source: &Source) -> Result<(), String> {
        let root = source.path.parent().ok_or("Missing mapset folder")?;
        let mix_names: Vec<String> = self.mixes.iter().filter_map(|mix| mix.path.file_name()?.to_str().map(str::to_owned)).collect();
        let (mut used, mut played) = (BTreeMap::new(), BTreeSet::new());
        for target in &self.files {
            played.extend(crate::pending::played(&target.file, root, &source.pending, &mix_names)?.into_iter().map(|(name, _, _)| root.join(name)));
            for (name, bytes, overwrite) in crate::pending::used(&target.file, root, &source.pending, &mix_names)? {
                used.entry(name.to_ascii_lowercase()).or_insert((name, bytes, overwrite));
            }
        }
        self.ledger = source.pending.ledger();
        self.pending_snapshot = Some(super::choke::Snapshot::new(source));
        self.pending = used
            .into_values()
            .map(|(name, bytes, overwrite)| mixes::StagedMix::checked_pending(root, &source.pending, &name, bytes, overwrite))
            .collect::<Result<_, _>>()?;
        // A replacement that no planned difficulty plays waits for the Save of the open one.
        self.pending.retain(|mix| played.contains(&mix.path));
        // So does one that a cycle Export would play only outside its range.
        if let Some(range) = self.cycle
            && self.pending.iter().any(|mix| mix.overwrite_digest.is_some())
        {
            let files = [crate::pending::listing(root, &source.pending)?, mix_names.clone()].concat();
            let inside = cycle::files_inside(&self.files, &files, range);
            self.pending.retain(|mix| {
                mix.overwrite_digest.is_none() || mix.path.file_name().is_some_and(|name| inside.contains(&name.to_string_lossy().to_lowercase()))
            });
        }
        let pending_names = self.pending_names();
        // `check_replacements` looks at the slots.
        let slots = source.pending.slot_names();
        let numbered: Vec<String> = pending_names.iter().filter(|name| !slots.contains(&name.to_ascii_lowercase())).cloned().collect();
        let skip: Vec<&Path> = self.files.iter().map(|f| f.path.as_path()).collect();
        crate::pending::check_indexes_free_except(root, &skip, &numbered)?;
        let writes = [mix_names.clone(), pending_names].concat();
        let mut editor = crate::pending::listing(root, &source.pending)?;
        editor.extend(mix_names);
        editor.sort();
        // Only Save can remove a file that Undo returned to the skin. A target that still
        // resolves to that file on disk would play the discarded sound instead.
        if !source.pending.skin_returns.is_empty() {
            let mut disk = crate::pending::listing(root, &Default::default())?;
            disk.extend(writes.iter().cloned());
            for target in &self.files {
                let plays = crate::pending::played_names(&target.file, &disk);
                if let Some(slot) = source.pending.skin_returns.iter().find(|slot| plays.iter().any(|name| name.eq_ignore_ascii_case(&slot.name))) {
                    return Err(format!("Save the open difficulty first to restore the skin sound for {}.", slot.name));
                }
            }
        }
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
                    safe_write::create(&target.path, &target.file.bytes_to_write())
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
                        let restore = OsuFile::from_bytes(original.clone()).save_over_expected(&previous.path, &previous.file.to_bytes(), &policy);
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
    // A new blank may share its index with other difficulties, as the publish allows it.
    let blanks: Vec<mixes::StagedMix> = mixes.iter().filter(|mix| include_mix_indexes && !mix.is_reused() && mix.is_blank_hitnormal()).cloned().collect();
    newly_created_mix_names.retain(|name| !blanks.iter().any(|blank| blank.path.file_name().is_some_and(|file| file == name.as_str())));
    let slots = pending_snapshot.map(crate::pending::Pending::slot_names).unwrap_or_default();
    newly_created_mix_names.extend(pending_names.iter().filter(|name| !slots.contains(&name.to_ascii_lowercase())).cloned());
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
            let blank_res = if is_hitsound_only || blanks.is_empty() { Ok(()) } else { mixes::check_blanks(root, &blanks) };
            staged_res.and(written_res).and(index_res).and(blank_res)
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
    let prepared = source.prepare_output(cancel)?;
    let source = prepared.source();
    let copies = plan_copies(&prepared, targets, options, options.addition_only_normal, cancel, progress)?;
    let single_format = crate::export_manifest::SingleSampleFormat::default();
    let plan = copy_after(source, defaults, copies, Vec::new(), Vec::new(), false, mixes::MixFormat::Wav16, single_format, cancel, diagnostics)?;
    prepared.finish(plan)
}

/// The Copy targets as the copy engine plans them, before any sound file is made for them.
pub(super) struct PlannedCopies {
    root: PathBuf,
    options: CopyOptions,
    targets: Vec<PlannedCopy>,
    originals: BTreeMap<SampleIdentity, SampleIdentity>,
}

struct PlannedCopy {
    path: PathBuf,
    original: OsuFile,
    warnings: BTreeMap<(String, String), usize>,
    outcome: TargetOutcome,
}

impl PlannedCopies {
    /// The numbered hitnormals that the targets will play.
    pub(super) fn hitnormals(&self) -> Vec<SampleIdentity> {
        let planned = self.targets.iter().filter_map(|copy| match &copy.outcome {
            TargetOutcome::Planned(target) => Some(mixes::numbered_hitnormals(&target.expected_hitsounds)),
            _ => None,
        });
        planned.flatten().collect::<BTreeSet<_>>().into_iter().collect()
    }
}

pub(super) fn plan_copies(
    prepared: &super::choke::Prepared<'_>,
    targets: &[PathBuf],
    options: &CopyOptions,
    addition_only_normal: AdditionOnlyNormal,
    cancel: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<PlannedCopies, String> {
    if targets.is_empty() {
        return Err("Choose at least one target difficulty".into());
    }
    let source = prepared.source();
    let root = source.path.parent().ok_or("Missing mapset folder")?.canonicalize().map_err(|e| e.to_string())?;
    let mut copy_opts = prepared.copy_options(options)?;
    copy_opts.addition_only_normal = addition_only_normal;
    let mut seen = HashSet::new();
    let mut read = Vec::new();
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
        let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
        read.push(CopyTarget::read(path, bytes));
    }
    let mut copies = plan_read_copies(source, root, read, copy_opts, cancel, progress)?;
    if copies.options.copy_to_slider_ticks || copies.options.copy_to_slider_slides {
        copies.originals = prepared.timed_originals();
    }
    Ok(copies)
}

/// A difficulty that Copy writes to, as it was read.
pub(crate) struct CopyTarget {
    path: PathBuf,
    pub(crate) file: OsuFile,
    warnings: BTreeMap<(String, String), usize>,
}

impl CopyTarget {
    pub(crate) fn read(path: PathBuf, bytes: Vec<u8>) -> Self {
        let read = OsuFile::read(bytes);
        Self { path, warnings: dawsu_export::verify::warning_counts_from_slice(&read.warnings), file: read.file }
    }
}

/// Copy onto one difficulty that can be in another folder. New sounds are planned for the source's
/// folder, after those in `already_staged`; the caller puts them where the target is.
pub(crate) fn copy_onto(
    source: &Source,
    defaults: &Path,
    target: CopyTarget,
    options: &CopyOptions,
    already_staged: Vec<mixes::StagedMix>,
    cancel: &dyn Fn() -> bool,
) -> Result<WritePlan, String> {
    let root = source.path.parent().ok_or("Missing mapset folder")?.canonicalize().map_err(|e| e.to_string())?;
    let copies = plan_read_copies(source, root, vec![target], options.clone(), cancel, &mut |_, _| {})?;
    let single_format = crate::export_manifest::SingleSampleFormat::default();
    copy_after(source, defaults, copies, already_staged, Vec::new(), false, mixes::MixFormat::Wav16, single_format, cancel, &mut Vec::new())
}

fn plan_read_copies(
    source: &Source,
    root: PathBuf,
    read: Vec<CopyTarget>,
    mut copy_opts: CopyOptions,
    cancel: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<PlannedCopies, String> {
    // Copy's explicit opt-out applies to the final mix as well as to the source samples.
    if copy_opts.never_silent_hitnormals {
        copy_opts.silent_lanes = None;
        copy_opts.addition_only_normal = SilentHitnormals::Off.policy(copy_opts.addition_only_normal);
    }
    let (mut files, mut about) = (Vec::new(), Vec::new());
    for CopyTarget { path, file, warnings } in read {
        files.push(file);
        about.push((path, warnings));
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
    let outcomes = match dawsu_hitsounding::copy::copy_hitsounds_with_silence(
        &source.hits,
        &source.file,
        &files,
        &source.folder_files,
        &copy_opts,
        &mut is_silent,
        cancel,
        progress,
    ) {
        CopyOutcome::Targets(outcomes) => outcomes,
        other => return Err(crate::refusals::copy(&other)),
    };
    let targets = outcomes.into_iter().zip(about).zip(files);
    let targets = targets.map(|((outcome, (path, warnings)), original)| PlannedCopy { path, original, warnings, outcome }).collect();
    Ok(PlannedCopies { root, options: copy_opts, targets, originals: BTreeMap::new() })
}

/// Copy, planned after mixes staged earlier in the same write, so no index or name is taken twice.
/// `earlier_plays` are the hitnormals that the difficulties of that earlier part play.
#[allow(clippy::too_many_arguments)]
pub(super) fn copy_after(
    source: &Source,
    defaults: &Path,
    copies: PlannedCopies,
    already_staged: Vec<mixes::StagedMix>,
    earlier_plays: Vec<SampleIdentity>,
    auto_fix_staged_mixes: bool,
    format: mixes::MixFormat,
    single_format: crate::export_manifest::SingleSampleFormat,
    cancel: &dyn Fn() -> bool,
    diagnostics: &mut Vec<OutputProblem>,
) -> Result<WritePlan, String> {
    let mut others = copies.hitnormals();
    others.extend(earlier_plays);
    let PlannedCopies { root, options: copy_opts, targets, originals } = copies;
    let mut timed_inputs = Vec::new();
    let silent = SilentHitnormals::asked(copy_opts.addition_only_normal, copy_opts.silent_lanes.as_ref());
    if silent == SilentHitnormals::Off {
        others.clear();
    }
    let mut plan = WritePlan {
        label: "Copy hitsounds".into(),
        mixes: already_staged,
        pending: Vec::new(),
        ledger: None,
        combinations: Vec::new(),
        generation: None,
        generated: None,
        include_slider_audio: false,
        cycle: copy_opts.range,
        files: Vec::new(),
        details: Vec::new(),
        volume_notes: Vec::new(),
        targets: Vec::new(),
        moments: Vec::new(),
        left_out: Vec::new(),
        own: Vec::new(),
        recorded: false,
        skipped: Vec::new(),
        starter: None,
        hs_mode_targets: Vec::new(),
        sample_warnings: Vec::new(),
        sample_notes: Vec::new(),
        export_index_schema: Some(source.export_index_schema.clone()),
        tick_writes: Default::default(),
        verification: Default::default(),
        pending_snapshot: None,
        source: source.path.clone(),
        version: source.version,
    };
    let taken = match plan.cycle {
        Some(range) => cycle::taken_numbers(&root, &targets.iter().map(|copy| copy.path.clone()).collect::<Vec<_>>(), range)?,
        None => BTreeSet::new(),
    };
    let mut refused = None;
    let mut sounds = Sounds::new(source, defaults);
    for PlannedCopy { path, original, warnings: target_warnings, outcome } in targets {
        match outcome {
            TargetOutcome::Planned(target) => {
                let mut target = *target;
                let expected = original.original_bytes().to_vec();
                let reusable = if taken.is_empty() { expected.clone() } else { cycle::without_numbers(&original, &taken) };
                // The hits no mix can write, each once.
                let mut blocked = HashSet::new();
                let blocking: Vec<_> = target
                    .problems
                    .iter()
                    .filter(|p| !mixes::can_render(p, dawsu_hitsounding::Placement::GreenLines) && blocked.insert((p.place, p.time.ms().to_bits())))
                    .cloned()
                    .collect();
                let stage = |target: &TargetPlan| {
                    let rule = match &silent {
                        SilentHitnormals::Selected(_) => Rule::Places(&target.silent),
                        silent => Rule::Sounds(silent),
                    };
                    mixes::stage_in_file_with_options(
                        &source.hits,
                        Some(&target.expected_hitsounds),
                        target.file.clone(),
                        &target.problems,
                        &root,
                        defaults,
                        &reusable,
                        mixes::Compiling { placement: dawsu_hitsounding::Placement::GreenLines, range: copy_opts.range },
                        &plan.mixes,
                        None,
                        &source.exported_mixes,
                        copy_opts.start_index,
                        format,
                        &source.pending,
                        auto_fix_staged_mixes,
                        single_format,
                        plan.export_index_schema.as_ref().unwrap_or(&source.export_index_schema),
                        Silence { rule, others: &others },
                        cancel,
                    )
                };
                let staged = if blocking.is_empty() {
                    let staged = stage_target(&mut target, &original, source, &copy_opts, &mut sounds, &stage, cancel);
                    // Export shows a failed check on the difficulty's own row.
                    staged.and_then(|(file, mixes)| if copy_opts.leave_out { Ok((file, mixes)) } else { mixes.check(&file).map(|()| (file, mixes)) })
                } else {
                    let (count, first) = (blocking.len(), &blocking[0]);
                    let (noun, time) = (if count == 1 { "hit" } else { "hits" }, first.time.ms());
                    Err(format!("{count} {noun} cannot be written. First problem at {time:.0} ms: {}", crate::problem_description(&first.kind, time)))
                };
                let (mut file, mixes) = match staged {
                    Ok(staged) => staged,
                    Err(error) => {
                        refused.get_or_insert_with(|| format!("{}: {error}", difficulty_label(&original, &path)));
                        if blocking.is_empty() {
                            diagnostics.extend(target.problems.iter().map(|problem| OutputProblem::new(problem, &path, &path).with_message(&error)));
                        } else {
                            diagnostics.extend(blocking.iter().map(|problem| OutputProblem::new(problem, &path, &path)));
                        }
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
                diagnostics.extend(target.left_out.iter().map(|problem| OutputProblem::new(problem, &path, &path)));
                plan.left_out.push((path.clone(), target.left_out));
                // One time for each object, also for a slider that lost sounds on both ends.
                let mut objects = BTreeSet::new();
                let gave_way = target.gave_way.iter().filter(|new| new.lost && objects.insert(new.object())).map(|new| new.time).collect();
                plan.own.push(OwnHits {
                    path: path.clone(),
                    kept: target.kept_changes,
                    unknown: 0,
                    gave_way,
                    changes: target.own_changes,
                    skip_record: false,
                    from: None,
                });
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
                    source,
                    &mut file,
                    &path,
                    defaults,
                    &target.slider_placements,
                    copy_opts.range,
                    &mut plan.mixes,
                    &mut plan.details,
                    &originals,
                    &mut timed_inputs,
                    format,
                    auto_fix_staged_mixes,
                    single_format,
                    cancel,
                )?;
                let verify_hits = mixes.verified_hits.unwrap_or(target.expected_hitsounds);
                // The next target gets no blank at a number where this one plays the skin's hitnormal.
                if matches!(silent, SilentHitnormals::Selected(_)) {
                    others.extend(mixes::numbered_hitnormals(&verify_hits));
                }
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
            other if copy_opts.leave_out => {
                let (name, reason) = (difficulty_label(&original, &path), crate::refusals::skipped_target(&other));
                plan.skipped.push(SkippedTarget { path, name, reason, unknown: false, new_difficulty: false });
            }
            other => return Err(format!("{}: {}", path.display(), crate::refusals::copy_target(&other))),
        }
    }
    if let Some(refused) = refused {
        return Err(refused);
    }
    plan.add_pending(source)?;
    if let Some(snapshot) = &mut plan.pending_snapshot {
        snapshot.inputs = timed_inputs;
    }
    plan.check_staged_mixes();
    Ok(plan)
}

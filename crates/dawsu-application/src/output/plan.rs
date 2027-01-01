//! Generate, new-difficulty, and combined Export planning.

use super::execute::{copy_after, plan_copies};
use super::left_out::{LeftOutGroups, SkippedTarget, Sounds, base_moments};
use super::{PlannedFile, Silence, Source, VerifyExpectation, WritePlan};
use crate::refusals::GenerateRefusal;
use crate::{OutputProblem, SilentHitnormals, generate_receipt, mixes};
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::copy::CopyOptions;
use dawsu_hitsounding::generate::{GenerateOutcome, NewDiff};
use dawsu_osu_format::OsuFile;
use std::path::Path;

pub(super) fn display_file_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| dawsu_foundation::display_path(path))
}

fn folder(source: &Source) -> Result<Vec<(String, Option<String>)>, String> {
    let root = source.path.parent().ok_or("Missing mapset folder")?;
    let mut result = Vec::new();
    for entry in std::fs::read_dir(root).map_err(|e| e.to_string())? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("osu")) {
            let file = OsuFile::from_bytes(std::fs::read(&path).map_err(|e| e.to_string())?);
            result.push((display_file_name(&path), file.value("Metadata", "Version")));
        }
    }
    Ok(result)
}

pub fn generate(source: &Source, cancel: &dyn Fn() -> bool) -> Result<WritePlan, String> {
    generate_report(
        source,
        Path::new(""),
        None,
        None,
        false,
        false,
        mixes::MixFormat::Wav16,
        Silence::by_sounds(&SilentHitnormals::All),
        cancel,
        &mut Vec::new(),
        &mut |_, _| {},
    )
}

/// `silent`: the switch is on, with [`Silence::others`].
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn generate_report_with_options_and_format(
    source: &Source,
    defaults: &Path,
    settings: Option<&crate::ExportSettings>,
    projects: Option<&Path>,
    include_slider_audio: bool,
    auto_fix_staged_mixes: bool,
    format: mixes::MixFormat,
    silent: Option<&[SampleIdentity]>,
    cancel: &dyn Fn() -> bool,
    diagnostics: &mut Vec<OutputProblem>,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<WritePlan, String> {
    generate_report(source, defaults, settings, projects, include_slider_audio, auto_fix_staged_mixes, format, silent.into(), cancel, diagnostics, progress)
}

/// `silence` as in [`mixes::stage_in_file_with_options`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn generate_report(
    source: &Source,
    defaults: &Path,
    settings: Option<&crate::ExportSettings>,
    projects: Option<&Path>,
    include_slider_audio: bool,
    auto_fix_staged_mixes: bool,
    format: mixes::MixFormat,
    silence: Silence<'_>,
    cancel: &dyn Fn() -> bool,
    diagnostics: &mut Vec<OutputProblem>,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<WritePlan, String> {
    let prepared = source.prepare_output(cancel)?;
    let selected = match silence.rule {
        mixes::Rule::Sounds(SilentHitnormals::Selected(lanes)) => Some(SilentHitnormals::Selected(prepared.selected(lanes))),
        _ => None,
    };
    let silence = selected.as_ref().map_or(silence, |s| Silence { rule: mixes::Rule::Sounds(s), ..silence });
    let plan = generate_report_for_version(
        prepared.source(),
        dawsu_hitsounding::generate::HITSOUNDS_VERSION,
        defaults,
        settings,
        projects,
        include_slider_audio,
        auto_fix_staged_mixes,
        format,
        silence,
        false,
        cancel,
        diagnostics,
        progress,
    )?;
    prepared.finish(plan)
}

/// With `leave_out`, a hit no circle can hold gets no circle and the rest is planned without it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn generate_report_for_version(
    source: &Source,
    version: &str,
    defaults: &Path,
    settings: Option<&crate::ExportSettings>,
    projects: Option<&Path>,
    include_slider_audio: bool,
    auto_fix_staged_mixes: bool,
    format: mixes::MixFormat,
    silence: Silence<'_>,
    leave_out: bool,
    cancel: &dyn Fn() -> bool,
    diagnostics: &mut Vec<OutputProblem>,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<WritePlan, GenerateRefusal> {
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
    let target = root.join(&file_name);
    let old_bytes = previous.as_ref().map_or(&[][..], |output| output.bytes.as_slice());
    let old_mixes = previous.as_ref().map_or(&[][..], |output| output.mixes.as_slice());
    let mut left_out = LeftOutGroups::default();
    let mut sounds = Sounds::new(source, defaults);
    let (mut file, mut mixes, expected_hitsounds) = loop {
        let outcome = dawsu_hitsounding::generate::generate_without(&source.hits, &source.file, &name, version, &siblings, &left_out.times(), cancel, progress);
        let GenerateOutcome::Planned { file, problems, expected_hitsounds, .. } = outcome else { return Err(GenerateRefusal::of(&outcome)) };
        let unfit: Vec<_> = problems.iter().filter(|problem| !mixes::can_render(problem, dawsu_hitsounding::Placement::OnObjects)).cloned().collect();
        let can_mix = unfit.is_empty();
        let staged = if leave_out && !unfit.is_empty() {
            Err(mixes::StageFailure::NoRoom(unfit))
        } else if problems.is_empty() {
            Ok((file, mixes::MixFiles::default()))
        } else if can_mix {
            crate::mixes::stage_in_file_with_options(
                &source.hits,
                expected_hitsounds.as_deref(),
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
                silence,
                cancel,
            )
        } else {
            Err(format!("Generate needs fixes at {} places. No files were written.", problems.len()).into())
        };
        let error = match staged {
            Ok((file, mixes)) => match mixes.check(&file) {
                Ok(()) => break (file, mixes, expected_hitsounds),
                Err(error) => error,
            },
            Err(mixes::StageFailure::NoRoom(unfit)) if leave_out && left_out.add(&source.file, &unfit) => continue,
            Err(mixes::StageFailure::Stopped(_)) if leave_out && left_out.add(&source.file, &sounds.unavailable(None, &problems, cancel)) => continue,
            Err(failure) => failure.into(),
        };
        diagnostics.extend(problems.iter().map(|problem| {
            let diagnostic = OutputProblem::new(problem, &target, &source.path);
            if can_mix { diagnostic.with_message(&error) } else { diagnostic }
        }));
        return Err(error.into());
    };
    let moments = expected_hitsounds.as_deref().map(|circles| base_moments(source, &file, circles, &left_out)).unwrap_or_default();
    let left_out = left_out.into_problems();
    diagnostics.extend(left_out.iter().map(|problem| OutputProblem::new(problem, &target, &source.path)));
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
        cycle: None,
        details: vec![details.into()],
        volume_notes: Vec::new(),
        targets: Vec::new(),
        moments: vec![(target.clone(), moments)],
        left_out: vec![(target.clone(), left_out)],
        own: Vec::new(),
        recorded: false,
        skipped: Vec::new(),
        starter: None,
        hs_mode_targets: vec![target],
        sample_warnings: Vec::new(),
        sample_notes: Vec::new(),
        export_index_schema: (!mixes.index_schema.is_empty()).then_some(mixes.index_schema), // Empty: no index work, keep the mapset's.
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
                left_out: Vec::new(),
                own: Vec::new(),
                recorded: false,
                skipped: Vec::new(),
                generation: None,
                generated: None,
                include_slider_audio: false,
                cycle: None,
                files: vec![PlannedFile::new(target_path.clone(), file, None, VerifyExpectation::NewEmptyDiff, false, Some(&source.file), None)],
                details: vec!["All gameplay objects are removed in the new difficulty; the source stays unchanged.".into()],
                volume_notes: Vec::new(),
                starter: None,
                hs_mode_targets: vec![target_path],
                sample_warnings: Vec::new(),
                sample_notes: Vec::new(),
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

/// The Export window's one write: the base hitsound difficulty (Generate) when chosen, then Copy
/// into the included difficulties. Copy is planned after Generate's mixes, and everything is
/// written or rolled back together. A hit or a difficulty that does not fit is left out, and the
/// rest is written.
pub(crate) struct ExportConfig<'a> {
    pub defaults: &'a Path,
    pub settings: Option<&'a crate::ExportSettings>,
    pub projects: Option<&'a Path>,
    pub options: &'a crate::ExportOptions,
}

#[cfg(test)]
pub(crate) fn export_report(
    source: &Source,
    config: &ExportConfig<'_>,
    cancel: &dyn Fn() -> bool,
    diagnostics: &mut Vec<OutputProblem>,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<WritePlan, String> {
    let prepared = source.prepare_output(cancel)?;
    let plan = export_prepared(&prepared, config, cancel, diagnostics, progress)?;
    prepared.finish(plan)
}

pub(crate) fn export_prepared(
    prepared: &super::choke::Prepared<'_>,
    config: &ExportConfig<'_>,
    cancel: &dyn Fn() -> bool,
    diagnostics: &mut Vec<OutputProblem>,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<WritePlan, String> {
    let source = prepared.source();
    let ExportConfig { defaults, settings, projects, options } = *config;
    if options.base && options.copy.range.is_some() {
        return Err("A cycle export writes only into difficulties that are there already. Choose Whole song for a new hitsound difficulty.".into());
    }
    // Planned before the first sound file is made: a blank hitnormal must not take the place of a
    // hitnormal that one of the other difficulties will play.
    let mut copy_total = 0;
    let copies = if options.base && options.targets.is_empty() {
        None
    } else {
        let progress = &mut |done, total| {
            copy_total = total;
            progress(done, total);
        };
        let copy = CopyOptions { leave_out: true, ..options.copy.clone() };
        Some(plan_copies(prepared, &options.targets, &copy, options.addition_only_normal, cancel, progress)?)
    };
    let stage_copies = |copies, already_staged, base_plays, diagnostics: &mut Vec<OutputProblem>| {
        let (auto_fix, format, single_format) = (options.auto_fix_staged_mixes, options.mix_format, options.single_format);
        copy_after(source, defaults, copies, already_staged, base_plays, auto_fix, format, single_format, cancel, diagnostics)
    };
    let only_copies = |copies, diagnostics: &mut Vec<OutputProblem>| {
        let plan = stage_copies(copies, Vec::new(), Vec::new(), diagnostics)?;
        // On a Save the message says in which difficulty the mapper has to choose first.
        if plan.files.is_empty() && !options.own.skip_unknown {
            let skipped = plan.skipped.iter().map(|skipped| format!("{}: {}", display_file_name(&skipped.path), skipped.reason));
            return Err(skipped.collect::<Vec<_>>().join("\n"));
        }
        Ok(plan)
    };
    let copies = match copies {
        Some(copies) if !options.base => return only_copies(copies, diagnostics),
        copies => copies,
    };
    let hitnormals = copies.as_ref().map(|copies| copies.hitnormals()).unwrap_or_default();
    let selected = options.copy.silent_lanes.as_ref().map(|lanes| prepared.selected(lanes));
    let version = dawsu_hitsounding::generate::HITSOUNDS_VERSION;
    let silent = SilentHitnormals::asked(options.addition_only_normal, selected.as_ref());
    let others: &[SampleIdentity] = if silent == SilentHitnormals::Off { &[] } else { &hitnormals };
    let base = generate_report_for_version(
        source,
        version,
        defaults,
        settings,
        projects,
        options.slider_audio,
        options.auto_fix_staged_mixes,
        options.mix_format,
        Silence { others, ..Silence::by_sounds(&silent) },
        true,
        cancel,
        diagnostics,
        &mut |done, total| progress(copy_total + done, copy_total + total),
    );
    let (mut base, copies) = match (base, copies) {
        // The [Hitsounds] that is there stays, and the others are exported.
        (Err(GenerateRefusal::Stays { row, .. }), Some(copies)) => {
            let mut plan = only_copies(copies, diagnostics)?;
            let (path, name) = (source.path.with_file_name(format!("{version}.osu")), version.to_owned());
            plan.skipped.push(SkippedTarget { path, name, reason: row.into(), unknown: false, new_difficulty: true });
            return Ok(plan);
        }
        (base, Some(copies)) => (base?, copies),
        (base, None) => return Ok(base?),
    };
    let generated = base.generated.clone().ok_or("Generate must write one difficulty.")?;
    let base_name = generated.0.file_name().map(|name| name.to_string_lossy().to_lowercase());
    if options.targets.iter().any(|target| target.file_name().map(|name| name.to_string_lossy().to_lowercase()) == base_name) {
        return Err("The base hitsound difficulty cannot also be a Copy target.".into());
    }
    // Its hits without a silent hitnormal are heard at the numbers of its mixes.
    let base_plays = match &silent {
        SilentHitnormals::Selected(_) => played_hitnormals(source, &base, cancel)?,
        _ => Vec::new(),
    };
    let mut plan = stage_copies(copies, std::mem::take(&mut base.mixes), base_plays, diagnostics)?;
    let mut files = base.files;
    files.append(&mut plan.files);
    let mut details = base.details;
    details.append(&mut plan.details);
    let (mut moments, mut left_out) = (base.moments, base.left_out);
    moments.append(&mut plan.moments);
    left_out.append(&mut plan.left_out);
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
        cycle: None,
        details,
        volume_notes: Vec::new(),
        targets: plan.targets,
        moments,
        left_out,
        own: plan.own,
        recorded: false,
        skipped: plan.skipped,
        starter: None,
        hs_mode_targets: base.hs_mode_targets,
        sample_warnings: Vec::new(),
        sample_notes: Vec::new(),
        export_index_schema: merged_schema,
        tick_writes: Default::default(),
        verification: Default::default(),
        pending_snapshot: None,
        source: plan.source,
        version: plan.version,
    };
    export.add_pending(source)?;
    // Preserve the files checked when replacing a prior timed copy in a target.
    if let (Some(copy), Some(combined)) = (plan.pending_snapshot, &mut export.pending_snapshot) {
        combined.inputs = copy.inputs;
    }
    export.check_staged_mixes();
    Ok(export)
}

/// The numbered hitnormals that the difficulties of `plan` play.
fn played_hitnormals(source: &Source, plan: &WritePlan, cancel: &dyn Fn() -> bool) -> Result<Vec<SampleIdentity>, String> {
    let mut found = std::collections::BTreeSet::new();
    for planned in &plan.files {
        match dawsu_hitsounding::decompile(&planned.file, &source.folder_files, cancel, &mut |_, _| {}) {
            dawsu_hitsounding::Decompiled::Done(hits) => found.append(&mut mixes::numbered_hitnormals(&hits)),
            other => return Err(crate::refusals::open(&other)),
        }
    }
    Ok(found.into_iter().collect())
}

/// The name a mapper knows a difficulty by: its `Version`, else its file name.
pub(crate) fn difficulty_label(file: &OsuFile, path: &Path) -> String {
    file.value("Metadata", "Version")
        .filter(|version| !version.trim().is_empty())
        .unwrap_or_else(|| path.file_stem().map_or_else(|| path.display().to_string(), |stem| stem.to_string_lossy().into_owned()))
}

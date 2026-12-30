use super::{DIFFICULTY_CHANGED, Document, PreparedSave, build_verify_expected, read_before_save, sample_digest};
use crate::app_save_io::{left_out_problem, problem_description};
use crate::{OutputProblem, gain_recovery, mixes, pending, project, refusals, roll_back, sample_path, sound_sets, unwritten};
use dawsu_foundation::{SampleIdentity, Sound};
use dawsu_hitsounding::{Compiled, Decompiled, Hitsounds, Placement, SaveProblem, compile, decompile};
use dawsu_osu_format::{LineId, OsuFile};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

pub(crate) fn compile_for_save(
    file: &OsuFile,
    hits: &Hitsounds,
    hs: bool,
    owned: &BTreeSet<LineId>,
    loose_hits_saved_in_project: bool,
    cancel: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<(OsuFile, Vec<SaveProblem>, BTreeSet<LineId>), String> {
    crate::compile_pass(file, hits, hs, owned, loose_hits_saved_in_project, cancel, progress).map(|pass| (pass.out, pass.problems, pass.owned))
}

/// One compile of Save: the patched difficulty, its problems, the HS circles it owns, and the HS
/// group (by its file time) of each circle it made.
pub(crate) struct Pass {
    pub(crate) out: OsuFile,
    pub(crate) problems: Vec<SaveProblem>,
    pub(crate) owned: BTreeSet<LineId>,
    pub(crate) circles: std::collections::BTreeMap<LineId, i64>,
    pub(crate) removed_circles: BTreeSet<LineId>,
}

pub(crate) fn compile_once(
    file: &OsuFile,
    hits: &Hitsounds,
    hs: bool,
    owned: &BTreeSet<LineId>,
    loose_hits_saved_in_project: bool,
    cancel: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<Pass, String> {
    let mut owned = owned.clone();
    let mut circles = std::collections::BTreeMap::new();
    let mut removed_circles = BTreeSet::new();
    let (out, mut problems) = if hs {
        let groups = dawsu_hitsounding::hs::hs_groups(file, hits);
        // Its own circles that lost their hits go first: a new circle at the same time could not
        // get a green line of its own beside one.
        let mut base = file.clone();
        let mut removed = BTreeSet::new();
        for moment in hits.moments() {
            if let dawsu_hitsounding::Place::Circle(id) = moment.place()
                && moment.hits().next().is_none()
                && owned.remove(&id.line())
            {
                if cancel() {
                    return Err("Save cancelled".into());
                }
                base.remove_hit_object(id.line())
                    .map_err(|error| format!("Could not remove an empty circle that HS mode made: {}.", refusals::line(&error)))?;
                removed.insert(id);
            }
        }
        // Save adds green lines in HS mode too: a circle's index 0 takes the timing line's index (lazer
        // LegacyDecoder.cs:192-200), so under a custom index a skin sound needs a green line of its own.
        // Generate and New hitsound diff stay on objects.
        match dawsu_hitsounding::hs::compile_hs(&base, hits, Placement::GreenLines, cancel, progress) {
            dawsu_hitsounding::hs::CompiledHs::Done { file, mut problems, created } => {
                problems.retain(|problem| !matches!(problem.place, dawsu_hitsounding::Place::Circle(id) if removed.contains(&id)));
                removed_circles = removed.into_iter().map(dawsu_hitsounding::ObjectId::line).collect();
                circles = created.iter().map(|id| id.line()).zip(groups.into_keys()).collect();
                owned.extend(created.into_iter().map(dawsu_hitsounding::ObjectId::line));
                (file, problems)
            }
            _ => return Err("Save cancelled".into()),
        }
    } else {
        match compile(file, hits, Placement::GreenLines, cancel, progress) {
            Compiled::Done { file, problems } => (file, problems),
            _ => return Err("Save cancelled".into()),
        }
    };
    if loose_hits_saved_in_project && !hs {
        problems.retain(|problem| !matches!(problem.kind, dawsu_hitsounding::ProblemKind::NoObject));
    }
    // Save merges per role, and a slider sound has no role on a hit: that moment is left out.
    for problem in &mut problems {
        if let dawsu_hitsounding::ProblemKind::NeedsSampleMix(layers) = &problem.kind
            && let Some((lane, _)) = layers.iter().find(|(lane, _)| matches!(lane, SampleIdentity::Standard { sound: Sound::Slider(_), .. }))
        {
            problem.kind = dawsu_hitsounding::ProblemKind::SliderSoundOnHit(lane.clone());
        }
    }
    Ok(Pass { out, problems, owned, circles, removed_circles })
}

/// Save's first compile pass, without sample mixes or writing. Recovery checks the last save with it.
pub(crate) fn compile_snapshot(
    document: &Document,
    hits: &Hitsounds,
    hs: bool,
    loose_hits_saved_in_project: bool,
    cancel: &dyn Fn() -> bool,
) -> Result<(OsuFile, Vec<SaveProblem>), String> {
    compile_for_save(&document.compile_base, hits, hs, &document.owned_hs_circles, loose_hits_saved_in_project, cancel, &mut |_, _| {})
        .map(|(file, problems, _)| (file, problems))
}

pub(crate) struct PrepareSaveInput<'a> {
    pub(crate) file: OsuFile,
    pub(crate) hits: &'a Hitsounds,
    pub(crate) written: &'a Hitsounds,
    pub(crate) expected: Vec<u8>,
    pub(crate) path: &'a Path,
    pub(crate) backups: PathBuf,
    pub(crate) hs: bool,
    pub(crate) owned: &'a BTreeSet<LineId>,
    pub(crate) defaults: &'a Path,
    pub(crate) pending: &'a pending::Pending,
    pub(crate) project: Option<&'a project::Project>,
    pub(crate) review: bool,
    pub(crate) clean_redundant_greenlines: bool,
    pub(crate) silent_hitnormals: crate::SilentHitnormals,
    pub(crate) beat_divisor_override: Option<u32>,
}

fn gain_recovery_without_project(hits: &Hitsounds, pending: &pending::Pending) -> String {
    // A new sample the gains mix from would be left out with nothing to keep it.
    if let Some(file) = pending::needed(hits, pending, &[]).first() {
        return pending::left_out_without_project(&file.name);
    }
    "Editable hit gains need a writable editor project to save safely.".into()
}

/// The sounds that `hits` play, each with the digest of its file.
fn sound_digests(
    hits: &Hitsounds,
    root: &Path,
    pending: &pending::Pending,
    defaults: &Path,
    cancel: &dyn Fn() -> bool,
) -> Result<Vec<(PathBuf, String)>, String> {
    let defaults_list = crate::pending::sample_folder(defaults);
    let samples: BTreeSet<_> = hits.moments().iter().flat_map(|moment| moment.hits()).collect();
    let paths: BTreeSet<_> = samples.into_iter().filter_map(|sample| sample_path(hits.lane(sample)?, root, pending, defaults, &defaults_list).ok()).collect();
    let mut digests = Vec::new();
    for path in paths {
        if cancel() {
            return Err("Save cancelled".into());
        }
        let digest = sample_digest(&path)?;
        digests.push((path, digest));
    }
    Ok(digests)
}

pub(crate) fn prepare_save(
    input: PrepareSaveInput<'_>,
    cancel: &dyn Fn() -> bool,
    diagnostics: &mut Vec<OutputProblem>,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<PreparedSave, String> {
    let PrepareSaveInput {
        file,
        hits,
        written,
        expected,
        path,
        backups,
        hs,
        owned,
        defaults,
        pending,
        project,
        review,
        clean_redundant_greenlines,
        silent_hitnormals,
        beat_divisor_override,
    } = input;
    let root = path.parent().ok_or("Missing mapset folder")?;
    if matches!(path.try_exists(), Ok(false)) {
        // Said before anything else that the folder lacks.
        read_before_save(path)?;
    }
    pending.check_kept(hits)?;
    // A sound can change under a hit nobody edited: the mix an earlier Save made from it goes too.
    let refreshed = match project.and_then(|p| p.settings.gain_recovery.as_ref()) {
        Some(record) => record.refresh_mixes(&expected, &gain_recovery::refresh::Opened { hits, file: &file, root, pending, defaults }, cancel)?,
        None => None,
    };
    let hits = refreshed.as_ref().unwrap_or(hits);
    let followed = crate::silent_switch::follow(hits, &file, root, pending, &silent_hitnormals, cancel)?;
    let hits = followed.as_ref().unwrap_or(hits);
    let mut inputs = if review { sound_digests(hits, root, pending, defaults, cancel)? } else { Vec::new() };
    if !hs && project.and_then(|p| p.settings.gain_recovery.as_ref()).is_some_and(|r| r.split_for(&expected)) {
        return Err("Keep Hitsounds mode on to save separate hits within the same millisecond.".into());
    }
    if project.is_none() && !hits.placements().is_empty() {
        return Err("Saved hit links need a writable editor project to save safely.".into());
    }
    if project.is_none()
        && (gain_recovery::Captured::read(hits, root, pending, defaults, &BTreeSet::new())?.needs_recovery()
            || hs && gain_recovery::Captured::needs_hs_no_object_recovery(hits, &file))
    {
        return Err(gain_recovery_without_project(hits, pending));
    }
    if project.is_none() && !hits.choke_rules().is_empty() {
        return Err("Sample stop rules need a writable editor project.".into());
    }
    let baked = crate::choke_bake::prepare(hits, pending, root, cancel)?;
    let (render, pending) = baked.as_ref().map_or((hits, pending), |b| (&b.hits, &b.pending));
    let mut render_silence = silent_hitnormals.clone();
    if let Some(baked) = &baked
        && let crate::SilentHitnormals::Selected(lanes) = &mut render_silence
    {
        for ((_, source), variant) in &baked.remaps {
            if lanes.contains(source) {
                lanes.insert(variant.clone());
            }
        }
    }
    let placement = Placement::GreenLines;
    let before_save = OsuFile::from_bytes(expected.clone());
    let mut mix_files = mixes::MixFiles::default();
    let mut final_mix_target: Option<Hitsounds> = None;
    let mut checked = false;
    // A part that can't be written as drawn is rolled back first; the mixes the rest needs are
    // then rendered afresh each round. Without a project nothing could keep a left-out part.
    let inputs_for_compile = roll_back::Inputs {
        base: &file,
        drawn: render,
        written,
        hs,
        owned,
        loose_in_project: project.is_some(),
        // Never drop a trigger or target after resolving the shortened samples.
        roll_back: project.is_some() && baked.is_none() && written.choke_rules().is_empty(),
    };
    let rolled = roll_back::compile_with_roll_back(
        &inputs_for_compile,
        &|problem| mixes::can_render(problem, placement),
        &mut |pass, effective, mut mixable| {
            mix_files = mixes::MixFiles::default();
            final_mix_target = None;
            if mixable.is_empty() {
                return Ok(Ok(pass.out.clone()));
            }
            // Check before touching the mapset. The format writer checks again before replacement.
            if !checked {
                if read_before_save(path)? != expected {
                    return Err(DIFFICULTY_CHANGED.into());
                }
                checked = true;
            }
            let files = pending::listing(root, pending)?;
            // This snapshot includes circles added by HS mode and all edits the pass encoded.
            let mut target = match decompile(&pass.out, &files, cancel, &mut |_, _| {}) {
                Decompiled::Done(target) => target,
                Decompiled::Cancelled => return Err("Save cancelled".into()),
                Decompiled::UnsupportedMode { .. } => return Err("Cannot mix this difficulty".into()),
            };
            target.set_body_volumes_beside_mixes(effective, &mixable);
            if !pass.circles.is_empty()
                && let Some(record) = project.and_then(|p| p.settings.gain_recovery.as_ref()).filter(|r| r.has_collisions())
            {
                let circles = pass.circles.iter().map(|(&line, &time)| (time, line)).collect();
                let input = gain_recovery::RevisionInput {
                    hits: effective,
                    file: &before_save,
                    root,
                    pending,
                    defaults,
                    staged: &[],
                    hs_circles: Some((&file, &circles)),
                };
                // The choke index includes triggers past EOF. Only a genuinely shortened
                // voice needs the compensated renderer when its full tail returns.
                let mut lengths = std::collections::BTreeMap::new();
                for ((i, lane), cut) in dawsu_hitsounding::choke::index(written) {
                    if cancel() {
                        return Err("Save cancelled".into());
                    }
                    let time = written.moment(dawsu_hitsounding::MomentId(i)).time();
                    let Some(&line) = circles.get(&dawsu_hitsounding::hs::hs_group_time(&file, time)) else { continue };
                    let Some(SampleIdentity::File(name)) = written.lane(&lane).map(|l| l.plays_as()) else { continue };
                    // A removed rule must not require its old source to still exist.
                    // Mix reuse independently verifies the current voices and output.
                    let length = lengths.entry(name.clone()).or_insert_with(|| {
                        let rule = written.choke_rules().get(&name)?;
                        let (_, clip) = crate::choke_bake::source(root, pending, &name, &rule.digest).ok()?;
                        Some((clip.sample_rate, clip.samples.len() / clip.channels))
                    });
                    if length.is_some_and(|(rate, frames)| dawsu_audio::choke::frames(cut.after_ms, rate) < frames) {
                        mix_files.previous_cuts.entry(line).or_default().insert(lane);
                    }
                }
                record.keep_split_mixes(&input, &mix_files, &mut target, &mut mixable)?;
            }
            if !mixable.is_empty()
                && let Err(error) =
                    mix_files.prepare_by_role(effective, &mut target, &pass.out, &mixable, root, defaults, &expected, pending, &render_silence, cancel)
            {
                diagnostics.extend(mixable.iter().map(|problem| OutputProblem::new(problem, path, path).with_message(&error)));
                return Err(error);
            }
            match crate::tick_sounds::compile_mix(&pass.out, &target, placement, cancel) {
                Compiled::Done { file, problems } if problems.is_empty() => {
                    final_mix_target = Some(target);
                    Ok(Ok(file))
                }
                Compiled::Done { problems, .. } => Ok(Err(problems)),
                Compiled::Cancelled => Err("Save cancelled".into()),
            }
        },
        cancel,
        progress,
    )?;
    let refused = rolled.refused;
    if !refused.is_empty() {
        diagnostics.extend(refused.iter().map(|problem| OutputProblem::new(problem, path, path)));
        return Err(format!(
            "Save needs review: {} hits cannot be written. First problem at {:.0} ms: {}",
            refused.len(),
            refused[0].time.ms(),
            problem_description(&refused[0].kind, refused[0].time.ms())
        ));
    }
    let (mut out, owned, effective, left_out, circles, removed_circles) =
        (rolled.out, rolled.owned, rolled.effective, rolled.left_out, rolled.circles, rolled.removed_circles);
    let (effective, projected) = if let Some(b) = &baked {
        inputs.extend(b.inputs.iter().cloned());
        (hits.clone(), (!b.remaps.is_empty()).then_some(effective))
    } else {
        (effective, None)
    };
    // This Save waits for an answer, and a sound can change meanwhile.
    if !review && !left_out.is_empty() {
        inputs = sound_digests(hits, root, pending, defaults, cancel)?;
    }
    // Drop earlier green lines at the exact same millisecond superseded by green lines this Save added.
    let dedup = dawsu_hitsounding::cleanup::remove_superseded_same_time_green_lines(&before_save, &out);
    out = dedup.file;
    // The green lines this Save adds to the difficulty on disk, before any redundant ones go.
    let green_lines = |f: &OsuFile| f.timing_points().iter().filter(|tp| !tp.uninherited()).count();
    let added_greenlines = green_lines(&out).saturating_sub(green_lines(&before_save));
    let cleaned_greenlines = if clean_redundant_greenlines {
        let cleanup = dawsu_hitsounding::cleanup::clean_up_green_lines(&out);
        out = cleanup.file;
        cleanup.removed
    } else {
        0
    };
    // Every project record below must describe the exact bytes that Save publishes.
    if let Some(div) = beat_divisor_override {
        out.set_value("Editor", "BeatDivisor", &div.to_string()).map_err(|error| refusals::line(&error))?;
    }
    effective.write_sample_rate_matching(&mut out).map_err(|error| refusals::line(&error))?;
    let bytes = out.to_bytes();
    let written = effective.clone();
    // The pending files the written difficulty plays go into the mapset with its mixes; the
    // project keeps the others the drawn hits still play.
    let mix_names: Vec<String> = mix_files.staged.iter().filter_map(|mix| mix.path.file_name()?.to_str().map(str::to_owned)).collect();
    let pending_writes: Vec<mixes::StagedMix> = pending::used(&out, root, pending, &mix_names)?
        .into_iter()
        .map(|(name, bytes, overwrite)| mixes::StagedMix::checked_pending(root, pending, &name, bytes, overwrite))
        .collect::<Result<_, String>>()?;
    let pending_names: Vec<String> = pending_writes.iter().filter_map(|mix| mix.path.file_name()?.to_str().map(str::to_owned)).collect();
    // Only a difficulty that asks for the very sound of a slot minds the new file: that is checked right
    // before the write (`check_replacements`). A new number has to be free as a whole.
    let slots = pending.slot_names();
    let numbered: Vec<String> = pending_names.iter().filter(|name| !slots.contains(&name.to_ascii_lowercase())).cloned().collect();
    let mut editor = pending::listing(root, pending)?;
    editor.extend(mix_names.iter().cloned());
    editor.sort();
    pending::check_written(&out, root, &[mix_names, pending_names.clone()].concat(), &editor, pending)?;

    pending::check_indexes_free(root, path, &numbered)?;
    let pending_kept = pending::needed(hits, pending, &pending_names);
    if project.is_none()
        && let Some(file) = pending_kept.first()
    {
        return Err(pending::left_out_without_project(&file.name));
    }
    // A rendered mix cannot identify its editable source lanes, even at equal gain.
    let mut mixed = if project.is_none() || mix_files.staged.is_empty() {
        gain_recovery::Locations::new()
    } else {
        gain_recovery::mixed_locations(&out, root, pending, &mix_files.staged, cancel)?
    };
    if let Some(record) = project.and_then(|p| p.settings.gain_recovery.as_ref()) {
        mixed.extend(record.retained_mixes(&expected, &effective));
    }
    // osu!'s own sounds alone get no file, and read back with a hitnormal. Without a record of what
    // was drawn, a drum picked later could not silence them.
    if project.is_some() {
        mixed.extend(gain_recovery::drawn_alone(&effective));
    }
    if let Some(baked) = &baked {
        for (index, _) in baked.remaps.keys() {
            let moment = &effective.moments()[*index];
            if let Some(place) = gain_recovery::location(moment.place()) {
                mixed.insert(place);
            } else if hs {
                let time = dawsu_hitsounding::hs::hs_group_time(&file, moment.time());
                mixed.insert((*circles.get(&time).ok_or("Missing circle for a shortened hit.")?, None));
            }
        }
    }
    let hs_circles = if hs { Some((&file, &circles)) } else { None };
    let revision_input = gain_recovery::RevisionInput { hits: &effective, file: &out, root, pending, defaults, staged: &mix_files.staged, hs_circles };
    let remapped = if project.is_some() && hs && !owned.is_empty() {
        gain_recovery::Captured::remapped_circles(&revision_input, &owned, &editor, cancel)?
    } else {
        gain_recovery::Remapped::new()
    };
    let recovery = gain_recovery::Captured::read_with_hs(&effective, root, pending, defaults, &mixed, hs_circles, &remapped)?;
    if cancel() {
        return Err("Save cancelled before writing".into());
    }
    if project.is_none() && recovery.needs_recovery() {
        return Err(gain_recovery_without_project(&effective, pending));
    }
    let mut source_audio = std::collections::BTreeMap::new();
    let rules_changed = project.is_some_and(|p| &p.settings.choke_rules != hits.choke_rules());
    let recovery_revision = if rules_changed
        || recovery.needs_recovery()
        || project.and_then(|project| project.settings.gain_recovery.as_ref()).is_some_and(|record| record.is_replaced_by_a_save_of(&expected))
    {
        Some(recovery.revision(&revision_input, cancel, &mut source_audio)?)
    } else {
        None
    };
    let dropped_layers = project.and_then(|project| project.settings.gain_recovery.as_ref()).filter(|record| record.leaves_hits_behind());
    let dropped_audio = dropped_layers.map(|record| record.sounds(hits, root, pending)).unwrap_or_default();
    // The left-out parts go to the project: a record for the written file, and loose hits for an
    // HS group that never became a circle. An old record with parts is replaced, even by an empty one.
    let (unwritten, loose) = match project {
        Some(project) => {
            let built = unwritten::build(&left_out, &out, &editor, &circles)?;
            let replaces = project.settings.unwritten.as_ref().is_some_and(|old| !old.is_empty());
            ((!built.record.is_empty() || replaces).then_some(built.record), built.loose)
        }
        None => (None, Vec::new()),
    };
    // The sound set links go to the project too; an old record with links is replaced.
    let sound_sets = project.and_then(|project| {
        let record = sound_sets::build_links(hits, &file, &out, &circles, hs, &project.kept_links, &project.accepted_versions);
        let replaces = project.settings.sound_sets.as_ref().is_some_and(|old| !old.is_empty());
        (!record.is_empty() || replaces).then_some(record)
    });
    let digest = dawsu_foundation::digest::sha256_hex(&bytes);
    if recovery_revision.as_ref().is_some_and(|r| r.map_digest != digest)
        || unwritten.as_ref().is_some_and(|r| r.map_digest != digest)
        || sound_sets.as_ref().is_some_and(|r| r.map_digest != digest)
    {
        return Err("Save stopped because the project records do not match the final difficulty.".into());
    }
    let verify_expected =
        build_verify_expected(&file, projected.as_ref().unwrap_or(&effective), hs, &circles, &removed_circles, final_mix_target.as_ref(), &editor)?;
    dawsu_hitsounding::verify_compiled_osu(&bytes, &verify_expected, &editor).map_err(|mismatch| mismatch.to_string())?;
    let ownership = project::HsCircleOwnership::capture(&out, &bytes, &owned);
    let map_changed = bytes != expected;
    // With the map unchanged, a revision the project already holds is not written again.
    let mut recovery_revision = recovery_revision;
    if let Some(record) = recovery_revision.as_mut().filter(|r| r.split()) {
        record.split_loose = Some(crate::app_save_io::loose_rows(&loose));
        record.split_ownership = Some(ownership.clone().ok_or("Cannot verify ownership of the combined hitsound circle")?);
    }
    let ownership = ownership.map(|ownership| ownership.with_times(&out));
    let recovery_revision = recovery_revision.filter(|revision| {
        rules_changed
            || map_changed
            || !project.and_then(|project| project.settings.gain_recovery.as_ref()).is_some_and(|record| record.is_current(&expected, revision))
    });
    let silent_hits = silent_hitnormals.count(&written, &file, hs);
    let plan = PreparedSave {
        path: path.to_path_buf(),
        backups,
        expected,
        out,
        cleaned_greenlines,
        added_greenlines,
        silent_hitnormals,
        silent_hits,
        mix_files,
        source_audio,
        dropped_audio,
        hidden_outputs: Vec::new(),
        recovery_revision,
        ownership,
        inputs,
        map_changed,
        left_out,
        written,
        unwritten,
        sound_sets,
        loose,
        drawn: hits.clone(),
        mixed: final_mix_target,
        projected,
        pending_writes,
        skin_returns: pending.skin_returns.clone(),
        slots,
        pending_kept,
        active_kit: pending.active_kit.clone(),
        ledger: pending.ledger(),
        verify_expected,
        verify_folder_files: editor,
        variants: baked.map(|b| b.pending),
    };
    plan.check_current(project, cancel)?;
    // Left-out parts are listed for the Save hitsounds summary, which every Save shows first.
    diagnostics.extend(plan.left_out.iter().map(|entry| left_out_problem(entry, path)));
    Ok(plan)
}

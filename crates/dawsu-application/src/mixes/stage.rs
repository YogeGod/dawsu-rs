//! Staging one-shot mixes for Save, Generate, and Copy difficulties.

use super::silent::{Blank, Blanks};
use super::{
    Assets, MixFiles, MixFormat, PREFIX, RoleMerges, StagedMix, circle_indexes, keep, mix_place, passthrough_single_layer, read_indexed_mixes, replace_moment,
    replace_moment_with_volume, reserved_mix_names,
};
use crate::pending::{Pending, listing};
use crate::silent_switch::own_file;
use crate::{ExportSettings, export_settings, lane_name, sample_path};
use dawsu_audio::{AudioClip, ScheduledSound};
use dawsu_export::mix_index::{IndexedMixes, timing_set as resolve_timing_set};
use dawsu_export::mixdown::{RenderedMix, RenderedRoleWaves};
use dawsu_export::rc_master::MixNotes;
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound, digest::sha256_hex};
use dawsu_hitsounding::{
    BodyState, Compiled, Decompiled, Hitsounds, Lane, LaneSource, MomentId, Place, Placement, ProblemKind, SaveProblem, compile, compile::merge_roles,
    decompile, rules,
};
use dawsu_osu_format::{FolderIndex, OsuFile};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::Arc;

/// Why the mixes of a difficulty were not staged.
#[derive(Debug)]
pub(crate) enum StageFailure {
    /// These hits have no room for their mix. The others do.
    NoRoom(Vec<SaveProblem>),
    Stopped(String),
}

impl From<String> for StageFailure {
    fn from(error: String) -> Self {
        Self::Stopped(error)
    }
}

impl From<&str> for StageFailure {
    fn from(error: &str) -> Self {
        Self::Stopped(error.into())
    }
}

impl From<StageFailure> for String {
    fn from(failure: StageFailure) -> Self {
        match failure {
            StageFailure::Stopped(error) => error,
            StageFailure::NoRoom(problems) => {
                let time = problems[0].time.ms();
                format!("Could not make the sample mix at {time:.0} ms: {}", crate::problem_description(&problems[0].kind, time))
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn stage_in_file(
    source: &Hitsounds,
    file: OsuFile,
    problems: &[SaveProblem],
    root: &Path,
    defaults: &Path,
    expected: &[u8],
    placement: Placement,
    already_staged: &[StagedMix],
    settings: Option<&ExportSettings>,
    previous_mixes: &[String],
    start_index: u32,
    format: MixFormat,
    pending: &Pending,
    cancel: &dyn Fn() -> bool,
) -> Result<(OsuFile, MixFiles), String> {
    let (file, files) = stage_in_file_with_options(
        source,
        None,
        file,
        problems,
        root,
        defaults,
        expected,
        placement,
        already_staged,
        settings,
        previous_mixes,
        start_index,
        format,
        pending,
        false,
        crate::export_manifest::SingleSampleFormat::MatchMixFormat,
        &BTreeMap::new(),
        Some(&[]),
        cancel,
    )?;
    files.check(&file)?;
    Ok((file, files))
}

/// `drawn` is what the difficulty must play. It has the volume of a slider whose start gets a mix,
/// and the check after the write (`MixFiles::check`) compares every other hit with it.
/// `silent` is `None` when hits without a hitnormal get no blank one. Otherwise it has the
/// hitnormals that the other difficulties of the same write will play: no blank may replace one.
#[allow(clippy::too_many_arguments)]
pub(crate) fn stage_in_file_with_options(
    source: &Hitsounds,
    drawn: Option<&Hitsounds>,
    file: OsuFile,
    problems: &[SaveProblem],
    root: &Path,
    defaults: &Path,
    expected: &[u8],
    placement: Placement,
    already_staged: &[StagedMix],
    settings: Option<&ExportSettings>,
    previous_mixes: &[String],
    start_index: u32,
    format: MixFormat,
    pending: &Pending,
    auto_fix: bool,
    single_format: crate::export_manifest::SingleSampleFormat,
    index_schema: &BTreeMap<String, u32>,
    silent: Option<&[SampleIdentity]>,
    cancel: &dyn Fn() -> bool,
) -> Result<(OsuFile, MixFiles), StageFailure> {
    let mut listing = listing(root, pending)?;
    listing.extend(already_staged.iter().filter_map(|m| m.path.file_name()?.to_str().map(str::to_owned)));
    let mut hits = match decompile(&file, &listing, cancel, &mut |_, _| {}) {
        Decompiled::Done(hits) => hits,
        Decompiled::Cancelled => return Err("Sample mix preparation cancelled".into()),
        Decompiled::UnsupportedMode { .. } => return Err("Cannot mix this difficulty".into()),
    };
    let mut files = MixFiles::default();
    if let Some(settings) = settings {
        // Generate always masters its mixes: the Auto-fix box only re-encodes single-sound copies,
        // and tells how an older dawsu! wrote the earlier files a hit keeps.
        files.prepare_export(
            source,
            &mut hits,
            &file,
            problems,
            root,
            defaults,
            settings,
            already_staged,
            start_index,
            format,
            previous_mixes,
            pending,
            index_schema,
            silent,
            auto_fix,
            cancel,
        )?;
    } else {
        files.prepare_with_options(
            source,
            &mut hits,
            &file,
            problems,
            root,
            defaults,
            expected,
            already_staged,
            start_index,
            format,
            pending,
            auto_fix,
            single_format,
            index_schema,
            silent,
            cancel,
        )?;
    }
    // A start that has its mix already stays as it is, and its slider too: the mapper may have
    // given the slider a volume of its own since, as beside any other hit that is there already.
    let changed: HashSet<_> = hits.moments().iter().filter(|m| m.is_changed()).map(|m| m.place()).collect();
    let (new, in_place): (Vec<_>, Vec<_>) = problems.iter().cloned().partition(|problem| changed.contains(&problem.place));
    if let Some(drawn) = drawn {
        hits.set_body_volumes_beside_mixes(drawn, &new);
    }
    match compile(&file, &hits, placement, cancel, &mut |_, _| {}) {
        Compiled::Done { file, problems } if problems.is_empty() => {
            let mut after_listing = listing;
            after_listing.extend(files.staged.iter().filter_map(|mix| mix.path.file_name()?.to_str().map(str::to_owned)));
            after_listing.sort();
            after_listing.dedup();
            files.listing = after_listing;
            let places: BTreeSet<_> = new.iter().chain(&in_place).filter_map(|problem| mix_place(problem.place)).collect();
            let mut plays = drawn.cloned().unwrap_or_else(|| hits.clone());
            add_new_files(&mut plays, &places, already_staged.iter().chain(&files.staged));
            if let Some(drawn) = drawn {
                put_mixes_in(&mut plays, &places, drawn, &hits, &new, &in_place);
            }
            files.verified_hits = Some(plays);
            Ok((file, files))
        }
        Compiled::Done { problems, .. } => Err(StageFailure::NoRoom(problems)),
        Compiled::Cancelled => Err("Sample mix preparation cancelled".into()),
    }
}

/// Whether these sounds are the mapper's own additions of one set and index. They can keep their
/// files beside a blank hitnormal, so nothing is mixed.
pub(crate) fn needs_only_blank(source: &Hitsounds, layers: &[(SampleIdentity, i32)]) -> bool {
    merge_roles(layers).files.len() == layers.len()
        && matches!(dawsu_hitsounding::compile::mix_reason(layers), Some(dawsu_hitsounding::compile::MixReason::NoHitnormal))
        && layers.iter().all(|(lane, _)| own_file(source, lane))
}

type MixPlace = (dawsu_hitsounding::ObjectId, Option<usize>);

/// Lets `expected` find the files its mixes at `places` play. One that another hit now takes from
/// the skin stays out, so the check after the write still sees that this hit changes.
pub(super) fn add_new_files<'s>(expected: &mut Hitsounds, places: &BTreeSet<MixPlace>, staged: impl Iterator<Item = &'s StagedMix>) {
    let others = expected.moments().iter().filter(|moment| mix_place(moment.place()).is_none_or(|place| !places.contains(&place)));
    let from_skin = |lane: &&SampleIdentity| expected.lane(lane).is_some_and(|lane| lane.source == LaneSource::Skin);
    let taken: HashSet<_> = others.flat_map(|moment| moment.hits()).filter(from_skin).cloned().collect();
    let names = staged.filter_map(|mix| Some(mix.path.file_name()?.to_str()?.to_owned()));
    let names: Vec<_> = names.filter(|name| rules::read_sample_file_name(name).is_none_or(|lane| !taken.contains(&lane))).collect();
    expected.add_folder_samples(&names);
}

/// Gives `expected`, the hits as `drawn`, the sounds of `mixed` at `places`: the hits of `new` mixes
/// and of those `in_place` already. Every other hit must play what was drawn, whatever the compiled
/// file says.
fn put_mixes_in(expected: &mut Hitsounds, places: &BTreeSet<MixPlace>, drawn: &Hitsounds, mixed: &Hitsounds, new: &[SaveProblem], in_place: &[SaveProblem]) {
    expected.set_body_volumes_beside_mixes(drawn, new);
    let kept: HashSet<_> = in_place.iter().map(|problem| problem.place).collect();
    for (index, body) in drawn.bodies().iter().enumerate().filter(|(_, body)| kept.contains(&Place::SliderNode { object: body.object(), node: 0 })) {
        expected.set_body_state(index, BodyState { volume: body.decompiled_state().volume, ..body.state() });
    }
    let at: HashMap<_, _> = drawn.moments().iter().enumerate().map(|(index, moment)| (moment.place(), MomentId(index))).collect();
    for moment in mixed.moments().iter().filter(|moment| mix_place(moment.place()).is_some_and(|place| places.contains(&place))) {
        if let Some(&id) = at.get(&moment.place()) {
            expected.set_moment_state(id, moment.volume(), moment.hits().map(|lane| (lane.clone(), moment.hit_volume(lane))).collect::<Vec<_>>());
        }
    }
}

impl MixFiles {
    /// Reads `file` back and compares it with what it must play.
    pub(crate) fn check(&self, file: &OsuFile) -> Result<(), String> {
        let Some(hits) = &self.verified_hits else { return Ok(()) };
        dawsu_hitsounding::verify_compiled_osu(&file.to_bytes(), hits, &self.listing).map_err(|mismatch| mismatch.to_string())
    }

    /// `target` holds the hits of `file`.
    #[allow(clippy::too_many_arguments)]
    fn prepare_export(
        &mut self,
        source: &Hitsounds,
        target: &mut Hitsounds,
        file: &OsuFile,
        problems: &[SaveProblem],
        root: &Path,
        defaults: &Path,
        settings: &ExportSettings,
        already_staged: &[StagedMix],
        start_index: u32,
        format: MixFormat,
        // The target's reuse set: mix files it already references, reused when their sound matches.
        previous_mixes: &[String],
        pending: &Pending,
        index_schema: &BTreeMap<String, u32>,
        silent: Option<&[SampleIdentity]>,
        auto_fix: bool,
        cancel: &dyn Fn() -> bool,
    ) -> Result<(), String> {
        settings.validate()?;
        let rules = export_settings::Rules::new(settings);
        let defaults_list = crate::pending::sample_folder(defaults);
        let moments: HashMap<_, _> =
            target.moments().iter().enumerate().filter_map(|(index, moment)| Some((mix_place(moment.place())?, MomentId(index)))).collect();
        let mut indexes = read_indexed_mixes(root, &OsuFile::read(Vec::new()).file, already_staged, start_index, pending, index_schema.clone())?;
        let folder_files = listing(root, pending)?;
        let assets = Assets {
            source,
            root,
            pending,
            defaults,
            defaults_list: defaults_list.clone(),
            folder_files: &folder_files,
            folder_index: FolderIndex::new(&folder_files),
        };
        let mut direct = RoleMerges { silent: silent.is_some(), others: silent.unwrap_or_default(), already_staged, ..Default::default() };
        let previous_mixes = previous_mixes.iter().map(String::as_str).collect::<BTreeSet<_>>();
        let mut inputs = HashMap::<SampleIdentity, (String, Arc<AudioClip>)>::new();
        let mut rendered = HashMap::new();
        let mut described = BTreeSet::new();
        for problem in problems {
            if cancel() {
                return Err("Generate cancelled during sample mixing.".into());
            }
            let ProblemKind::NeedsSampleMix(layers) = &problem.kind else {
                return Err("Expected a Generate sample mix plan.".into());
            };
            let moment = mix_place(problem.place).and_then(|place| moments.get(&place)).copied().ok_or("Sample mix has no matching Generate circle.")?;
            if self.silence_with_blank(&mut direct, &assets, &mut indexes, target, moment, problem.place, layers, file)? {
                continue;
            }
            let highest = layers.iter().map(|(_, volume)| (*volume).max(8)).max().unwrap_or(100);
            let mut labels = Vec::with_capacity(layers.len());
            let mut identities = Vec::with_capacity(layers.len());
            for (identity, volume) in layers {
                identities.push(identity.clone());
                if !inputs.contains_key(identity) {
                    let lane = source.lane(identity).ok_or("Sample mix lane is missing.")?;
                    let name = lane_name(identity);
                    let path = sample_path(lane, root, pending, defaults, &defaults_list).map_err(|error| format!("Could not mix {name}: {error}"))?;
                    let input = fs::read(&path).map_err(|error| format!("Reading {name}: {error}"))?;
                    let fingerprint = sha256_hex(&input).to_ascii_uppercase();
                    let clip = dawsu_export::rc_master::decode_or_blank(&path, cancel).map_err(|error| format!("Could not mix {name}: {error}"))?;
                    if fs::read(&path).map_err(|error| format!("Checking {name}: {error}"))? != input {
                        return Err(format!("{name} changed during Generate. Review again."));
                    }
                    let (kind, name) = match &lane.source {
                        LaneSource::File(name) => ("BeatmapFile", name.clone()),
                        LaneSource::Skin => ("Skin", name),
                    };
                    let label = format!("hit:{kind}:{}@{fingerprint}", name.replace('\\', "/").to_lowercase());
                    inputs.insert(identity.clone(), (label, clip));
                }
                let label = &inputs[identity].0;
                labels.push(if settings.pair_samples {
                    format!("{label}@balance:{}", export_settings::balance((*volume).max(8), highest))
                } else {
                    label.clone()
                });
            }
            labels.sort();
            let (rule, keep) = rules.resolve(problem.time.ms(), &labels);
            if keep {
                return Err(format!("The preset requests original files at {:.0} ms, where the sounds need mixing.", problem.time.ms()));
            }
            let destination = rule.unwrap_or_else(|| settings.priority(&identities));
            let rule_key = export_settings::legacy_key(&labels);
            if described.insert((rule_key.clone(), destination)) {
                self.combinations.push(export_settings::ExportCombination {
                    key: rule_key,
                    time: problem.time.ms(),
                    layers: layers.iter().map(|(lane, volume)| format!("{} ({volume}%)", lane_name(lane))).collect(),
                    destination: destination.into(),
                });
            }
            fn hitnormal<'a>(mut hits: impl Iterator<Item = &'a SampleIdentity>) -> Option<SampleSet> {
                hits.find_map(|identity| match identity {
                    SampleIdentity::Standard { set, sound: Sound::Hit(Hitsound::Normal), .. } => Some(*set),
                    _ => None,
                })
            }
            // Without a hitnormal sound the skin's hitnormal plays in the circle's own normal set,
            // as Save keeps it, so circles of different sets do not share a result.
            let object_normal = (settings.pair_samples && hitnormal(identities.iter()).is_none()).then(|| hitnormal(target.moment(moment).hits())).flatten();
            let key = (destination, layers.as_slice(), object_normal);
            let outputs = if let Some(outputs) = rendered.get(&key) {
                outputs
            } else {
                let (bank, fused_role) = export_settings::slot(destination)?;
                let normal_bank = if settings.pair_samples { hitnormal(identities.iter()).or(object_normal).unwrap_or(bank) } else { bank };
                let mut components = BTreeMap::<Hitsound, Vec<ScheduledSound>>::new();
                components.entry(Hitsound::Normal).or_default();
                let has_normal_layer = settings.pair_samples
                    && layers.iter().any(|(lane, _)| {
                        !matches!(lane, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Whistle | Hitsound::Finish | Hitsound::Clap), .. })
                    });
                let object_volume =
                    if settings.pair_samples && !has_normal_layer { layers.iter().map(|(_, v)| *v).max().unwrap_or(100).clamp(5, 100) } else { 100 };
                let mut by_role = BTreeMap::new();
                for (lane, volume) in layers {
                    let role = if settings.pair_samples {
                        match lane {
                            SampleIdentity::Standard { sound: Sound::Hit(role), .. } => *role,
                            _ => Hitsound::Normal,
                        }
                    } else {
                        fused_role
                    };
                    by_role.entry(role).or_insert_with(Vec::new).push((lane.clone(), *volume));
                    components.entry(role).or_default().push(ScheduledSound {
                        at_ms: 0.0,
                        end_ms: None,
                        clip: inputs[lane].1.clone(),
                        gain: *volume as f32 / object_volume as f32,
                        strip_id: 0,
                        shape: Default::default(),
                    });
                }
                // One default sound alone is encoded as it is, never mastered.
                let plays_default = |role| matches!(by_role.get(&role).map(Vec::as_slice), Some([(id, _)]) if source.lane(id).is_some_and(|l| matches!(l.source, LaneSource::Skin)));
                let roles: Vec<_> = components
                    .into_iter()
                    .map(|(role, cues)| {
                        let bank = if role == Hitsound::Normal { normal_bank } else { bank };
                        (bank, role, cues, plays_default(role))
                    })
                    .collect();
                let slots: Vec<_> = roles.iter().map(|(bank, role, _, _)| (*bank, *role)).collect();
                let blank = silent.is_some() && layers.iter().any(|(lane, _)| own_file(source, lane));
                let roles = roles.into_iter().filter(|(_, _, cues, _)| blank || !settings.pair_samples || !cues.is_empty()).collect();
                let bytes_of = |waves: &RenderedRoleWaves| -> Vec<(SampleSet, Hitsound, Vec<u8>)> {
                    waves.iter().map(|(bank, role, rendered)| (*bank, *role, rendered.bytes.clone())).collect()
                };
                let waves = keep::roles(roles, format, auto_fix, cancel, |waves| {
                    indexes.export_on_disk(root, &folder_files, &bytes_of(waves), format, &previous_mixes)
                })?;
                let wave_bytes = bytes_of(&waves);
                let (index, reused) = indexes.allocate_export(root, &folder_files, &wave_bytes, format, &previous_mixes)?;
                let outputs: Vec<_> = slots
                    .iter()
                    .map(|(bank, role)| SampleIdentity::Standard { set: *bank, sound: Sound::Hit(*role), index: CustomIndex::new(index) })
                    .collect();
                let before = self.staged.len();
                let files: Vec<&[(SampleIdentity, i32)]> = waves.iter().map(|w| by_role.get(&w.1).map_or(&[][..], Vec::as_slice)).collect();
                let staged = waves.into_iter().map(|(bank, role, rendered)| (bank, role, rendered.extension.to_string(), rendered.bytes, rendered.notes));
                let kept = self.stage_roles(root, staged, index, reused);
                let kept_files: Vec<_> = kept.into_iter().map(|i| files[i]).collect();
                crate::default_copies::mark(&mut self.staged[before..], kept_files, object_volume, [source, &*target], layers);
                &*rendered.entry(key).or_insert((outputs, object_volume))
            };
            replace_moment_with_volume(target, moment, outputs.0.iter().cloned(), outputs.1);
        }
        self.index_schema = indexes.into_schema();
        Ok(())
    }

    /// Stages the role files at `index`, skipping exact `(path, bytes)` duplicates already staged,
    /// and returns the input indices of the entries newly pushed to `self.staged`.
    fn stage_roles(
        &mut self,
        root: &Path,
        files: impl IntoIterator<Item = (SampleSet, Hitsound, String, Vec<u8>, MixNotes)>,
        index: u32,
        reuse: bool,
    ) -> Vec<usize> {
        let mut kept = Vec::new();
        for (i, (bank, role, extension, bytes, notes)) in files.into_iter().enumerate() {
            let name = format!("{}{index}.{extension}", export_settings::slot_name(bank, role));
            let path = root.join(name);
            if self.staged.iter().any(|existing| existing.path == path && existing.wav == bytes) {
                continue;
            }
            self.staged.push(StagedMix { path, wav: bytes, reuse, overwrite_digest: None, index: Some(index), notes, default_copy: None });
            kept.push(i);
        }
        kept
    }

    /// Save's sample mixes (Yoge 2026-11-20): a moment osu! cannot hold is merged per role at one
    /// shared index, so its hitnormal stays a hitnormal and only sounds of one role share a file.
    /// The object plays at its loudest sound's volume, or louder when a file would clip, and each
    /// file holds its sounds at their volume over the object's. `target` holds the hits of `file`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn prepare_by_role(
        &mut self,
        source: &Hitsounds,
        target: &mut Hitsounds,
        file: &OsuFile,
        problems: &[SaveProblem],
        root: &Path,
        defaults: &Path,
        expected: &[u8],
        pending: &Pending,
        silent: bool,
        cancel: &dyn Fn() -> bool,
    ) -> Result<(), String> {
        let folder_files = listing(root, pending)?;
        let assets = Assets {
            source,
            root,
            pending,
            defaults,
            defaults_list: crate::pending::sample_folder(defaults),
            folder_files: &folder_files,
            folder_index: FolderIndex::new(&folder_files),
        };
        let expected = OsuFile::read(expected.to_vec()).file;
        let moments: HashMap<_, _> =
            target.moments().iter().enumerate().filter_map(|(index, moment)| Some((mix_place(moment.place())?, MomentId(index)))).collect();
        let mut indexes = read_indexed_mixes(root, &expected, &[], 2, pending, BTreeMap::new())?;
        // A circle holds its index on its own line, so an earlier Save's files are found there too.
        indexes.extend_reuse(circle_indexes(&expected));
        let mut roles = RoleMerges { silent, ..Default::default() };
        for problem in problems {
            let moment = *mix_place(problem.place).and_then(|id| moments.get(&id)).ok_or("Sample mix has no matching hit")?;
            if cancel() {
                return Err("Sample mix preparation cancelled".into());
            }
            let ProblemKind::NeedsSampleMix(layers) = &problem.kind else {
                return Err("Expected a sample mix plan".into());
            };
            self.merge_moment(&mut roles, &assets, &mut indexes, target, moment, problem.place, layers, file, true, cancel)?;
        }
        Ok(())
    }

    /// Lets a moment with only the mapper's own additions of one set and index keep their files,
    /// beside a blank hitnormal at that index. False when no set there is free for a blank.
    #[allow(clippy::too_many_arguments)]
    fn silence_with_blank(
        &mut self,
        roles: &mut RoleMerges<'_>,
        assets: &Assets,
        indexes: &mut IndexedMixes,
        target: &mut Hitsounds,
        moment: MomentId,
        place: Place,
        layers: &[(SampleIdentity, i32)],
        file: &OsuFile,
    ) -> Result<bool, String> {
        if !roles.silent || !needs_only_blank(assets.source, layers) {
            return Ok(false);
        }
        let merge = merge_roles(layers);
        let SampleIdentity::Standard { index, .. } = &layers[0].0 else { return Ok(false) };
        let object_normal = self.object_normal(roles, assets, target, moment, place, file)?;
        let Some((set, name, bytes)) = self.blank(roles, assets, target, index.get(), object_normal)? else { return Ok(false) };
        indexes.reserve_index(index.get());
        if !self.staged.iter().chain(roles.already_staged).any(|m| m.path == assets.root.join(&name)) {
            self.staged.push(StagedMix::indexed_bytes(assets.root, &name, index.get(), bytes));
        }
        replace_moment_with_volume(target, moment, merge.hits(index.get(), set), layers[0].1);
        Ok(true)
    }

    /// The blank hitnormal for an object of `set` beside additions at `index`.
    fn blank(&self, roles: &mut RoleMerges<'_>, assets: &Assets, target: &Hitsounds, index: u32, set: SampleSet) -> Result<Option<Blank>, String> {
        if roles.blanks.is_none() {
            roles.blanks = Some(Blanks::read(assets, target, roles.others, roles.already_staged)?);
        }
        Ok(roles.blanks.as_ref().and_then(|blanks| blanks.choose(assets, self.staged.iter().chain(roles.already_staged), index, set)))
    }

    /// The hitnormal set of the moment's object, a hit of `file`. The problem moment kept its old
    /// line, so its hitnormal shows it. A sample file has no set: then it is the timing line's. So
    /// it is with Silent hitnormals off for a blank that stands in for one of that set.
    fn object_normal(
        &self,
        roles: &mut RoleMerges<'_>,
        assets: &Assets,
        target: &Hitsounds,
        moment: MomentId,
        place: Place,
        file: &OsuFile,
    ) -> Result<SampleSet, String> {
        let own = target.moment(moment).hits().find_map(|lane| match lane {
            SampleIdentity::Standard { set, sound: Sound::Hit(Hitsound::Normal), index } => Some((*set, index.get(), lane)),
            _ => None,
        });
        if let Some((set, _, lane)) = own
            && (roles.silent || !*roles.blank_normals.entry(lane.clone()).or_insert_with(|| plays_blank(assets, target, lane)))
        {
            return Ok(set);
        }
        let line = resolve_timing_set(file, assets.folder_files, &mut roles.sections, place);
        match own {
            Some((set, index, _)) if set != line && self.blank(roles, assets, target, index, line)?.is_none_or(|(blank, ..)| blank != set) => Ok(set),
            _ => Ok(line),
        }
    }

    /// Merges one moment per role at one shared index and points the moment at those files.
    #[allow(clippy::too_many_arguments)]
    fn merge_moment<'l>(
        &mut self,
        roles: &mut RoleMerges<'l>,
        assets: &Assets,
        indexes: &mut IndexedMixes,
        target: &mut Hitsounds,
        moment: MomentId,
        place: Place,
        layers: &'l [(SampleIdentity, i32)],
        file: &OsuFile,
        skip_same_slot_skin: bool,
        cancel: &dyn Fn() -> bool,
    ) -> Result<(), String> {
        if self.silence_with_blank(roles, assets, indexes, target, moment, place, layers, file)? {
            return Ok(());
        }
        let merge = merge_roles(layers);
        let object_normal = self.object_normal(roles, assets, target, moment, place, file)?;
        let silence = roles.silent && !merge.has_hitnormal() && layers.iter().any(|(lane, _)| own_file(assets.source, lane));
        let cache_key = (layers, (!merge.has_hitnormal()).then_some(object_normal));
        let (index, volume) = match roles.by_layers.get(&cache_key) {
            Some(found) => *found,
            None => {
                let resolve = |lane: &Lane| sample_path(lane, assets.root, assets.pending, assets.defaults, &assets.defaults_list);
                let mut merged = keep::merge(
                    assets,
                    indexes,
                    &roles.earlier_at,
                    target,
                    &merge,
                    object_normal,
                    &resolve,
                    &mut roles.clips,
                    skip_same_slot_skin,
                    silence,
                    cancel,
                )?;
                let find = |merged: &keep::Merged| keep::found_with_left_out_copies(assets, indexes, &roles.earlier_at, target, &merge, merged, layers);
                let mut earlier = if skip_same_slot_skin { None } else { find(&merged) };
                if !skip_same_slot_skin && earlier.is_none() {
                    let written = merged.clone().into_2_4_0();
                    earlier = find(&written);
                    if earlier.is_some() {
                        merged = written;
                    }
                }
                let keep::Merged { volume, orig_indices, outputs, notes, skin_slots, needs_skin_hitnormal, .. } = merged;
                // Another hit of this plan, or of an earlier target of the same write, may have found
                // the same earlier index (the same sounds at another volume, a difficulty copied from
                // another): each file is staged there once, and a different sound under a staged
                // name takes a fresh index instead.
                let earlier_targets = roles.already_staged;
                let staged_at = |index: u32, (set, role, ext, _): &(SampleSet, Hitsound, String, Vec<u8>)| {
                    let path = assets.root.join(format!("{}{index}.{ext}", export_settings::slot_name(*set, *role)));
                    self.staged.iter().chain(earlier_targets).find(|mix| mix.path == path).map(|mix| mix.wav.clone())
                };
                let earlier = earlier.filter(|&index| outputs.iter().all(|output| staged_at(index, output).is_none_or(|wav| wav == output.3)));
                let (index, reuse, to_stage) = match earlier {
                    Some(index) => {
                        indexes.reserve_index(index);
                        (index, false, (0..outputs.len()).filter(|&i| staged_at(index, &outputs[i]).is_none()).collect())
                    }
                    None => {
                        indexes.allocate_roles_packed(assets.root, assets.folder_files, &assets.folder_index, &outputs, &skin_slots, needs_skin_hitnormal)?
                    }
                };
                let before = self.staged.len();
                let mut slots: Vec<_> = outputs.into_iter().zip(notes).map(Some).collect();
                let mut staged_layers = Vec::with_capacity(to_stage.len());
                let staged_iter = to_stage.into_iter().filter_map(|i| {
                    let ((set, role, ext, bytes), notes) = slots[i].take()?;
                    staged_layers.push(merge.files.get(orig_indices[i]).map_or(&[][..], |f| f.layers.as_slice()));
                    Some((set, role, ext, bytes, notes))
                });
                let kept = self.stage_roles(assets.root, staged_iter, index, reuse);
                let kept_layers: Vec<_> = kept.into_iter().map(|i| staged_layers[i]).collect();
                // An earlier index keeps its files on disk; the left-out copies stay new there.
                for mix in self.staged[before..].iter_mut().filter(|_| earlier.is_some()) {
                    mix.reuse = fs::read(&mix.path).is_ok_and(|bytes| bytes == mix.wav);
                }
                crate::default_copies::mark(&mut self.staged[before..], kept_layers, volume, [assets.source, target], layers);
                roles.by_layers.insert(cache_key, (index, volume));
                (index, volume)
            }
        };
        replace_moment(target, moment, merge.hits(index, object_normal));
        target.set_volume(moment, volume);
        Ok(())
    }

    /// `target` holds the hits of `file`.
    #[allow(clippy::too_many_arguments)]
    fn prepare_with_options(
        &mut self,
        source: &Hitsounds,
        target: &mut Hitsounds,
        file: &OsuFile,
        problems: &[SaveProblem],
        root: &Path,
        defaults: &Path,
        expected: &[u8],
        already_staged: &[StagedMix],
        start_index: u32,
        format: MixFormat,
        pending: &Pending,
        auto_fix: bool,
        single_format: crate::export_manifest::SingleSampleFormat,
        index_schema: &BTreeMap<String, u32>,
        silent: Option<&[SampleIdentity]>,
        cancel: &dyn Fn() -> bool,
    ) -> Result<(), String> {
        let defaults_list = crate::pending::sample_folder(defaults);
        let expected = OsuFile::read(expected.to_vec()).file;
        let existing: BTreeSet<_> =
            expected.hit_objects().into_iter().filter_map(|object| object.hit_sample()?.filename.clone()).filter(|name| name.starts_with(PREFIX)).collect();
        let moments: HashMap<_, _> =
            target.moments().iter().enumerate().filter_map(|(index, moment)| Some((mix_place(moment.place())?, MomentId(index)))).collect();
        // A moment with an addition is merged per role, as Save does (Yoge 2026-11-20), so osu!'s
        // editor still shows its whistle, finish and clap; other moments are mixed into one file.
        let has_addition = |layers: &[(SampleIdentity, i32)]| {
            layers.iter().any(|(lane, _)| matches!(lane, SampleIdentity::Standard { sound: Sound::Hit(role), .. } if *role != Hitsound::Normal))
        };
        let per_role = |problem: &SaveProblem| matches!(&problem.kind, ProblemKind::NeedsSampleMix(layers) if has_addition(layers));
        let mut indexes = if problems.iter().any(|problem| matches!(problem.place, Place::SliderNode { .. }) || per_role(problem)) {
            let mut idx = read_indexed_mixes(root, &expected, already_staged, start_index, pending, index_schema.clone())?;
            keep::seed_staged_roles(&mut idx, already_staged);
            Some(idx)
        } else {
            None
        };
        let mut names = if problems.iter().any(|problem| !matches!(problem.place, Place::SliderNode { .. })) {
            reserved_mix_names(root, already_staged, pending)?
        } else {
            BTreeSet::new()
        };
        let mut clips = HashMap::new();
        let mut rendered = HashMap::<(bool, &[(SampleIdentity, i32)]), SampleIdentity>::new();
        let folder_files = listing(root, pending)?;
        let assets = Assets {
            source,
            root,
            pending,
            defaults,
            defaults_list: defaults_list.clone(),
            folder_files: &folder_files,
            folder_index: FolderIndex::new(&folder_files),
        };
        let (silent, others) = (silent.is_some(), silent.unwrap_or_default());
        let mut roles = RoleMerges { silent, others, earlier_at: circle_indexes(&expected), already_staged, ..RoleMerges::default() };

        for problem in problems {
            let moment = *mix_place(problem.place).and_then(|id| moments.get(&id)).ok_or("Sample mix has no matching hit")?;
            if cancel() {
                return Err("Sample mix preparation cancelled".into());
            }
            let ProblemKind::NeedsSampleMix(layers) = &problem.kind else {
                return Err("Expected a sample mix plan".into());
            };
            if has_addition(layers) {
                let indexes = indexes.as_mut().ok_or("Sample mix indexes are missing")?;
                self.merge_moment(&mut roles, &assets, indexes, target, moment, problem.place, layers, file, false, cancel)?;
                continue;
            }
            let slider = matches!(problem.place, Place::SliderNode { .. });
            let key = (slider, layers.as_slice());
            let sample = if let Some(sample) = rendered.get(&key) {
                sample.clone()
            } else {
                let passthrough = (!slider && !auto_fix)
                    .then(|| passthrough_single_layer(source, Some(target), layers, root, pending, defaults, &defaults_list, single_format))
                    .flatten();
                let (sample, staged) = if let Some((ext, bytes)) = passthrough {
                    let (name, staged) = StagedMix::new_generated_ext(root, bytes, MixNotes::default(), &ext, existing.iter(), &mut names)?;
                    (SampleIdentity::File(name), staged)
                } else {
                    let resolve = |lane: &Lane| sample_path(lane, root, pending, defaults, &defaults_list);
                    let slider_indexes = indexes.as_ref().filter(|_| slider);
                    let on_disk = |mixed: &RenderedMix| match slider_indexes {
                        Some(indexes) => indexes.reusable(root, &mixed.bytes, format).is_some(),
                        None => StagedMix::on_disk(root, &mixed.bytes, mixed.extension, existing.iter()).is_some(),
                    };
                    let mixed = keep::layers(source, Some(target), layers, &resolve, &mut clips, format, None, auto_fix, cancel, on_disk)?;
                    if let Some(indexes) = indexes.as_mut().filter(|_| slider) {
                        let (index, reuse) = indexes.allocate(root, &mixed.bytes, format)?;
                        let identity = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(index) };
                        let path = root.join(format!("normal-hitnormal{index}.{}", mixed.extension));
                        (
                            identity,
                            StagedMix { path, wav: mixed.bytes, reuse, overwrite_digest: None, index: Some(index), notes: mixed.notes, default_copy: None },
                        )
                    } else {
                        let (name, staged) = StagedMix::new_generated_ext(root, mixed.bytes, mixed.notes, mixed.extension, existing.iter(), &mut names)?;
                        (SampleIdentity::File(name), staged)
                    }
                };
                self.staged.push(if auto_fix {
                    staged
                } else {
                    crate::default_copies::marked(staged, layers, [source, &*target], crate::default_copies::Kind::Hit)
                });
                rendered.insert(key, sample.clone());
                sample
            };
            replace_moment(target, moment, [sample]);
        }
        if let Some(indexes) = indexes {
            self.index_schema = indexes.into_schema();
        }
        Ok(())
    }
}

fn plays_blank(assets: &Assets, target: &Hitsounds, lane: &SampleIdentity) -> bool {
    let Some(lane) = target.lane(lane).filter(|lane| matches!(lane.source, LaneSource::File(_))) else { return false };
    sample_path(lane, assets.root, assets.pending, assets.defaults, &assets.defaults_list)
        .is_ok_and(|path| fs::read(path).is_ok_and(|bytes| crate::sample_checks::is_blank_wav(&bytes)))
}

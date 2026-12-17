//! Render the compiler's one-shot mix plans and stage their files until Apply or Save.

use crate::pending::{Pending, listing};
use crate::{ExportSettings, export_settings, lane_name, sample_path};
use dawsu_audio::{AudioClip, ScheduledSound};
use dawsu_export::mix_index::{IndexedMixes, has_contents, reserve_name, timing_set as resolve_timing_set};
use dawsu_export::mixdown::{RenderedMix, RenderedRoleWaves, decode_staged_clip, is_synthetic_silent_normal, render_tick_sample as export_render_tick_sample};
use dawsu_export::rc_master::MixNotes;
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound, digest::sha256_hex, safe_write};
use dawsu_hitsounding::{
    Compiled, Decompiled, Hitsounds, Lane, LaneSource, MomentId, Place, Placement, ProblemKind, SaveProblem, compile, compile::merge_roles, decompile,
};
use dawsu_osu_format::{FolderIndex, OsuFile};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub(super) mod keep;

pub use dawsu_export::MixFormat;
pub(crate) use dawsu_export::mix_index::{mix_place, name_is_reserved, replace_moment_with_volume};
pub(super) use dawsu_export::mixdown::MIX_PREFIX as PREFIX;

pub(crate) fn can_render(problem: &SaveProblem, placement: Placement) -> bool {
    dawsu_hitsounding::compile::problem_is_mixable(problem, placement)
}

fn read_indexed_mixes(
    root: &Path,
    expected: &OsuFile,
    already_staged: &[StagedMix],
    start_index: u32,
    pending: &Pending,
    schema: BTreeMap<String, u32>,
) -> Result<IndexedMixes, String> {
    let mut reserved = occupied_indexes(root, pending)?;
    reserved.extend(already_staged.iter().filter_map(|mix| mix.index));
    Ok(IndexedMixes::from_expected_file(reserved, expected, start_index, schema))
}

/// The custom indexes the circles of `expected` play, where an earlier write's per-role files sit.
fn circle_indexes(expected: &OsuFile) -> BTreeSet<u32> {
    expected
        .hit_objects()
        .iter()
        .filter_map(|object| object.hit_sample())
        .map(|sample| sample.index)
        .filter(|index| *index > 1)
        .map(|index| index as u32)
        .collect()
}

#[derive(Default)]
pub(crate) struct MixFiles {
    pub(super) staged: Vec<StagedMix>,
    pub(super) combinations: Vec<export_settings::ExportCombination>,
    pub(super) index_schema: BTreeMap<String, u32>,
    pub(super) verified_hits: Option<Hitsounds>,
}

#[derive(Clone)]
pub(super) struct StagedMix {
    pub(super) path: PathBuf,
    pub(super) wav: Vec<u8>,
    reuse: bool,
    pub(super) index: Option<u32>,
    /// What mastering did to the file, or could not fix (`rc_master`), for the warning lines.
    notes: MixNotes,
    /// Set when the file holds only one default sound (`default_copies`): Export asks before writing it.
    pub(super) default_copy: Option<crate::default_copies::Mark>,
}

impl StagedMix {
    pub(super) fn is_reused(&self) -> bool {
        self.reuse
    }

    pub(super) fn digest(&self) -> String {
        sha256_hex(&self.wav)
    }

    pub(super) fn wav_bytes(&self) -> &[u8] {
        &self.wav
    }

    pub(super) fn notes(&self) -> &MixNotes {
        &self.notes
    }

    pub(super) fn new_generated_ext<'a>(
        root: &Path,
        wav: Vec<u8>,
        notes: MixNotes,
        ext: &str,
        existing: impl Iterator<Item = &'a String>,
        names: &mut BTreeSet<String>,
    ) -> Result<(String, Self), String> {
        let reusable = Self::on_disk(root, &wav, ext, existing);
        let name = match reusable {
            Some(name) => name.clone(),
            None => reserve_name(&format!("{PREFIX}{}-", sha256_hex(&wav)), ext, names)?,
        };
        let mix = Self { path: root.join(&name), wav, reuse: reusable.is_some(), index: None, notes, default_copy: None };
        Ok((name, mix))
    }

    /// The name an earlier write gave these bytes, among the names the map refers to, when the file
    /// still holds them.
    pub(super) fn on_disk<'a>(root: &Path, wav: &[u8], ext: &str, mut existing: impl Iterator<Item = &'a String>) -> Option<&'a String> {
        let (stem, suffix) = (format!("{PREFIX}{}-", sha256_hex(wav)), format!(".{ext}"));
        existing.find(|name| name.starts_with(&stem) && name.ends_with(&suffix) && has_contents(root, name, wav))
    }

    /// Stages a pre-built indexed sample (such as a 44-byte silent hitnormal or `slidertick` file).
    pub(super) fn indexed_bytes(root: &Path, name: &str, index: u32, bytes: Vec<u8>) -> Self {
        let path = root.join(name);
        let reuse = fs::read(&path).is_ok_and(|on_disk| on_disk == bytes);
        Self { path, wav: bytes, reuse, index: Some(index), notes: MixNotes::default(), default_copy: None }
    }

    /// A pending file a Save writes as it is, checked by its name when published. A file another
    /// program put under the same name is used when it holds the same bytes; other bytes make
    /// the publish refuse and name it.
    pub(super) fn pending(root: &Path, name: &str, bytes: Vec<u8>) -> Self {
        let path = root.join(name);
        let reuse = fs::read(&path).is_ok_and(|on_disk| on_disk == bytes);
        Self { path, wav: bytes, reuse, index: None, notes: MixNotes::default(), default_copy: None }
    }

    pub(super) fn clip(&self) -> AudioClip {
        decode_staged_clip(&self.path, &self.wav)
    }
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(super) fn stage_in_file(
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
    stage_in_file_with_options(
        source,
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
        None,
        cancel,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn stage_in_file_with_options(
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
    auto_fix: bool,
    single_format: crate::export_manifest::SingleSampleFormat,
    index_schema: &BTreeMap<String, u32>,
    silent_normal_index: Option<u32>,
    cancel: &dyn Fn() -> bool,
) -> Result<(OsuFile, MixFiles), String> {
    let mut listing = listing(root, pending)?;
    if let Some(silent_idx) = silent_normal_index {
        let silent_name = format!("normal-hitnormal{silent_idx}.wav");
        if !listing.iter().any(|n| n.eq_ignore_ascii_case(&silent_name)) {
            listing.push(silent_name);
            listing.sort();
        }
    }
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
            auto_fix,
            cancel,
        )?;
    } else {
        files.prepare_with_options(
            source,
            &mut hits,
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
            silent_normal_index,
            cancel,
        )?;
    }
    match compile(&file, &hits, placement, cancel, &mut |_, _| {}) {
        Compiled::Done { file, problems } if problems.is_empty() => {
            let mut after_listing = listing;
            after_listing.extend(files.staged.iter().filter_map(|mix| mix.path.file_name()?.to_str().map(str::to_owned)));
            after_listing.sort();
            after_listing.dedup();
            dawsu_hitsounding::verify_compiled_osu(&file.to_bytes(), &hits, &after_listing).map_err(|mismatch| mismatch.to_string())?;
            files.verified_hits = Some(hits);
            Ok((file, files))
        }
        Compiled::Done { problems, .. } => Err(format!(
            "Could not make the sample mix at {:.0} ms: {}",
            problems[0].time.ms(),
            crate::problem_description(&problems[0].kind, problems[0].time.ms()),
        )),
        Compiled::Cancelled => Err("Sample mix preparation cancelled".into()),
    }
}

impl MixFiles {
    #[allow(clippy::too_many_arguments)]
    fn prepare_export(
        &mut self,
        source: &Hitsounds,
        target: &mut Hitsounds,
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
                // Paired samples write no hitnormal file for a moment without one: the object keeps
                // its normal set and the player's skin plays it, as Save does (Yoge 2026-11-20).
                let roles = roles.into_iter().filter(|(_, _, cues, _)| !(settings.pair_samples && cues.is_empty())).collect();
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
            self.staged.push(StagedMix { path, wav: bytes, reuse, index: Some(index), notes, default_copy: None });
            kept.push(i);
        }
        kept
    }

    /// Save's sample mixes (Yoge 2026-11-20): a moment osu! cannot hold is merged per role at one
    /// shared index, so its hitnormal stays a hitnormal and only sounds of one role share a file.
    /// The object plays at its loudest sound's volume, or louder when a file would clip, and each
    /// file holds its sounds at their volume over the object's.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn prepare_by_role(
        &mut self,
        source: &Hitsounds,
        target: &mut Hitsounds,
        problems: &[SaveProblem],
        root: &Path,
        defaults: &Path,
        expected: &[u8],
        pending: &Pending,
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
        let mut roles = RoleMerges::default();
        for problem in problems {
            let moment = *mix_place(problem.place).and_then(|id| moments.get(&id)).ok_or("Sample mix has no matching hit")?;
            if cancel() {
                return Err("Sample mix preparation cancelled".into());
            }
            let ProblemKind::NeedsSampleMix(layers) = &problem.kind else {
                return Err("Expected a sample mix plan".into());
            };
            self.merge_moment(&mut roles, &assets, &mut indexes, target, moment, problem.place, layers, &expected, true, cancel)?;
        }
        Ok(())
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
        expected: &OsuFile,
        skip_same_slot_skin: bool,
        cancel: &dyn Fn() -> bool,
    ) -> Result<(), String> {
        let merge = merge_roles(layers);
        // The problem moment kept its old line, so its hitnormal shows the object's normal set.
        // A sample file has no set: its object's hitnormal then comes from the timing line.
        let object_normal = target
            .moment(moment)
            .hits()
            .find_map(|lane| match lane {
                SampleIdentity::Standard { set, sound: Sound::Hit(Hitsound::Normal), .. } => Some(*set),
                _ => None,
            })
            .unwrap_or_else(|| resolve_timing_set(expected, assets.folder_files, &mut roles.sections, place));
        let cache_key = (layers, (!merge.has_hitnormal()).then_some(object_normal));
        let (index, volume) = match roles.by_layers.get(&cache_key) {
            Some(found) => *found,
            None => {
                let resolve = |lane: &Lane| sample_path(lane, assets.root, assets.pending, assets.defaults, &assets.defaults_list);
                let merged =
                    keep::merge(assets, indexes, &roles.earlier_at, target, &merge, object_normal, &resolve, &mut roles.clips, skip_same_slot_skin, cancel)?;
                let earlier = (!skip_same_slot_skin)
                    .then(|| keep::found_with_left_out_copies(assets, indexes, &roles.earlier_at, target, &merge, &merged, layers))
                    .flatten();
                let keep::Merged { volume, orig_indices, outputs, notes, skin_slots, needs_skin_hitnormal } = merged;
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
                    staged_layers.push(merge.files[orig_indices[i]].layers.as_slice());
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

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn prepare_with_options(
        &mut self,
        source: &Hitsounds,
        target: &mut Hitsounds,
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
        silent_normal_index: Option<u32>,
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
        // The "addition-only normal: silent" option's synthetic silent hitnormal keeps its own mixing.
        let has_addition = |layers: &[(SampleIdentity, i32)]| {
            layers.iter().any(|(lane, _)| matches!(lane, SampleIdentity::Standard { sound: Sound::Hit(role), .. } if *role != Hitsound::Normal))
                && !layers.iter().any(|(lane, _)| is_synthetic_silent_normal(lane, silent_normal_index))
        };
        let per_role = |problem: &SaveProblem| matches!(&problem.kind, ProblemKind::NeedsSampleMix(layers) if has_addition(layers));
        let mut indexes = if problems.iter().any(|problem| matches!(problem.place, Place::SliderNode { .. }) || per_role(problem)) {
            let mut idx = read_indexed_mixes(root, &expected, already_staged, start_index, pending, index_schema.clone())?;
            keep::seed_staged_roles(&mut idx, already_staged);
            if let Some(silent_idx) = silent_normal_index {
                idx.reserve_index(silent_idx);
            }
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
        let mut roles = RoleMerges { earlier_at: circle_indexes(&expected), already_staged, ..RoleMerges::default() };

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
                self.merge_moment(&mut roles, &assets, indexes, target, moment, problem.place, layers, &expected, false, cancel)?;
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
                    let mixed = keep::layers(source, Some(target), layers, &resolve, &mut clips, format, silent_normal_index, auto_fix, cancel, on_disk)?;
                    if let Some(indexes) = indexes.as_mut().filter(|_| slider) {
                        let (index, reuse) = indexes.allocate(root, &mixed.bytes, format)?;
                        let identity = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(index) };
                        let path = root.join(format!("normal-hitnormal{index}.{}", mixed.extension));
                        (identity, StagedMix { path, wav: mixed.bytes, reuse, index: Some(index), notes: mixed.notes, default_copy: None })
                    } else {
                        let (name, staged) = StagedMix::new_generated_ext(root, mixed.bytes, mixed.notes, mixed.extension, existing.iter(), &mut names)?;
                        (SampleIdentity::File(name), staged)
                    }
                };
                self.staged.push(if auto_fix || layers.iter().any(|(lane, _)| is_synthetic_silent_normal(lane, silent_normal_index)) {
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

#[allow(clippy::too_many_arguments)]
fn passthrough_single_layer(
    source: &Hitsounds,
    target: Option<&Hitsounds>,
    layers: &[(SampleIdentity, i32)],
    root: &Path,
    pending: &Pending,
    defaults: &Path,
    defaults_list: &[String],
    single_format: crate::export_manifest::SingleSampleFormat,
) -> Option<(String, Vec<u8>)> {
    if single_format != crate::export_manifest::SingleSampleFormat::Source {
        return None;
    }
    let [(identity, vol)] = layers else {
        return None;
    };
    if *vol != 100 {
        return None;
    }
    let lane = source.lane(identity).or_else(|| target.and_then(|t| t.lane(identity)))?;
    let path = sample_path(lane, root, pending, defaults, defaults_list).ok()?;
    crate::export_manifest::passthrough_single_sample(&path, single_format)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_tick_sample(
    source: &Hitsounds,
    layers: &[(SampleIdentity, i32)],
    root: &Path,
    pending: &Pending,
    defaults: &Path,
    format: MixFormat,
    auto_fix: bool,
    single_format: crate::export_manifest::SingleSampleFormat,
    cancel: &dyn Fn() -> bool,
) -> Result<(String, Vec<u8>), String> {
    let defaults_list = crate::pending::sample_folder(defaults);
    let resolve = |lane: &Lane| sample_path(lane, root, pending, defaults, &defaults_list);
    let passthrough = || passthrough_single_layer(source, None, layers, root, pending, defaults, &defaults_list, single_format);
    export_render_tick_sample(source, layers, &resolve, &passthrough, format, auto_fix, cancel)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn stage_timed_copy_with_options(
    source: &Hitsounds,
    file: &mut OsuFile,
    path: &Path,
    defaults: &Path,
    placements: &[dawsu_hitsounding::copy::SliderCopyPlacement],
    staged: &mut Vec<StagedMix>,
    details: &mut Vec<String>,
    pending: &Pending,
    format: MixFormat,
    auto_fix: bool,
    single_format: crate::export_manifest::SingleSampleFormat,
    cancel: &dyn Fn() -> bool,
    // Mixes before this index belong to an earlier part of the write (Generate): their names stay
    // reserved, but a target never points at them.
    own_from: usize,
) -> Result<(), String> {
    if placements.is_empty() {
        return Ok(());
    }
    let root = path.parent().ok_or("Missing mapset folder")?;
    let defaults_list = crate::pending::sample_folder(defaults);
    let mut names = reserved_mix_names(root, staged, pending)?;
    let events = file.storyboard_samples();
    let existing: Vec<_> = events.iter().map(|event| event.path.clone()).collect();
    let mut clips = HashMap::new();
    let mut rendered = BTreeMap::<&[(SampleIdentity, i32)], String>::new();
    for placement in placements {
        if cancel() {
            return Err("Copy cancelled during timed sample review.".into());
        }
        let layers = placement.layers.as_slice();
        let name = if let Some(name) = rendered.get(layers) {
            name.clone()
        } else {
            let (ext, bytes, notes) = if !auto_fix
                && let Some((ext, bytes)) = passthrough_single_layer(source, None, layers, root, pending, defaults, &defaults_list, single_format)
            {
                (ext, bytes, MixNotes::default())
            } else {
                let resolve = |lane: &Lane| sample_path(lane, root, pending, defaults, &defaults_list);
                let on_disk = |mixed: &RenderedMix| StagedMix::on_disk(root, &mixed.bytes, mixed.extension, existing.iter()).is_some();
                let mixed = keep::layers(source, None, layers, &resolve, &mut clips, format, None, auto_fix, cancel, on_disk)?;
                (mixed.extension.to_string(), mixed.bytes, mixed.notes)
            };
            let name = if let Some(previous) = staged[own_from..].iter().find(|mix| mix.index.is_none() && mix.wav == bytes) {
                previous.path.file_name().ok_or("Missing staged filename")?.to_string_lossy().into_owned()
            } else {
                let (name, mix) = StagedMix::new_generated_ext(root, bytes, notes, &ext, existing.iter(), &mut names)?;
                staged.push(mix);
                name
            };
            rendered.insert(layers, name.clone());
            name
        };
        // Storyboard events use song time directly, including for pre-v5 difficulties.
        let time = placement.time.ms();
        let role = match placement.role {
            dawsu_foundation::SliderSound::Tick => "tick",
            dawsu_foundation::SliderSound::Slide => "slide",
            _ => return Err("Unsupported timed slider sound.".into()),
        };
        if !events.iter().any(|event| {
            event.time == time
                && event.path == name
                && event.volume == placement.volume as f32
                && (event.layer == "0" || event.layer.eq_ignore_ascii_case("Background"))
        }) {
            file.insert_storyboard_sample(&format!("Sample,{time},0,\"{name}\",{}", placement.volume));
        }
        details.push(format!("{} · {time} ms · {role} · timed storyboard sample {name}", path.file_name().unwrap_or_default().to_string_lossy()));
    }
    Ok(())
}

type RoleLayerKey<'l> = (&'l [(SampleIdentity, i32)], Option<SampleSet>);

/// What per-role merging remembers across one difficulty's moments: identical layers share one index.
#[derive(Default)]
struct RoleMerges<'l> {
    by_layers: HashMap<RoleLayerKey<'l>, (u32, i32)>,
    clips: HashMap<SampleIdentity, Arc<AudioClip>>,
    sections: Option<HashMap<dawsu_osu_format::LineId, Option<String>>>,
    /// Where Copy and Generate find an earlier write's files that mastering would now re-make.
    earlier_at: BTreeSet<u32>,
    /// Files earlier targets of the same write staged (Copy and Export into several difficulties).
    already_staged: &'l [StagedMix],
}

struct Assets<'a> {
    source: &'a Hitsounds,
    root: &'a Path,
    pending: &'a Pending,
    defaults: &'a Path,
    defaults_list: Vec<String>,
    folder_files: &'a [String],
    folder_index: FolderIndex<'a>,
}

fn replace_moment(target: &mut Hitsounds, moment: MomentId, samples: impl IntoIterator<Item = SampleIdentity>) {
    replace_moment_with_volume(target, moment, samples, 100);
}

/// The custom indexes a new mix must not take: those the mapset's files and maps use, and those
/// of pending files and of names claimed for them.
pub(super) fn occupied_indexes(root: &Path, pending: &Pending) -> Result<BTreeSet<u32>, String> {
    use dawsu_hitsounding::rules::read_sample_file_name;
    let files = listing(root, pending)?;
    let (mut reserved, _) = crate::layers::reservations(root, &files)?;
    reserved.extend(pending.taken_indexes());
    reserved.extend(files.iter().filter_map(|name| match read_sample_file_name(name.rsplit(['/', '\\']).next()?)? {
        SampleIdentity::Standard { index, .. } => Some(index.get()),
        SampleIdentity::File(_) => None,
    }));
    Ok(reserved)
}

pub(super) struct PublishedMixes<'a> {
    staged: Vec<&'a StagedMix>,
    created: Vec<usize>,
    /// The ledger, the entries this publish added, and the earlier entries those replaced:
    /// a rollback drops its own and puts the earlier ones back.
    ledger: Option<(crate::pending::Ledger, Vec<String>, Vec<crate::pending::PendingSample>)>,
}

/// Writes the staged files, all or none. With a `ledger`, every file this publish creates is listed
/// there before it is created, so dawsu! knows it made the file.
pub(super) fn publish<'a>(
    staged: impl IntoIterator<Item = &'a StagedMix>,
    ledger: Option<&crate::pending::Ledger>,
    cancel: &dyn Fn() -> bool,
) -> Result<PublishedMixes<'a>, String> {
    let staged: Vec<&'a StagedMix> = staged.into_iter().collect();
    // One index holds one sound per file: a file staged twice in a plan must be the same
    // reused WAV, never two different sounds or two new writes.
    let mut files = HashMap::<String, &StagedMix>::new();
    for mix in staged.iter().filter(|mix| mix.index.is_some()) {
        let name = mix.path.to_string_lossy().to_lowercase();
        if let Some(earlier) = files.insert(name, mix)
            && (earlier.wav != mix.wav || !(earlier.reuse && mix.reuse))
        {
            return Err(format!("Sample index {} would hold two different sounds. Review again before applying.", mix.index.unwrap_or_default()));
        }
    }
    let mut indexed = staged.iter().filter(|mix| !mix.reuse && mix.index.is_some()).peekable();
    if let Some(first) = indexed.peek() {
        let root = first.path.parent().ok_or("Missing mapset folder")?;
        // The files being published are not taken by themselves.
        let reserved = occupied_indexes(root, &Pending::default())?;
        // An index this plan reuses may take a new file (a default copy the review writes back).
        let reused: BTreeSet<u32> = staged.iter().filter(|mix| mix.reuse).filter_map(|mix| mix.index).collect();
        if let Some(index) = indexed.filter_map(|mix| mix.index).find(|index| reserved.contains(index) && !reused.contains(index)) {
            return Err(format!("Sample index {index} is now used in this mapset. Review again before applying."));
        }
    }
    let mut direct = staged.iter().filter(|mix| !mix.reuse && mix.index.is_none()).peekable();
    if let Some(first) = direct.peek() {
        let root = first.path.parent().ok_or("Missing mapset folder")?;
        let reserved = reserved_mix_names(root, &[], &Pending::default())?;
        if let Some(collision) = direct.find(|mix| mix.path.file_name().is_some_and(|name| name_is_reserved(&name.to_string_lossy(), &reserved))) {
            return Err(format!("{} is now used in this mapset. Review again before applying.", collision.path.display()));
        }
    }
    let ledger = match ledger {
        Some(ledger) => {
            let entries: Vec<crate::pending::PendingSample> = staged
                .iter()
                .filter(|mix| !mix.reuse)
                .filter_map(|mix| Some(crate::pending::PendingSample { name: mix.path.file_name()?.to_str()?.to_owned(), sha256: mix.digest() }))
                .collect();
            let replaced = ledger.add(&entries)?;
            Some((ledger.clone(), entries.into_iter().map(|entry| entry.name).collect(), replaced))
        }
        None => None,
    };
    let mut publication = PublishedMixes { staged: staged.clone(), created: Vec::new(), ledger };
    for (index, mix) in staged.iter().enumerate() {
        if cancel() {
            return Err(publication.failed("Sample mix publishing cancelled".into()));
        }
        if mix.reuse {
            if !fs::read(&mix.path).is_ok_and(|bytes| bytes == mix.wav) {
                return Err(publication.failed(format!("{} changed since sample review", mix.path.display())));
            }
        } else {
            if let Err(error) = safe_write::create(&mix.path, &mix.wav) {
                return Err(publication.failed(error.to_string()));
            }
            publication.created.push(index);
        }
    }
    Ok(publication)
}

impl PublishedMixes<'_> {
    pub(super) fn keep(mut self) {
        self.created.clear();
        self.ledger = None;
    }

    pub(super) fn failed(mut self, error: String) -> String {
        let kept = self.rollback();
        if kept.is_empty() { error } else { format!("{error}. Sample files kept during rollback: {}", kept.join(", ")) }
    }

    fn rollback(&mut self) -> Vec<String> {
        let mut kept = Vec::new();
        // Files that stay because they couldn't be removed (a lock), unless confirmed changed:
        // their ledger entries stay, so a later cleanup tries again.
        let mut still_ours = Vec::new();
        for index in self.created.drain(..).rev() {
            let mix = &self.staged[index];
            let result = match fs::read(&mix.path) {
                Ok(bytes) if bytes == mix.wav => fs::remove_file(&mix.path),
                Err(error) => Err(error),
                Ok(_) => {
                    kept.push(mix.path.display().to_string());
                    continue;
                }
            };
            if let Err(error) = result
                && error.kind() != std::io::ErrorKind::NotFound
            {
                kept.push(mix.path.display().to_string());
                // Only a file confirmed changed leaves the ledger; one that can't be read stays listed.
                let changed = fs::read(&mix.path).is_ok_and(|bytes| bytes != mix.wav);
                if !changed && let Some(name) = mix.path.file_name() {
                    still_ours.push(name.to_string_lossy().into_owned());
                }
            }
        }
        // A file removed, never made, or changed by someone else leaves the ledger.
        if let Some((ledger, names, replaced)) = self.ledger.take() {
            let gone: Vec<String> = names.into_iter().filter(|name| !still_ours.iter().any(|ours| ours.eq_ignore_ascii_case(name))).collect();
            let _ = ledger.update(|entries| {
                entries.retain(|entry| !gone.iter().any(|name| name.eq_ignore_ascii_case(&entry.name)));
                entries.extend(replaced.into_iter().filter(|earlier| gone.iter().any(|name| name.eq_ignore_ascii_case(&earlier.name))));
            });
        }
        kept
    }
}

impl Drop for PublishedMixes<'_> {
    fn drop(&mut self) {
        self.rollback();
    }
}

pub(crate) fn reserved_mix_names(root: &Path, staged: &[StagedMix], pending: &Pending) -> Result<BTreeSet<String>, String> {
    let files = listing(root, pending)?;
    let (_, mut names) = crate::layers::reservations(root, &files)?;
    names.extend(pending.taken_names());

    // Directory entries also claim names, including case-only variants on case-sensitive systems.
    for entry in fs::read_dir(root).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        names.insert(entry.file_name().to_string_lossy().to_ascii_lowercase());
    }
    names.extend(staged.iter().filter_map(|mix| mix.path.file_name().map(|name| name.to_string_lossy().to_ascii_lowercase())));
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelled_publish_reports_a_sample_it_could_not_remove() {
        let scratch = dawsu_test_support::Scratch::new("mix-rollback-report");
        let first = scratch.path("first.wav");
        let second = scratch.path("second.wav");
        let staged = [
            StagedMix { path: first.clone(), wav: vec![1], reuse: false, index: None, notes: MixNotes::default(), default_copy: None },
            StagedMix { path: second.clone(), wav: vec![2], reuse: false, index: None, notes: MixNotes::default(), default_copy: None },
        ];
        let result = publish(&staged, None, &|| {
            if !first.exists() {
                return false;
            }
            fs::write(&first, b"externally edited").unwrap();
            true
        });
        let error = result.err().expect("publishing was cancelled");
        assert!(error.contains("cancelled"), "{error}");
        assert!(error.contains("first.wav"), "{error}");
        assert_eq!(fs::read(first).unwrap(), b"externally edited");
        assert!(!second.exists());
    }

    #[test]
    fn a_mix_never_takes_a_pending_only_index_or_name() {
        let scratch = dawsu_test_support::Scratch::new("mix-skips-pending");
        let root = scratch.path("mapset");
        fs::create_dir(&root).unwrap();
        fs::write(root.join("normal-hitnormal2.wav"), [0]).unwrap();
        let mut pending = Pending::for_mapset(&scratch.path("data"), &root);
        pending.add("soft-hitclap3.wav", &[1]).unwrap();
        // Another window's claim for the same mapset counts too.
        let mut other = Pending::for_mapset(&scratch.path("data"), &root);
        other.add("drum-hitfinish4.wav", &[2]).unwrap();
        let mut indexes = read_indexed_mixes(&root, &OsuFile::read(Vec::new()).file, &[], 2, &pending, BTreeMap::new()).unwrap();
        assert_eq!(indexes.reserve().unwrap(), 5);
        let names = reserved_mix_names(&root, &[], &pending).unwrap();
        assert!(names.contains("soft-hitclap3.wav") && names.contains("drum-hitfinish4.wav"));
        // Publishing checks the mapset alone, so a pending file never blocks its own write.
        assert!(!occupied_indexes(&root, &Pending::default()).unwrap().contains(&3));
    }

    #[test]
    fn a_rollback_keeps_the_ledger_entry_of_a_file_it_could_not_remove() {
        let scratch = dawsu_test_support::Scratch::new("mix-rollback-locked");
        let root = scratch.path("mapset");
        fs::create_dir(&root).unwrap();
        let ledger = Pending::for_mapset(&scratch.path("data"), &root).ledger().unwrap();
        let staged = [
            StagedMix { path: root.join("dawsu-mix-a-1.wav"), wav: vec![1], reuse: false, index: None, notes: MixNotes::default(), default_copy: None },
            StagedMix { path: root.join("dawsu-mix-b-1.wav"), wav: vec![2], reuse: false, index: None, notes: MixNotes::default(), default_copy: None },
        ];
        let publication = publish(&staged, Some(&ledger), &|| false).unwrap();
        // One file can't be removed: it stays, and so does its entry, so a cleanup can retry it.
        // Windows: another program holds it open without sharing deletion. Unix: the file can't be
        // read, so the rollback can't confirm it is still ours (a read-only folder would keep both).
        let locked = &staged[0].path;
        #[cfg(windows)]
        let holder = {
            use std::os::windows::fs::OpenOptionsExt;
            fs::OpenOptions::new().read(true).share_mode(1).open(locked).unwrap()
        };
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(locked, fs::Permissions::from_mode(0o000)).unwrap();
        }
        drop(publication);
        #[cfg(windows)]
        drop(holder);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(locked, fs::Permissions::from_mode(0o644)).unwrap();
        }
        assert!(locked.exists(), "locked stays");
        assert!(!staged[1].path.exists(), "the other goes");
        let names: Vec<_> = ledger.entries().unwrap().into_iter().map(|entry| entry.name).collect();
        assert_eq!(names, ["dawsu-mix-a-1.wav"]);
    }

    #[test]
    fn a_rollback_keeps_an_entry_the_ledger_had_before_the_publish() {
        let scratch = dawsu_test_support::Scratch::new("mix-rollback-earlier-entry");
        let root = scratch.path("mapset");
        fs::create_dir(&root).unwrap();
        let ledger = Pending::for_mapset(&scratch.path("data"), &root).ledger().unwrap();
        // The ledger already lists c.wav from an earlier write; this publish lists it again and
        // then fails on its second file.
        ledger.add(&[crate::pending::PendingSample { name: "c.wav".into(), sha256: sha256_hex(&[7]) }]).unwrap();
        let staged = [
            StagedMix { path: root.join("c.wav"), wav: vec![3], reuse: false, index: None, notes: MixNotes::default(), default_copy: None },
            StagedMix { path: root.join("c.wav"), wav: vec![3], reuse: false, index: None, notes: MixNotes::default(), default_copy: None },
        ];
        assert!(publish(&staged, Some(&ledger), &|| false).is_err());
        let entries: Vec<_> = ledger.entries().unwrap().into_iter().map(|entry| (entry.name, entry.sha256)).collect();
        assert_eq!(entries, [("c.wav".to_string(), sha256_hex(&[7]))], "the earlier entry is back as it was");
        assert!(!root.join("c.wav").exists());
    }

    #[test]
    fn publish_refuses_one_index_file_for_two_sounds() {
        let scratch = dawsu_test_support::Scratch::new("mix-index-twice");
        let path = scratch.path("normal-hitnormal2.wav");
        let mix =
            |wav: u8, reuse: bool| StagedMix { path: path.clone(), wav: vec![wav], reuse, index: Some(2), notes: MixNotes::default(), default_copy: None };
        for staged in [[mix(1, false), mix(2, false)], [mix(1, false), mix(1, false)]] {
            let error = publish(&staged, None, &|| false).err().expect("refused");
            assert!(error.contains("Sample index 2 would hold two different sounds"), "{error}");
            assert!(!path.exists(), "nothing is written");
        }
    }

    #[test]
    fn staged_mix_preview_uses_the_same_pcm_without_opening_its_output_path() {
        let clip = AudioClip { samples: vec![0.25], channels: 1, sample_rate: dawsu_export::mixdown::MIX_SAMPLE_RATE };
        let wav =
            dawsu_export::mixdown::render(vec![ScheduledSound { at_ms: 0.0, end_ms: None, clip: std::sync::Arc::new(clip), gain: 0.5, strip_id: 0 }], &|| {
                false
            })
            .unwrap();
        let staged = StagedMix { path: PathBuf::new(), wav, reuse: false, index: None, notes: MixNotes::default(), default_copy: None };
        let preview = staged.clip();
        assert_eq!(preview.samples, [0.125, 0.125]);
        assert_eq!(preview.channels, dawsu_export::mixdown::MIX_CHANNELS);
        assert_eq!(preview.sample_rate, dawsu_export::mixdown::MIX_SAMPLE_RATE);
    }

    /// Export with pair samples for one circle at 1000 ms holding `layers`, in a folder with `files`.
    fn pair_export(
        scratch: &dawsu_test_support::Scratch,
        files: &[(&str, Vec<u8>)],
        layers: &[(SampleIdentity, i32)],
        previous: &[String],
    ) -> (OsuFile, Vec<StagedMix>) {
        let map = scratch.path("Artist - Song (Mapper) [Hard].osu");
        fs::write(&map, b"osu file format v14\n[General]\nMode:0\n[Metadata]\nVersion:Hard\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,1:0:0:50:\n").unwrap();
        for (name, wav) in files {
            fs::write(scratch.path(name), wav).unwrap();
        }
        let mut document = crate::Document::read(&map).unwrap();
        document.composer.apply("Hits", |h| h.set_moment_state(MomentId(0), 50, layers.iter().cloned()));
        let hits = document.composer.hitsounds();
        let dawsu_hitsounding::generate::GenerateOutcome::Planned { file, problems, .. } =
            dawsu_hitsounding::generate::generate(hits, &document.file, "source.osu", &[], &|| false, &mut |_, _| {})
        else {
            panic!("Generate planned nothing");
        };
        let settings = ExportSettings { pair_samples: true, ..ExportSettings::default() };
        let (file, mixes) = stage_in_file(
            hits,
            file,
            &problems,
            map.parent().unwrap(),
            Path::new(""),
            &[],
            Placement::OnObjects,
            &[],
            Some(&settings),
            previous,
            2,
            MixFormat::Wav16,
            &Pending::default(),
            &|| false,
        )
        .unwrap();
        (file, mixes.staged)
    }

    /// Copy's mixes (no export settings): Save's per-role rule (Yoge 2026-11-20) holds for Export
    /// too, so osu!'s editor still shows the circle's Finish.
    #[test]
    #[allow(clippy::disallowed_methods)]
    fn copy_mixes_a_hitnormal_and_a_finish_per_role_and_keeps_the_finish_flag() {
        let scratch = dawsu_test_support::Scratch::new("copy-mix-per-role");
        let map = scratch.path("Artist - Song (Mapper) [Hard].osu");
        fs::write(
            &map,
            b"osu file format v14\n[General]\nMode:0\n[Metadata]\nVersion:Hard\n[TimingPoints]\n0,500,4,2,0,75,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n",
        )
        .unwrap();
        fs::write(scratch.path("soft-hitnormal3.wav"), tiny_wav(4096)).unwrap();
        fs::write(scratch.path("normal-hitfinish3.wav"), tiny_wav(8192)).unwrap();
        let normal = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(3) };
        let finish = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Finish), index: CustomIndex::new(3) };
        let mut document = crate::Document::read(&map).unwrap();
        document.composer.apply("Hits", |h| h.set_moment_state(MomentId(0), 75, [(normal, 75), (finish, 41)]));
        let hits = document.composer.hitsounds();
        let Compiled::Done { file, problems } = compile(&document.file, hits, Placement::GreenLines, &|| false, &mut |_, _| {}) else {
            panic!("cancelled");
        };
        assert!(matches!(problems.as_slice(), [SaveProblem { kind: ProblemKind::NeedsSampleMix(_), .. }]), "{problems:?}");
        let expected = fs::read(&map).unwrap();
        let (file, mixes) = stage_in_file_with_options(
            hits,
            file,
            &problems,
            map.parent().unwrap(),
            Path::new(""),
            &expected,
            Placement::GreenLines,
            &[],
            None,
            &[],
            100,
            MixFormat::Wav16,
            &Pending::default(),
            false,
            crate::export_manifest::SingleSampleFormat::default(),
            &BTreeMap::new(),
            None,
            &|| false,
        )
        .unwrap();
        let mut names = staged_names(&mixes.staged);
        names.sort();
        assert_eq!(names, ["normal-hitfinish100.wav", "soft-hitnormal100.wav"], "one file per role, not one fused file");
        let circle = String::from_utf8(file.to_bytes()).unwrap().lines().last().unwrap().to_string();
        let fields: Vec<&str> = circle.split(',').collect();
        assert_eq!(fields[4].parse::<i32>().unwrap() & 4, 4, "the Finish flag stays: {circle}");
        let sample: Vec<&str> = fields[5].split(':').collect();
        // The edited hitnormal writes Soft explicitly. Its additions are Normal.
        assert_eq!((sample[0], sample[1], sample[2]), ("2", "1", "100"), "{circle}");
        assert!(!circle.contains(PREFIX), "{circle}");
    }

    fn tiny_wav(frame: i16) -> Vec<u8> {
        let mut wav = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0".to_vec();
        wav.extend(frame.to_le_bytes());
        wav
    }

    fn clap(set: SampleSet, index: u32) -> SampleIdentity {
        SampleIdentity::Standard { set, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(index) }
    }

    fn staged_names(staged: &[StagedMix]) -> Vec<String> {
        staged.iter().map(|mix| mix.path.file_name().unwrap().to_string_lossy().into_owned()).collect()
    }

    /// Yoge 2026-11-20: with no hitnormal in the moment, Export writes no hitnormal file and the
    /// player's skin plays its own, as Save does.
    #[test]
    #[allow(clippy::disallowed_methods)]
    fn pair_samples_export_of_a_clap_only_moment_writes_only_its_clap() {
        let scratch = dawsu_test_support::Scratch::new("pair-clap-only");
        let claps = [(clap(SampleSet::Soft, 3), 50), (clap(SampleSet::Drum, 4), 40)];
        let (file, staged) = pair_export(&scratch, &[("soft-hitclap3.wav", tiny_wav(4096)), ("drum-hitclap4.wav", tiny_wav(8192))], &claps, &[]);
        let names = staged_names(&staged);
        assert_eq!(names.len(), 1, "{names:?}");
        assert!(names[0].ends_with("-hitclap2.wav"), "{names:?}");
        assert_eq!(file.hit_objects()[0].hit_sample().unwrap().index, 2);
        let hitnormal_at_2 = dawsu_osu_format::list_folder(&scratch.path("")).unwrap().iter().any(|name| name.ends_with("-hitnormal2.wav"));
        assert!(!hitnormal_at_2);
        // The skin's hitnormal plays in the circle's own normal set, as Save keeps it.
        let objects = file.hit_objects();
        let sample = objects[0].hit_sample().unwrap();
        assert!(matches!(sample.normal_set, 0 | 1), "{sample:?}");
    }

    /// A reusable index that has any set's hitnormal file is skipped, or osu! would play that file.
    #[test]
    fn pair_samples_export_skips_an_index_with_a_hitnormal_file() {
        let claps = [(clap(SampleSet::Soft, 3), 50), (clap(SampleSet::Drum, 4), 40)];
        let inputs = [("soft-hitclap3.wav", tiny_wav(4096)), ("drum-hitclap4.wav", tiny_wav(8192))];
        let first = dawsu_test_support::Scratch::new("pair-clap-render");
        let (_, staged) = pair_export(&first, &inputs, &claps, &[]);
        let earlier = staged_names(&staged)[0].clone();
        let mut files = inputs.to_vec();
        files.push((earlier.as_str(), staged[0].wav.clone()));
        let previous = [earlier.clone()];

        let reused = dawsu_test_support::Scratch::new("pair-clap-reuse");
        let (file, staged) = pair_export(&reused, &files, &claps, &previous);
        assert_eq!(file.hit_objects()[0].hit_sample().unwrap().index, 2, "the earlier clap is reused");
        assert!(staged[0].reuse);

        files.push(("soft-hitnormal2.wav", tiny_wav(1024)));
        let blocked = dawsu_test_support::Scratch::new("pair-clap-hitnormal");
        let (file, staged) = pair_export(&blocked, &files, &claps, &previous);
        assert_eq!(file.hit_objects()[0].hit_sample().unwrap().index, 5);
        assert_eq!(staged_names(&staged).len(), 1);
        assert!(!staged[0].reuse);
    }

    /// P3-03 C1: Copy's refusal rule (`can_render`) and the integrity check's blocking rule
    /// (`problem_is_mixable`) are one rule, pinned here as a literal table.
    #[test]
    fn can_render_and_problem_is_mixable_agree() {
        let file = OsuFile::read(b"osu file format v14\r\n\r\n[General]\r\nSampleSet: Normal\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[TimingPoints]\r\n0,500,4,2,1,60,1,0\r\n\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n100,100,2000,2,0,L|300:100,1,200\r\n256,192,3000,12,0,3500,0:0:0:0:\r\n".to_vec()).file;
        let Decompiled::Done(hits) = decompile(&file, &[], &|| false, &mut |_, _| {}) else {
            panic!("decompile failed");
        };
        let place = |want: fn(&Place) -> bool| hits.moments().iter().map(|m| m.place()).find(want).unwrap();
        let circle = place(|p| matches!(p, Place::Circle(_)));
        let node = place(|p| matches!(p, Place::SliderNode { .. }));
        let spinner = place(|p| matches!(p, Place::SpinnerEnd(_)));
        let mix = ProblemKind::NeedsSampleMix(vec![(clap(SampleSet::Soft, 1), 50)]);
        // (place, kind, placement, mixable)
        let table = [
            (circle, mix.clone(), Placement::GreenLines, true),
            (circle, mix.clone(), Placement::OnObjects, true),
            (spinner, mix.clone(), Placement::GreenLines, true),
            (spinner, mix.clone(), Placement::OnObjects, true),
            (node, mix.clone(), Placement::GreenLines, true),
            (node, mix.clone(), Placement::OnObjects, false),
            (Place::NoObject, mix.clone(), Placement::GreenLines, false),
            (circle, ProblemKind::NeedsSampleMix(Vec::new()), Placement::GreenLines, false),
            (circle, ProblemKind::LookupWindowTaken, Placement::GreenLines, false),
            (node, ProblemKind::BodyVolumeNeedsHead, Placement::GreenLines, false),
            (circle, ProblemKind::NeedsGreenLine, Placement::OnObjects, false),
            (circle, ProblemKind::LineRefused, Placement::GreenLines, false),
            (circle, ProblemKind::NoObject, Placement::GreenLines, false),
            (circle, ProblemKind::SliderSoundOnHit(clap(SampleSet::Soft, 1)), Placement::GreenLines, false),
        ];
        for (place, kind, placement, mixable) in table {
            let problem = SaveProblem { time: dawsu_foundation::SongTime::from_ms(1000.0), place, kind };
            assert_eq!(can_render(&problem, placement), mixable, "can_render {problem:?} {placement:?}");
            assert_eq!(dawsu_hitsounding::compile::problem_is_mixable(&problem, placement), mixable, "problem_is_mixable {problem:?} {placement:?}");
        }
    }
}

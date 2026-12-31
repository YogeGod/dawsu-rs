//! Render the compiler's one-shot mix plans and stage their files until Apply or Save.

pub(crate) mod keep;
mod publish;
mod shortened;
mod silent;
mod stage;
mod timed;

use crate::export_settings;
use crate::pending::Pending;
use dawsu_audio::AudioClip;
use dawsu_export::mix_index::{IndexedMixes, has_contents, reserve_name};
use dawsu_export::mixdown::{RenderedMix, decode_staged_clip, render_tick_sample as export_render_tick_sample};
use dawsu_export::rc_master::MixNotes;
use dawsu_foundation::{Hitsound, SampleIdentity, SampleSet, Sound, digest::sha256_hex};
use dawsu_hitsounding::{Hitsounds, Lane, MomentId, Placement, SaveProblem};
use dawsu_osu_format::{FolderIndex, OsuFile};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Only rendering workers read the kept bytes here. A layer that is used exclusively in a
/// mix is absent from the list of files the resulting .osu plays directly.
fn sample_path(lane: &Lane, root: &Path, pending: &Pending, defaults: &Path, listing: &[String]) -> Result<PathBuf, String> {
    if let dawsu_hitsounding::LaneSource::File(name) = &lane.source
        && let Some(file) = pending.get(name)
    {
        file.kept_bytes()?;
        return Ok(file.path.clone());
    }
    crate::sample_path(lane, root, pending, defaults, listing)
}

#[cfg(test)]
use crate::ExportSettings;
#[cfg(test)]
use dawsu_audio::ScheduledSound;
#[cfg(test)]
use dawsu_foundation::CustomIndex;
#[cfg(test)]
use dawsu_hitsounding::{Compiled, Decompiled, Place, ProblemKind, compile, decompile};

pub use dawsu_export::MixFormat;
pub(crate) use dawsu_export::mix_index::{mix_place, name_is_reserved, replace_moment_with_volume};
pub(crate) use dawsu_export::mixdown::MIX_PREFIX as PREFIX;
pub(crate) use publish::{check_for_archive, occupied_indexes, publish, reserve_folder_names, reserved_mix_names};
pub(crate) use silent::{Rule, Silence, needs_only_blank, numbered_hitnormals};
#[cfg(test)]
pub(crate) use stage::stage_in_file;
pub(crate) use stage::{Compiling, StageFailure, stage_in_file_with_options};

pub(crate) fn can_render(problem: &SaveProblem, placement: Placement) -> bool {
    dawsu_hitsounding::compile::problem_is_mixable(problem, placement)
}

pub(super) fn read_indexed_mixes(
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
pub(super) fn circle_indexes(expected: &OsuFile) -> BTreeSet<u32> {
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
    pub(crate) staged: Vec<StagedMix>,
    pub(crate) combinations: Vec<export_settings::ExportCombination>,
    pub(crate) index_schema: BTreeMap<String, u32>,
    /// What the difficulty plays with the mixes in, for the check after the write.
    pub(crate) verified_hits: Option<Hitsounds>,
    /// The mapset's files with the mixes.
    listing: Vec<String>,
    /// HS circles that previously played a cut. Keep the same role gain when restoring the full tail.
    pub(crate) previous_cuts: BTreeMap<dawsu_osu_format::LineId, BTreeSet<SampleIdentity>>,
}

#[derive(Clone)]
pub(crate) struct StagedMix {
    pub(crate) path: PathBuf,
    pub(crate) wav: Vec<u8>,
    pub(super) reuse: bool,
    pub(crate) overwrite_digest: Option<String>,
    pub(crate) index: Option<u32>,
    /// What mastering did to the file, or could not fix (`rc_master`), for the warning lines.
    notes: MixNotes,
    /// Set when the file holds only one default sound (`default_copies`): Export asks before writing it.
    pub(crate) default_copy: Option<crate::default_copies::Mark>,
}

/// Checks new blank hitnormals against the mapset as it is on disk now.
pub(crate) fn check_blanks(root: &Path, blanks: &[StagedMix]) -> Result<(), String> {
    silent::check_shared(root, &blanks.iter().collect::<Vec<_>>())
}

impl StagedMix {
    pub(crate) fn is_reused(&self) -> bool {
        self.reuse
    }

    /// Whether this is the blank that silences a hitnormal. Other difficulties may use its index.
    pub(crate) fn is_blank_hitnormal(&self) -> bool {
        let lane = self.path.file_name().and_then(|name| name.to_str()).and_then(dawsu_hitsounding::rules::read_sample_file_name);
        crate::sample_checks::is_blank_wav(&self.wav) && matches!(lane, Some(SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Normal), .. }))
    }

    pub(crate) fn digest(&self) -> String {
        sha256_hex(&self.wav)
    }

    pub(crate) fn wav_bytes(&self) -> &[u8] {
        &self.wav
    }

    pub(crate) fn notes(&self) -> &MixNotes {
        &self.notes
    }

    pub(crate) fn new_generated_ext<'a>(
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
        let mix = Self { path: root.join(&name), wav, reuse: reusable.is_some(), overwrite_digest: None, index: None, notes, default_copy: None };
        Ok((name, mix))
    }

    /// The name an earlier write gave these bytes, among the names the map refers to, when the file
    /// still holds them.
    pub(crate) fn on_disk<'a>(root: &Path, wav: &[u8], ext: &str, mut existing: impl Iterator<Item = &'a String>) -> Option<&'a String> {
        let (stem, suffix) = (format!("{PREFIX}{}-", sha256_hex(wav)), format!(".{ext}"));
        existing.find(|name| name.starts_with(&stem) && name.ends_with(&suffix) && has_contents(root, name, wav))
    }

    /// Stages a pre-built indexed sample (such as a 44-byte silent hitnormal or `slidertick` file).
    pub(crate) fn indexed_bytes(root: &Path, name: &str, index: u32, bytes: Vec<u8>) -> Self {
        let path = root.join(name);
        let reuse = fs::read(&path).is_ok_and(|on_disk| on_disk == bytes);
        Self { path, wav: bytes, reuse, overwrite_digest: None, index: Some(index), notes: MixNotes::default(), default_copy: None }
    }

    /// A pending file a Save writes as it is, checked by its name when published. With
    /// `overwrite = true`, allows an intentional in-place replacement of an existing mapset slot
    /// file (e.g. assigning a sample to a drum lane).
    /// A replacement is authorized against the file it was made to replace,
    /// also after a restart. Neither Save nor a target copy may adopt a newer file.
    pub(crate) fn checked_pending(root: &Path, pending: &Pending, name: &str, bytes: Vec<u8>, overwrite: bool) -> Result<Self, String> {
        let mix = Self::pending_with_overwrite(root, name, bytes, overwrite);
        if !mix.is_reused()
            && let Some(before) = pending.get(name).and_then(|file| file.recovered_before.as_ref())
            && &mix.overwrite_digest != before
        {
            return Err(format!("{name} changed since autosave or since you replaced it here. Kept the newer file."));
        }
        Ok(mix)
    }

    pub(crate) fn pending_with_overwrite(root: &Path, name: &str, bytes: Vec<u8>, overwrite: bool) -> Self {
        let path = root.join(name);
        let previous = fs::read(&path).ok();
        let reuse = previous.as_ref() == Some(&bytes);
        let overwrite_digest = previous.filter(|_| overwrite).map(|data| sha256_hex(&data));
        Self { path, wav: bytes, reuse, overwrite_digest, index: None, notes: MixNotes::default(), default_copy: None }
    }

    pub(crate) fn clip(&self) -> AudioClip {
        decode_staged_clip(&self.path, &self.wav)
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn passthrough_single_layer(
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
pub(crate) fn render_tick_sample(
    source: &Hitsounds,
    layers: &[(SampleIdentity, i32)],
    root: &Path,
    pending: &Pending,
    defaults: &Path,
    format: MixFormat,
    auto_fix: bool,
    single_format: crate::export_manifest::SingleSampleFormat,
    cancel: &dyn Fn() -> bool,
    original: (&[(SampleIdentity, i32)], i32),
) -> Result<(String, Vec<u8>), String> {
    let defaults_list = crate::pending::sample_folder(defaults);
    let resolve = |lane: &Lane| sample_path(lane, root, pending, defaults, &defaults_list);
    if shortened::contains(source, pending, original.0) {
        let gain = f64::from(original.1.clamp(8, 100)) / 100.;
        let wave = shortened::layers(source, None, original.0, gain, &resolve, &mut HashMap::new(), cancel)?;
        return Ok((wave.extension.to_owned(), wave.bytes));
    }
    let passthrough = || passthrough_single_layer(source, None, layers, root, pending, defaults, &defaults_list, single_format);
    export_render_tick_sample(source, layers, &resolve, &passthrough, format, auto_fix, cancel)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn stage_timed_copy_with_options(
    snapshot: &crate::output::Source,
    file: &mut OsuFile,
    path: &Path,
    defaults: &Path,
    placements: &[dawsu_hitsounding::copy::SliderCopyPlacement],
    range: Option<dawsu_hitsounding::copy::range::Section>,
    staged: &mut Vec<StagedMix>,
    details: &mut Vec<String>,
    originals: &BTreeMap<SampleIdentity, SampleIdentity>,
    inputs: &mut Vec<(PathBuf, String)>,
    format: MixFormat,
    auto_fix: bool,
    single_format: crate::export_manifest::SingleSampleFormat,
    cancel: &dyn Fn() -> bool,
) -> Result<(), String> {
    let (source, pending) = (&snapshot.hits, &snapshot.pending);
    if placements.is_empty() {
        return Ok(());
    }
    let root = path.parent().ok_or("Missing mapset folder")?;
    let defaults_list = crate::pending::sample_folder(defaults);
    let mut names = reserved_mix_names(root, staged, pending)?;
    // Another section may already use the same rendered sound. Keep those
    // events out of the replacement checks and share only byte-identical audio.
    let (events, outside): (Vec<_>, Vec<_>) =
        file.storyboard_samples().into_iter().partition(|event| range.is_none_or(|r| dawsu_hitsounding::copy::range::in_range(r, event.time)));
    let outside = outside.iter().map(|event| event.path.as_str()).collect::<BTreeSet<_>>();
    let mut checked = BTreeMap::new();
    let mut jobs = Vec::new();
    for placement in placements {
        if cancel() {
            return Err("Copy cancelled during timed sample review.".into());
        }
        let scope = timed::Scope::new(snapshot, path, placement, originals)?;
        let prior = scope.previous(file, &events, root, &mut checked)?;
        jobs.push((placement, scope, prior));
    }
    let claimed = jobs.iter().filter_map(|(_, _, old)| old.as_ref().map(|p| p.event.time.to_bits())).collect();
    for (_, scope, prior) in &jobs {
        if prior.is_none() {
            scope.check_missing(&events, &claimed)?;
        }
    }
    inputs.extend(checked.iter().map(|(name, digest)| (root.join(name), digest.clone())));
    let mut clips = HashMap::new();
    let mut rendered = BTreeMap::new();
    let mut planned = BTreeSet::new();
    for (placement, scope, prior) in jobs {
        if cancel() {
            return Err("Copy cancelled during timed sample review.".into());
        }
        let layers = placement.layers.as_slice();
        let volume = placement.volume;
        let exact = layers.iter().any(|(lane, _)| originals.contains_key(lane) || dawsu_hitsounding::listen::gain(lane, 100) != 1.0) || volume < 8;
        let key = (layers, volume, exact);
        let name = if let Some(name) = rendered.get(&key) {
            String::clone(name)
        } else {
            let resolve = |lane: &Lane| sample_path(lane, root, pending, defaults, &defaults_list);
            let (ext, bytes, notes) = if exact {
                // Combined layers already carry their own hit gains. A preserved
                // 5% target scales that mix as a whole. Uniform layers instead
                // need the object's floor and role rounding exactly once.
                let adjusted;
                let (layers, out_gain) = if volume != 100 && layers.iter().all(|(_, v)| *v == 100) {
                    adjusted = layers.iter().map(|(lane, _)| (lane.clone(), volume)).collect::<Vec<_>>();
                    (adjusted.as_slice(), f64::from(volume) / 100.)
                } else {
                    (layers, 1.)
                };
                let mixed = shortened::layers(source, None, layers, out_gain, &resolve, &mut clips, cancel)?;
                (mixed.extension.to_owned(), mixed.bytes, mixed.notes)
            } else if !auto_fix
                && let Some((ext, bytes)) = passthrough_single_layer(source, None, layers, root, pending, defaults, &defaults_list, single_format)
            {
                (ext, bytes, MixNotes::default())
            } else {
                let on_disk =
                    |mixed: &RenderedMix| prior.as_ref().is_some_and(|old| !old.event.path.contains("-cut-") && old.digest == sha256_hex(&mixed.bytes));
                let mixed = keep::layers(source, None, layers, &resolve, &mut clips, format, None, auto_fix, cancel, on_disk)?;
                (mixed.extension.to_string(), mixed.bytes, mixed.notes)
            };
            let hash = sha256_hex(&bytes);
            let (name, reuse) = scope.allocate(&hash, &ext, exact, &mut names, &checked, |name| outside.contains(name) && has_contents(root, name, &bytes))?;
            if planned.insert(name.clone()) {
                staged.push(StagedMix { path: root.join(&name), wav: bytes, reuse, overwrite_digest: None, index: None, notes, default_copy: None });
                checked.insert(name.clone(), hash);
            }
            rendered.insert(key, name.clone());
            name
        };
        let time = placement.time.ms();
        let role = match placement.role {
            dawsu_foundation::SliderSound::Tick => "tick",
            dawsu_foundation::SliderSound::Slide => "slide",
            _ => return Err("Unsupported timed slider sound.".into()),
        };
        if prior.as_ref().is_none_or(|old| old.event.path != name) {
            if let Some(old) = prior {
                file.remove_storyboard_sample(old.event.line).map_err(|_| "A timed slider copy changed during review.")?;
            }
            file.insert_storyboard_sample(&format!("Sample,{time},0,\"{name}\",{volume}"));
        }
        details.push(format!("{} · {time} ms · {role} · timed storyboard sample {name}", path.file_name().unwrap_or_default().to_string_lossy()));
    }
    Ok(())
}

/// Sounds and, without a hitnormal among them, its set and whether it is silent.
pub(super) type RoleLayerKey<'l> = (&'l [(SampleIdentity, i32)], Option<(SampleSet, bool)>, bool);

/// What per-role merging remembers across one difficulty's moments: identical layers share one index.
#[derive(Default)]
pub(super) struct RoleMerges<'l> {
    /// Which hits without a hitnormal get a blank one.
    silence: Silence<'l>,
    /// The hitnormals that the hits mixed so far play: no blank may take their name.
    heard: BTreeSet<SampleIdentity>,
    blanks: Option<silent::Blanks>,
    /// Which hitnormals of the target are blank files.
    blank_normals: HashMap<SampleIdentity, bool>,
    pub(super) by_layers: HashMap<RoleLayerKey<'l>, (u32, i32)>,
    pub(super) clips: HashMap<SampleIdentity, Arc<AudioClip>>,
    pub(super) sections: Option<HashMap<dawsu_osu_format::LineId, Option<String>>>,
    /// Where Copy and Generate find an earlier write's files that mastering would now re-make.
    pub(super) earlier_at: BTreeSet<u32>,
    /// A target circle can keep a complete set of identical files from an earlier Export.
    pub(super) exported: BTreeSet<&'l str>,
    /// Files earlier targets of the same write staged (Copy and Export into several difficulties).
    pub(super) already_staged: &'l [StagedMix],
}

pub(super) struct Assets<'a> {
    pub(super) source: &'a Hitsounds,
    pub(super) root: &'a Path,
    pub(super) pending: &'a Pending,
    pub(super) defaults: &'a Path,
    pub(super) defaults_list: Vec<String>,
    pub(super) folder_files: &'a [String],
    pub(super) folder_index: FolderIndex<'a>,
}

pub(super) fn replace_moment(target: &mut Hitsounds, moment: MomentId, samples: impl IntoIterator<Item = SampleIdentity>) {
    replace_moment_with_volume(target, moment, samples, 100);
}

#[cfg(test)]
#[path = "../../../../tests/crates/dawsu-application/unit/mixes/mod.rs"]
mod tests;

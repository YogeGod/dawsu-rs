//! Default sound copies: sample files Export would write into the mapset that hold only osu!'s
//! default sounds (one, or a mix of them), each at the hit's own volume. A sample mix is merged per
//! role at one shared custom index (`compile::merge_roles`), so a hit with a custom hitnormal at
//! index 3 and a default soft clap gives the copy `soft-hitclap3.wav`. Export writes a copy only
//! when the mapper chose "Write the copy" in the review; the default is "Leave it out".
//!
//! **Leave it out (the fallback rule).** The file is not written and nothing else changes: the
//! hits keep their custom index, so every `.osu` and every other file stays byte-identical. osu!
//! finds no file for that sound at that index and plays the player's skin sound for the file's
//! slot (its sample set and hitsound), as for any missing custom sample (lazer 131fe72:
//! LegacyBeatmapSkin.cs:22, LegacySkin.cs:621-624). When the slot is the default sound itself, the
//! player hears the same sound; when the slot is another set (a drum finish in a `soft-hitfinish`
//! slot, as the set most additions use), the player hears the skin's sound of the slot instead.
//! An unnumbered `soft-hitclap.wav` in the mapset does not stand in: the beatmap skin's lookup
//! keeps only bank names with the index suffix, plus the bare hitsound name (`hitclap`)
//! (`lazer::samples::legacy_lookup_names`).
//!
//! The mapper's choices are kept by file name across preview reruns (`Choices`) until the map
//! Export clears its preview (`Slot::clear`: another map opens, a save lands or Export closes).

pub(crate) mod review;

use crate::mixes::StagedMix;
use crate::output::WritePlan;
use crate::{Application, OutputProblem};
use dawsu_foundation::{Hitsound, SampleIdentity, SampleSet, Sound};
use dawsu_hitsounding::compile::{MixReason, mix_reason};
use dawsu_hitsounding::{Decompiled, Hitsounds, LaneSource, decompile};
use std::collections::BTreeSet;
use std::path::Path;

/// The mapper's default-copy choices for the Export session.
#[derive(Default)]
pub(crate) struct Choices {
    /// File names chosen Write the copy; carried over to each new preview that offers them.
    pub(crate) write: BTreeSet<String>,
}

impl Application {
    /// Chooses Write the copy (`write`) or Leave it out for one default copy of the current
    /// preview, by file name, or for all of them (`None`). Export writes only the chosen ones.
    pub fn choose_default_copy(&mut self, file_name: Option<&str>, write: bool) {
        let Some(preview) = self.save_export.export.preview.as_mut() else { return };
        let names: Vec<String> =
            preview.default_copies.iter().map(|copy| copy.file_name.clone()).filter(|name| file_name.is_none_or(|chosen| chosen == name)).collect();
        for name in names {
            for set in [&mut preview.write_copies, &mut self.save_export.export.copies.write] {
                if write {
                    set.insert(name.clone())
                } else {
                    set.remove(&name)
                };
            }
        }
        self.bump_view_revision();
    }
}

/// The earlier choices (`chosen`) that apply to a new preview's `copies`.
pub(crate) fn carried_over(chosen: &BTreeSet<String>, copies: &[DefaultCopy]) -> BTreeSet<String> {
    copies.iter().map(|copy| &copy.file_name).filter(|name| chosen.contains(*name)).cloned().collect()
}

/// What makes a staged file a default copy: the default sound in it, and why the hit needs a mix.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Mark {
    /// The default sounds in the file, as the skin plays them: one, or more for a mix of default
    /// sounds only.
    pub(crate) sounds: Vec<SampleIdentity>,
    pub(crate) reason: Option<MixReason>,
    pub(crate) kind: Kind,
}

/// What plays a default copy.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Kind {
    /// A hit: a role file at a custom index, or a whole-hit file under a file name (a sample mix,
    /// or one sound passed through as it is).
    Hit,
    /// A slider tick Export renders (`normal-slidertickN`, Slider ticks: Render).
    Tick,
}

/// One default copy for the Export review.
#[derive(Clone, Debug, PartialEq)]
pub struct DefaultCopy {
    /// The file name Export would write, such as `soft-hitclap3.wav`.
    pub file_name: String,
    /// The default sound in the file, in mapper words, such as "soft clap" (or "soft clap and
    /// drum clap" for a mix of default sounds).
    pub sound: String,
    /// Why osu! cannot play the hit without the file, in mapper words.
    pub reason: String,
    /// What the player hears at these hits when the copy is left out.
    pub left_out: String,
    /// Each hit that plays the file: difficulty name (`Version`) and time in ms, earliest first.
    pub moments: Vec<(String, f64)>,
}

/// Marks the role files just staged (`staged`, in the order of `files`, each file's sounds) that
/// hold only default sounds at the hit's `volume`. `lanes` are where the sounds' lanes are looked
/// up (source, then target); `moment` is the hit's whole mix plan, for the reason.
pub(crate) fn mark<'a>(
    staged: &mut [StagedMix],
    files: impl IntoIterator<Item = &'a [(SampleIdentity, i32)]>,
    volume: i32,
    lanes: [&Hitsounds; 2],
    moment: &[(SampleIdentity, i32)],
) {
    for (mix, layers) in staged.iter_mut().zip(files) {
        if let Some(sounds) = copied_sounds(layers, volume, lanes) {
            mix.default_copy = Some(Mark { sounds, reason: mix_reason(moment), kind: Kind::Hit });
        }
    }
}

/// `mix` marked as a default copy when its `layers` (the file's whole contents, each at its
/// volume) are default sounds only at full volume: a whole-hit file (`Kind::Hit`, a mix or one
/// sound passed through) or a rendered slider tick. Whole-hit files rendered with Auto-fix (which
/// trims and fixes the sound) or with the synthetic silent hitnormal are not passed here: their
/// bytes are not the default sounds (mixes.rs, `prepare_with_options`).
pub(crate) fn marked(mut mix: StagedMix, layers: &[(SampleIdentity, i32)], lanes: [&Hitsounds; 2], kind: Kind) -> StagedMix {
    if let Some(sounds) = copied_sounds(layers, 100, lanes) {
        mix.default_copy = Some(Mark { sounds, reason: mix_reason(layers), kind });
    }
    mix
}

/// Marks the slider tick file Export's tick render just pushed (the last of `mixes`), whose
/// `layers` are the source sounds at the tick, each relative to the tick's green-line volume.
pub(crate) fn mark_tick(mixes: &mut Vec<StagedMix>, layers: &[(SampleIdentity, i32)], source: &Hitsounds) {
    if let Some(tick) = mixes.pop() {
        mixes.push(marked(tick, layers, [source; 2], Kind::Tick));
    }
}

/// The default sounds a file holding `layers` copies, as the skin plays them: every sound's lane
/// is the skin's (a standard sound, or a file-name sample whose file is not in the mapset, which
/// plays the skin's normal hitnormal: `Lane::plays_as`) at the hit's `volume`. A file with a
/// custom sample, a file-name sample in the mapset or a sound at another volume is a new sound.
/// Such a file may be missing on disk when its index is reused (left out before).
fn copied_sounds(layers: &[(SampleIdentity, i32)], volume: i32, lanes: [&Hitsounds; 2]) -> Option<Vec<SampleIdentity>> {
    let skin =
        |id: &SampleIdentity| lanes.iter().find_map(|hits| hits.lane(id)).filter(|lane| matches!(lane.source, LaneSource::Skin)).map(|lane| lane.plays_as());
    if layers.is_empty() || layers.iter().any(|(_, v)| *v != volume) {
        return None;
    }
    layers.iter().map(|(sound, _)| skin(sound)).collect()
}

/// The difficulty name mappers know (`Version`), or the file name when the map has none.
fn difficulty_name(planned: &crate::output::PlannedFile) -> String {
    match planned.file.value("Metadata", "Version") {
        Some(version) if !version.trim().is_empty() => version,
        _ => planned.path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
    }
}

/// "soft clap", "soft clap and drum clap": the default sounds in a file, as mappers name them.
fn sounds_words(sounds: &[SampleIdentity]) -> String {
    sounds.iter().map(sound_words).collect::<Vec<_>>().join(" and ")
}

fn file_name(mix: &StagedMix) -> String {
    mix.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// A marked file Export would write (files already on disk with the same bytes are not written).
pub(crate) fn is_held(mix: &StagedMix) -> bool {
    mix.default_copy.is_some() && !mix.is_reused()
}

/// Takes every default copy the plan would write out of it (the default, Leave it out) and
/// answers the review's list and the held files, which `put_back` returns on Write the copy.
/// Only the marked files are held; another file of the same name stays in the plan. Each copy
/// also goes into `problems` once, at its first hit, so the preview's problem list names it
/// (`timeline` is the source map).
pub(crate) fn hold_back(plan: &mut WritePlan, timeline: &Path, problems: &mut Vec<OutputProblem>) -> (Vec<DefaultCopy>, Vec<StagedMix>) {
    if !plan.mixes.iter().any(is_held) {
        return (Vec::new(), Vec::new());
    }
    // Generate's own mixes come first, and its receipt lists that many.
    if let Some((_, count)) = plan.generated.as_mut() {
        *count -= plan.mixes.iter().take(*count).filter(|mix| is_held(mix)).count();
    }
    let (held, kept): (Vec<StagedMix>, _) = std::mem::take(&mut plan.mixes).into_iter().partition(is_held);
    plan.mixes = kept;
    let marked: Vec<(String, Mark)> = held.iter().filter_map(|mix| Some((file_name(mix), mix.default_copy.clone()?))).collect();
    let listing = plan.folder_listing_after_writes();
    let hits: Vec<(String, &Path, Hitsounds)> = plan
        .files
        .iter()
        .filter_map(|planned| match decompile(&planned.file, &listing, &|| false, &mut |_, _| {}) {
            Decompiled::Done(hits) => Some((difficulty_name(planned), planned.path.as_path(), hits)),
            _ => None,
        })
        .collect();
    let mut seen = BTreeSet::new();
    let copies = marked
        .into_iter()
        .filter(|(name, _)| seen.insert(name.to_ascii_lowercase()))
        .map(|(name, mark)| {
            let slot = dawsu_hitsounding::rules::read_sample_file_name(&name);
            // The hits' sound: the indexed slot, or the file name a whole-hit file is played by.
            let played = slot.clone().unwrap_or_else(|| SampleIdentity::File(name.clone()));
            let mut moments: Vec<(String, &Path, f64)> = match mark.kind {
                Kind::Hit => hits
                    .iter()
                    .flat_map(|(difficulty, path, hits)| {
                        hits.moments().iter().filter(|m| m.hits().any(|h| *h == played)).map(move |m| (difficulty.clone(), *path, m.time().ms()))
                    })
                    .collect(),
                Kind::Tick => plan
                    .files
                    .iter()
                    .flat_map(|planned| {
                        let file = planned.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        let writes = plan.tick_writes.get(&file).map_or(&[][..], Vec::as_slice);
                        writes
                            .iter()
                            .filter(|write| matches!(&slot, Some(SampleIdentity::Standard { index, .. }) if index.get() == write.custom_index))
                            .map(|write| (difficulty_name(planned), planned.path.as_path(), write.time_ms))
                            .collect::<Vec<_>>()
                    })
                    .collect(),
            };
            moments.sort_by(|a, b| a.2.total_cmp(&b.2));
            let copy = DefaultCopy {
                sound: sounds_words(&mark.sounds),
                reason: kind_reason_words(&mark).into(),
                left_out: left_out_words(&name, &mark, slot.as_ref()),
                file_name: name,
                moments: moments.iter().map(|(difficulty, _, ms)| (difficulty.clone(), *ms)).collect(),
            };
            if let Some((_, target, ms)) = moments.first() {
                problems.push(OutputProblem {
                    target: target.to_path_buf(),
                    timeline: timeline.into(),
                    time: *ms,
                    message: problem_words(&copy),
                    next_step: "Open Export and choose whether this file is written.",
                });
            }
            copy
        })
        .collect();
    (copies, held)
}

/// The problem-list line for a default copy. It names the choice but not which one was made: the
/// list is built with the preview, before the mapper chooses.
pub(crate) fn problem_words(copy: &DefaultCopy) -> String {
    format!(
        "Default sound copy {}: holds only the default {}. {} Export writes it only when you choose Write the copy under Default sound copies.",
        copy.file_name, copy.sound, copy.reason
    )
}

/// Puts copies of the held files the mapper chose to write (`write`, file names) into the plan
/// and answers their names, in plan order. The held files stay with the preview, and copies put
/// back by an earlier call are taken out first, so a retry of the same preview (a failed
/// Hitsound-only write) applies the choices as they are then.
pub(crate) fn put_back(plan: &mut WritePlan, held_files: &[StagedMix], write: &BTreeSet<String>) -> Vec<String> {
    plan.mixes.retain(|mix| !is_held(mix));
    let mut names = Vec::new();
    for mix in held_files.iter().filter(|mix| write.contains(&file_name(mix))) {
        if !names.contains(&file_name(mix)) {
            names.push(file_name(mix));
        }
        plan.mixes.push(mix.clone());
    }
    names
}

/// "soft clap", "drum hitnormal": a sound as mappers name it.
pub fn sound_words(sound: &SampleIdentity) -> String {
    match sound {
        SampleIdentity::Standard { set, sound, .. } => {
            let set = match set {
                SampleSet::Normal => "normal",
                SampleSet::Soft => "soft",
                SampleSet::Drum => "drum",
            };
            let role = match sound {
                Sound::Hit(Hitsound::Normal) => "hitnormal",
                Sound::Hit(Hitsound::Whistle) => "whistle",
                Sound::Hit(Hitsound::Finish) => "finish",
                Sound::Hit(Hitsound::Clap) => "clap",
                Sound::Slider(dawsu_foundation::SliderSound::Tick) => "slider tick",
                _ => "slider sound",
            };
            format!("{set} {role}")
        }
        SampleIdentity::File(name) => name.clone(),
    }
}

/// Why a hit needs its sounds in one file, in mapper words. The review and the preview's problem
/// list (`problem_words`) both use it.
pub fn reason_words(reason: Option<MixReason>) -> &'static str {
    match reason {
        Some(MixReason::VolumesDiffer) => "This hit's sounds play at different volumes, and one hit has only one volume.",
        Some(MixReason::AdditionsDiffer) => {
            "This hit's additions use different sample sets or custom indexes, and one hit has only one addition set and one index."
        }
        Some(MixReason::NoHitnormal) => "This hit has additions but no hitnormal to carry them.",
        Some(MixReason::IndexesDiffer) => "This hit's hitnormal and its additions use different custom indexes, and one hit has only one index.",
        Some(MixReason::OtherSound) => "This hit has a sound that one hit cannot play next to the others.",
        None => "osu! cannot play this combination of sounds on one hit.",
    }
}

/// Why the copy is needed: the hit's mix reason, or what makes a slider tick need a file of its
/// own.
fn kind_reason_words(mark: &Mark) -> &'static str {
    match mark.kind {
        Kind::Tick => "Slider ticks play only a slider tick sound, so Export renders the sounds at this tick into a slider tick file.",
        Kind::Hit if mark.reason.is_none() && mark.sounds.len() == 1 => "osu! cannot play this sound on this hit without a file of its own.",
        Kind::Hit => reason_words(mark.reason),
    }
}

/// What players hear when the copy is left out. A missing indexed file plays the skin's sound of
/// its slot; a missing whole-hit file name plays the skin's normal hitnormal (`Lane::plays_as`,
/// lazer 131fe72 ConvertHitObjectParser.cs:691-700).
fn left_out_words(name: &str, mark: &Mark, slot: Option<&SampleIdentity>) -> String {
    let sounds = mark.sounds.as_slice();
    let same = |a: &SampleIdentity, b: &SampleIdentity| match (a, b) {
        (SampleIdentity::Standard { set: s1, sound: r1, .. }, SampleIdentity::Standard { set: s2, sound: r2, .. }) => s1 == s2 && r1 == r2,
        _ => false,
    };
    let file_name_slot = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Normal), index: dawsu_foundation::CustomIndex::new(0) };
    let (kept, slot) = match (mark.kind, slot) {
        (Kind::Tick, Some(slot)) => ("These slider ticks keep their index", slot),
        (Kind::Hit, Some(slot)) => ("These hits keep their index", slot),
        (_, None) => ("These hits keep the file name", &file_name_slot),
    };
    match sounds {
        [sound] if same(slot, sound) => {
            format!("Left out: {name} is not written. {kept}, so players hear their skin's {} instead: the same default sound.", sound_words(sound))
        }
        [sound] => {
            format!("Left out: {name} is not written. {kept}, so players hear their skin's {} instead of the {}.", sound_words(slot), sound_words(sound))
        }
        _ => format!(
            "Left out: {name} is not written. {kept}, so players hear only their skin's {} instead of the {} together.",
            sound_words(slot),
            sounds_words(sounds)
        ),
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/default_copies.rs"]
mod tests;

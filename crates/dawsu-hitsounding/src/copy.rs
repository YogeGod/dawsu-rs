//! Copy hitsounds. Follows Mapping Tools 2.0's Hitsound Copier (OliBomby, MIT), except nearby source
//! hits in the leniency window merge by default (`CopyCollisionPolicy::Merge`) instead of letting the
//! later moment win. Each target is decompiled, its moments are set from the source's as the options
//! say, and compile writes them with green lines (ADR 0037, ADR 0042). Planning opens and writes no file.
//!
//! A pile-up of source moments that needs a new sample is a save problem with its mix as data.
//! Application chooses sample indexes and identifies silent mapset files.

use crate::compile::SaveProblem;
use crate::decompile::{Decompiled, decompile};
use crate::index_packing::AdditionOnlyNormal;
use crate::lazer::control_points::ControlPoints;
use crate::model::{Hitsounds, Moment, MomentId, Place};
use crate::rules::MINIMUM_PLAYED_VOLUME;
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, SliderSound, SongTime, Sound};
use dawsu_osu_format::OsuFile;
use std::collections::{BTreeSet, HashSet};

mod keep_volumes;
mod left_out;
mod matching;
mod mute;
pub mod own_changes;
pub mod range;
mod silence;
#[path = "copy_slider.rs"]
mod slider;
mod storyboard;
mod target;
pub use matching::{MomentOutcome, MomentReport};
use own_changes::{GaveWay, KeptChange, OwnChanges};
use target::plan_target;

/// What happens to target moments the source has nothing for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyMode {
    /// They are cleared: each plays a hitnormal in the source's sample state at its time.
    OverwriteEverything,
    /// They keep their sounds.
    OverwriteOnlyDefined,
}

/// What happens when multiple source moments at different times fall inside one target moment's leniency window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CopyCollisionPolicy {
    /// Collect all source hits in the window and hand the combined layer to compile (default).
    #[default]
    Merge,
    /// A later source moment replaces earlier matches for the same target moment.
    LaterWins,
}

/// Automatic slider-end (and optional spinner-end) muting options.
///
/// Off by default (`enabled: false`) so Copy/Export leaves slider and spinner ends alone unless
/// the mapper opts in. Muted ends always respect osu!'s 5% saved volume floor.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct SliderEndMuteOptions {
    /// Master toggle. Default `false`.
    pub enabled: bool,
    /// Minimum slider length in beats before its end can be muted (default `0.5`).
    /// Sliders shorter than this are never muted.
    pub min_beats: f64,
    /// Also mute un-hit spinner ends (default `false`).
    pub mute_spinner_ends: bool,
    /// Only mute ends that do not already have a placed/matched hitsound (default `true`).
    pub only_unhit: bool,
    /// Beat divisors whose ends are muted (e.g. `[2, 4]`, `[3]`, `[4, 3, 8, 6, 16, 12]`).
    /// Empty means mute on any beat divisor.
    pub divisors: Vec<u32>,
}

impl Default for SliderEndMuteOptions {
    fn default() -> Self {
        Self { enabled: false, min_beats: 0.5, mute_spinner_ends: false, only_unhit: true, divisors: Vec::new() }
    }
}

/// Optional fallback sound applied to unmatched target gameplay object edges during Copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FallbackSound {
    #[serde(with = "sample_set_serde")]
    pub set: SampleSet,
    #[serde(default = "default_fallback_hitsound", with = "hitsound_serde")]
    pub sound: Hitsound,
    #[serde(default = "default_fallback_volume", deserialize_with = "deserialize_fallback_volume")]
    pub volume: i32,
}

impl FallbackSound {
    pub fn new(set: SampleSet, sound: Hitsound, volume: i32) -> Self {
        Self { set, sound, volume: volume.clamp(MINIMUM_PLAYED_VOLUME, 100) }
    }

    pub fn clamped_volume(self) -> i32 {
        self.volume.clamp(MINIMUM_PLAYED_VOLUME, 100)
    }

    fn lanes(self) -> Vec<SampleIdentity> {
        let mut lanes = vec![hitnormal(self.set, 0)];
        if self.sound != Hitsound::Normal {
            lanes.push(SampleIdentity::Standard { set: self.set, sound: Sound::Hit(self.sound), index: CustomIndex::new(0) });
        }
        lanes
    }
}

fn default_fallback_hitsound() -> Hitsound {
    Hitsound::Normal
}

fn default_fallback_volume() -> i32 {
    80
}

fn deserialize_fallback_volume<'de, D>(deserializer: D) -> Result<i32, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = <i32 as serde::Deserialize>::deserialize(deserializer)?;
    Ok(raw.clamp(MINIMUM_PLAYED_VOLUME, 100))
}

mod sample_set_serde {
    use dawsu_foundation::SampleSet;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(set: &SampleSet, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(match set {
            SampleSet::Normal => "normal",
            SampleSet::Soft => "soft",
            SampleSet::Drum => "drum",
        })
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<SampleSet, D::Error> {
        let s = String::deserialize(deserializer)?;
        match s.to_ascii_lowercase().as_str() {
            "normal" => Ok(SampleSet::Normal),
            "soft" => Ok(SampleSet::Soft),
            "drum" => Ok(SampleSet::Drum),
            other => Err(serde::de::Error::custom(format!("unknown sample set '{other}'"))),
        }
    }
}

mod hitsound_serde {
    use dawsu_foundation::Hitsound;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(sound: &Hitsound, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(match sound {
            Hitsound::Normal => "normal",
            Hitsound::Whistle => "whistle",
            Hitsound::Finish => "finish",
            Hitsound::Clap => "clap",
        })
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Hitsound, D::Error> {
        let s = String::deserialize(deserializer)?;
        match s.to_ascii_lowercase().as_str() {
            "normal" => Ok(Hitsound::Normal),
            "whistle" => Ok(Hitsound::Whistle),
            "finish" => Ok(Hitsound::Finish),
            "clap" => Ok(Hitsound::Clap),
            other => Err(serde::de::Error::custom(format!("unknown hitsound '{other}'"))),
        }
    }
}

/// Options for Copy hitsounds (matching Mapping Tools' defaults, except Merge is the default collision policy).
#[derive(Debug, Clone, PartialEq)]
pub struct CopyOptions {
    pub mode: CopyMode,
    /// How far apart (ms, after rounding both times half-to-even) a source and a target moment may be.
    pub leniency: f64,
    /// What happens when multiple source moments at different times match one target moment.
    pub collision_policy: CopyCollisionPolicy,
    /// The first custom index for new mixed samples.
    pub start_index: u32,
    /// Keep the target's existing sound if Copy would supply a silent hitnormal.
    pub never_silent_hitnormals: bool,
    /// Copy what each moment plays.
    pub copy_hitsounds: bool,
    /// Copy a slider's body sounds from the matched source slider.
    pub copy_body_hitsounds: bool,
    /// Place unmatched source hits at nearby slider ticks as timed storyboard audio.
    pub copy_to_slider_ticks: bool,
    /// Place unmatched source hits during slider slides as timed storyboard audio.
    pub copy_to_slider_slides: bool,
    /// Copy sample sets and custom indexes (otherwise the target's are kept).
    pub copy_sample_sets: bool,
    /// Copy volumes (otherwise the target's are kept).
    pub copy_volumes: bool,
    /// With volumes copied, target moments at 5 % stay at 5 %.
    pub always_preserve_5_volume: bool,
    /// Copy the source's storyboard samples into the targets.
    pub copy_storyboarded_samples: bool,
    /// Skip a storyboard sample when a target moment within the leniency already plays its file.
    pub ignore_hitsound_satisfied_samples: bool,
    /// Skip a storyboard sample whenever a target moment is within the leniency.
    pub ignore_whenever_hitsound: bool,
    /// Legacy toggle: mute target slider and spinner ends using `beat_divisors`/`muted_divisors`/`min_length`.
    pub mute_slider_ends: bool,
    /// Beat divisors in priority order: an end snaps to the nearest, and the first it falls on decides.
    pub beat_divisors: Vec<u32>,
    /// The divisors whose ends are muted.
    pub muted_divisors: Vec<u32>,
    /// Only sliders at least this long (in beats) get their end muted.
    pub min_length: f64,
    /// The custom index muted ends play from; `None` keeps theirs.
    pub muted_index: Option<u32>,
    /// The sample set muted ends play in; `None` keeps theirs.
    pub muted_sample_set: Option<SampleSet>,
    /// Structured automatic slider-end (and optional spinner-end) muting options.
    pub slider_end_mute: SliderEndMuteOptions,
    /// Optional fallback sound for target gameplay object edges that did not match any source moment.
    pub fallback_sound: Option<FallbackSound>,
    /// What hitnormal accompanies addition-only moments (whistle, finish, or clap without a normal).
    pub addition_only_normal: AdditionOnlyNormal,
    /// The additions of the open difficulty that play alone. A hit with one of them and no hitnormal
    /// gets a silent one, and `addition_only_normal` is for the other hits. `None`: it is for all.
    pub silent_lanes: Option<BTreeSet<SampleIdentity>>,
    /// Pre-reserved custom index holding the 44-byte silent hitnormal when `addition_only_normal == Silent`.
    pub silent_normal_index: Option<u32>,
    /// Targets (indexes into the targets, in order) that keep their own volumes ([`keep_volumes`]).
    pub keep_volumes: Vec<usize>,
    /// What the mapper changed in each target since the last Export, in the targets' order. It stays.
    pub own_changes: Vec<OwnChanges>,
    /// Export: a hit that does not fit is left out and the rest is copied ([`left_out`]). Off, it
    /// stays a problem in the plan and the caller decides.
    pub leave_out: bool,
    /// Only what sounds in this part of the song changes ([`range`]): from the first time up to, not
    /// including, the second, in song ms. `None`: the whole song.
    pub range: Option<(f64, f64)>,
}

impl Default for CopyOptions {
    fn default() -> CopyOptions {
        CopyOptions {
            mode: CopyMode::OverwriteEverything,
            leniency: 5.0,
            collision_policy: CopyCollisionPolicy::Merge,
            start_index: 100,
            never_silent_hitnormals: false,
            copy_hitsounds: true,
            copy_body_hitsounds: true,
            copy_to_slider_ticks: false,
            copy_to_slider_slides: false,
            copy_sample_sets: true,
            copy_volumes: true,
            always_preserve_5_volume: true,
            copy_storyboarded_samples: false,
            ignore_hitsound_satisfied_samples: true,
            ignore_whenever_hitsound: false,
            mute_slider_ends: false,
            beat_divisors: vec![1, 4, 3, 8, 6, 16, 12],
            muted_divisors: vec![4, 3, 8, 6, 16, 12],
            min_length: 0.5,
            muted_index: None,
            muted_sample_set: None,
            slider_end_mute: SliderEndMuteOptions::default(),
            fallback_sound: None,
            addition_only_normal: AdditionOnlyNormal::Silent,
            silent_lanes: None,
            silent_normal_index: None,
            keep_volumes: Vec::new(),
            own_changes: Vec::new(),
            leave_out: false,
            range: None,
        }
    }
}

/// Audio to play at a slider time, without changing any of its native samples.
#[derive(Debug, Clone)]
pub struct SliderCopyPlacement {
    pub time: SongTime,
    pub role: SliderSound,
    /// Volume of the storyboard event, after the layer-relative gains are rendered.
    pub volume: i32,
    pub layers: Vec<(SampleIdentity, i32)>,
}

/// A later source time displaced earlier matches for the same target moment.
#[derive(Debug, Clone, PartialEq)]
pub struct CopyCollision {
    pub target_time: SongTime,
    pub target_place: Place,
    pub winning_source_time: SongTime,
    pub displaced_source_times: Vec<SongTime>,
}

#[derive(Debug, Clone)]
pub struct TargetPlan {
    /// The target with its new hitsounds: write it over the target's own file (`save_over_expected`).
    pub file: OsuFile,
    /// Compile's save problems, and pile-ups that need a sample mix; each such moment keeps its sound.
    /// With `CopyOptions::leave_out` only the ones a mix can write.
    pub problems: Vec<SaveProblem>,
    /// With `CopyOptions::leave_out`: each object whose new sound does not fit, once, by time.
    pub left_out: Vec<SaveProblem>,
    /// The problems of `problems` that no compile gives back: pile-ups of source moments.
    pile_ups: Vec<SaveProblem>,
    /// Source moments with no target moment within the leniency, by their time in the source.
    pub dropped: Vec<SongTime>,
    /// Earlier source moments replaced by a later match, in target order.
    pub collisions: Vec<CopyCollision>,
    /// Unmatched source hits routed to timed slider audio, to be staged for review.
    pub slider_placements: Vec<SliderCopyPlacement>,
    /// Source moments matched to a target moment (a later one replacing an earlier one counts too).
    pub matched: usize,
    /// Target moments given a new sound or volume.
    pub changed: usize,
    /// Target moments that kept their original sound to avoid a silent hitnormal.
    pub kept_from_silent: usize,
    /// Target moments where nearby source moments at different times were merged together.
    pub merged: usize,
    /// Slider and spinner ends muted.
    pub muted: usize,
    /// The hits that get a silent hitnormal because of a sound of `CopyOptions::silent_lanes`.
    pub silent: HashSet<Place>,
    /// Unmuted empty slider (and optional spinner) ends eligible for muting under `slider_end_mute`.
    pub mute_candidates: usize,
    /// Unmatched target gameplay object edges given the optional fallback sound.
    pub fallback_applied: usize,
    /// Intended post-Copy hitsound state used for pre-write read-back verification.
    pub expected_hitsounds: Hitsounds,
    /// One outcome per source moment, in source time order; empty with hitsounds off.
    pub moments: Vec<MomentReport>,
    /// The changes of `CopyOptions::own_changes` that still differ, for the next Export.
    pub own_changes: OwnChanges,
    /// The hits that stay different from the source because of them, to show.
    pub kept_changes: Vec<KeptChange>,
    /// New objects that get a source hit instead of their own sounds.
    pub gave_way: Vec<GaveWay>,
}

#[derive(Debug, Clone)]
pub enum TargetOutcome {
    Planned(Box<TargetPlan>),
    /// A taiko, catch or mania target.
    UnsupportedMode {
        mode: i32,
    },
    /// The target cannot be planned with these options; nothing changes in it.
    Refused(String),
}

#[derive(Debug, Clone)]
pub enum CopyOutcome {
    /// One outcome per target, in the order given.
    Targets(Vec<TargetOutcome>),
    InvalidOptions(String),
    Cancelled,
}

/// Plans Copy hitsounds from `source` (decompiled from `source_file`, edits included) into each of
/// `targets`, which are difficulties of the same mapset, so they share `folder_files`. The caller
/// keeps the source out of the targets and gives each target once (`dawsu-application`).
/// `cancel` is looked at between targets and inside decompile and compile; `progress` gets
/// (objects processed, objects across all targets).
pub fn copy_hitsounds(
    source: &Hitsounds,
    source_file: &OsuFile,
    targets: &[OsuFile],
    folder_files: &[String],
    options: &CopyOptions,
    cancel: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(usize, usize),
) -> CopyOutcome {
    copy_hitsounds_with_silence(source, source_file, targets, folder_files, options, &mut |_| false, cancel, progress)
}

/// Plans Copy using the caller's decoded mapset sample silence check.
#[allow(clippy::too_many_arguments)]
pub fn copy_hitsounds_with_silence(
    source: &Hitsounds,
    source_file: &OsuFile,
    targets: &[OsuFile],
    folder_files: &[String],
    options: &CopyOptions,
    is_silent: &mut dyn FnMut(&str) -> bool,
    cancel: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(usize, usize),
) -> CopyOutcome {
    if let Err(why) = validate(options) {
        return CopyOutcome::InvalidOptions(why);
    }
    let mut outcomes = Vec::with_capacity(targets.len());
    let mut counts = Vec::with_capacity(targets.len());
    for target in targets {
        if cancel() {
            return CopyOutcome::Cancelled;
        }
        counts.push(target.hit_objects().len());
    }
    let total = counts.iter().sum();
    let mut completed = 0;
    for (index, (target, count)) in targets.iter().zip(counts).enumerate() {
        if cancel() {
            return CopyOutcome::Cancelled;
        }
        let mut report = |done: usize, _: usize| {
            if done < count {
                progress(completed + done, total);
            }
        };
        let ctx = CopyContext { source, source_file, folder_files, options: &keep_volumes::for_target(options, index), index };
        match plan_target(&ctx, target, is_silent, cancel, &mut report) {
            Some(outcome) => outcomes.push(outcome),
            None => return CopyOutcome::Cancelled,
        }
        completed += count;
        if count > 0 {
            progress(completed, total);
        }
    }
    CopyOutcome::Targets(outcomes)
}

fn validate(o: &CopyOptions) -> Result<(), String> {
    if !(2..=i32::MAX as u32).contains(&o.start_index) {
        return Err("The start index must be a whole number from 2 to 2147483647.".into());
    }
    if !o.leniency.is_finite() || o.leniency < 0.0 {
        return Err("the leniency must be a number of milliseconds, 0 or more".into());
    }
    if o.beat_divisors.iter().chain(&o.muted_divisors).chain(&o.slider_end_mute.divisors).any(|d| *d == 0) {
        return Err("beat divisors must be 1 or more".into());
    }
    if !o.min_length.is_finite() || o.min_length < 0.0 || !o.slider_end_mute.min_beats.is_finite() || o.slider_end_mute.min_beats < 0.0 {
        return Err("the minimum slider length must be 0 beats or more".into());
    }
    if o.range.is_some_and(|(from, to)| !from.is_finite() || !to.is_finite() || from >= to) {
        return Err("the section must end after it starts".into());
    }
    Ok(())
}

/// A moment's time as written in its file: song time less the format-version offset (24 ms
/// before v5). Copy matches on file times, as the old app did (plan decision D).
fn file_time(m: &Moment, offset: f64) -> f64 {
    m.time().ms() - offset
}

/// A sample state: the set, index and volume a timing line gives.
#[derive(Debug, Clone, Copy)]
struct State {
    set: SampleSet,
    index: u32,
    volume: i32,
}

fn state_at(cp: &ControlPoints, song_time: f64) -> State {
    match cp.sample_point_at(song_time) {
        Some(p) => State {
            set: match p.bank.as_str() {
                "soft" => SampleSet::Soft,
                "drum" => SampleSet::Drum,
                _ => SampleSet::Normal,
            },
            index: p.custom_sample_bank.max(0) as u32,
            volume: p.volume,
        },
        None => State { set: SampleSet::Normal, index: 0, volume: 100 },
    }
}

fn hitnormal(set: SampleSet, index: u32) -> SampleIdentity {
    SampleIdentity::Standard { set, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(index) }
}

/// The same sounds in another set and index, as the target's own green lines give them; additions
/// in a set of their own (not the hitnormal's) keep it, and other lanes stay (old `Retarget`).
fn retarget(lanes: &[SampleIdentity], set: SampleSet, index: u32) -> Vec<SampleIdentity> {
    let normal_set = lanes.iter().find_map(|l| match l {
        SampleIdentity::Standard { set, sound: Sound::Hit(Hitsound::Normal), .. } => Some(*set),
        _ => None,
    });
    lanes
        .iter()
        .map(|l| match l {
            SampleIdentity::Standard { set: own, sound: sound @ Sound::Hit(h), .. } => {
                let s = if *h == Hitsound::Normal || Some(*own) == normal_set { set } else { *own };
                SampleIdentity::Standard { set: s, sound: *sound, index: CustomIndex::new(index) }
            }
            other => other.clone(),
        })
        .collect()
}

struct CopyContext<'a> {
    source: &'a Hitsounds,
    source_file: &'a OsuFile,
    folder_files: &'a [String],
    options: &'a CopyOptions,
    /// The target's place among the targets.
    index: usize,
}

/// Sets a moment's hits and volume; false when they are already what it holds.
pub(crate) fn set_moment(h: &mut Hitsounds, id: MomentId, lanes: &[SampleIdentity], volume: i32) -> bool {
    let current: BTreeSet<SampleIdentity> = h.moment(id).hits().cloned().collect();
    let wanted: BTreeSet<SampleIdentity> = lanes.iter().cloned().collect();
    if current == wanted && h.moment(id).volume() == volume && !h.moment(id).has_hit_volume_overrides() {
        return false;
    }
    for lane in current.difference(&wanted) {
        h.remove_hit(id, lane);
    }
    for lane in wanted.difference(&current) {
        h.add_hit(id, lane.clone());
    }
    h.set_volume(id, volume);
    true
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-hitsounding/unit/copy.rs"]
mod tests;

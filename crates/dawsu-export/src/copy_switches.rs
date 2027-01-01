//! The switches of Export that are off for most maps, kept with the map. They came from the Copy
//! window and mean the same.

use dawsu_foundation::SampleSet;
use dawsu_hitsounding::copy::{CopyMode, CopyOptions};
use serde::{Deserialize, Serialize};

/// The default is what Export did before it had them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CopySwitches {
    /// An object without a hit keeps what it plays.
    pub keep_unmatched: bool,
    pub hitsounds: bool,
    pub slider_bodies: bool,
    pub sample_sets: bool,
    /// An object at 5 % stays at 5 %.
    pub keep_five: bool,
    /// The first sample number for new mixes.
    pub first_number: u32,
    pub never_silent: bool,
    /// The timed samples of the open difficulty come along.
    pub storyboard: bool,
    /// Not one that a hit there already plays.
    pub skip_played: bool,
    /// Not one where there is any hit.
    pub skip_at_hits: bool,
    /// Hits without an object as timed samples, on ticks and during slides. Only with
    /// `keep_unmatched`, `hitsounds` and `sample_sets`.
    pub on_ticks: bool,
    pub on_slides: bool,
    pub mute_by_beat: bool,
    pub beats: Vec<u32>,
    pub muted_beats: Vec<u32>,
    pub muted_min_beats: f64,
    /// `None` keeps the number of the end, and its set.
    pub muted_number: Option<u32>,
    #[serde(with = "set_name")]
    pub muted_set: Option<SampleSet>,
}

impl Default for CopySwitches {
    fn default() -> Self {
        Self::of(&CopyOptions::default())
    }
}

impl CopySwitches {
    /// The switches in `options`.
    pub fn of(options: &CopyOptions) -> Self {
        Self {
            keep_unmatched: options.mode == CopyMode::OverwriteOnlyDefined,
            hitsounds: options.copy_hitsounds,
            slider_bodies: options.copy_body_hitsounds,
            sample_sets: options.copy_sample_sets,
            keep_five: options.always_preserve_5_volume,
            first_number: options.start_index,
            never_silent: options.never_silent_hitnormals,
            storyboard: options.copy_storyboarded_samples,
            skip_played: options.ignore_hitsound_satisfied_samples,
            skip_at_hits: options.ignore_whenever_hitsound,
            on_ticks: options.copy_to_slider_ticks,
            on_slides: options.copy_to_slider_slides,
            mute_by_beat: options.mute_slider_ends,
            beats: options.beat_divisors.clone(),
            muted_beats: options.muted_divisors.clone(),
            muted_min_beats: options.min_length,
            muted_number: options.muted_index,
            muted_set: options.muted_sample_set,
        }
    }

    /// `options` with these switches.
    pub fn apply(&self, options: CopyOptions) -> CopyOptions {
        let timed = self.timed_allowed();
        CopyOptions {
            mode: if self.keep_unmatched { CopyMode::OverwriteOnlyDefined } else { CopyMode::OverwriteEverything },
            copy_hitsounds: self.hitsounds,
            copy_body_hitsounds: self.slider_bodies,
            copy_sample_sets: self.sample_sets,
            always_preserve_5_volume: self.keep_five,
            start_index: self.first_number,
            never_silent_hitnormals: self.never_silent,
            copy_storyboarded_samples: self.storyboard,
            ignore_hitsound_satisfied_samples: self.skip_played,
            ignore_whenever_hitsound: self.skip_at_hits,
            copy_to_slider_ticks: timed && self.on_ticks,
            copy_to_slider_slides: timed && self.on_slides,
            mute_slider_ends: self.mute_by_beat,
            beat_divisors: self.beats.clone(),
            muted_divisors: self.muted_beats.clone(),
            min_length: self.muted_min_beats,
            // The other mute reads these too, and has no such choice.
            muted_index: self.muted_number.filter(|_| self.mute_by_beat),
            muted_sample_set: self.muted_set.filter(|_| self.mute_by_beat),
            ..options
        }
    }

    /// Whether `on_ticks` and `on_slides` count.
    pub fn timed_allowed(&self) -> bool {
        self.keep_unmatched && self.hitsounds && self.sample_sets
    }

    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// Whether the timed samples that a target has are taken away first.
    pub fn clears_timed_samples(&self) -> bool {
        self.storyboard && !self.keep_unmatched
    }
}

/// A set by its name. One this version does not know reads as none.
mod set_name {
    use dawsu_foundation::SampleSet;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    const NAMES: [(SampleSet, &str); 3] = [(SampleSet::Normal, "normal"), (SampleSet::Soft, "soft"), (SampleSet::Drum, "drum")];

    pub(super) fn serialize<S: Serializer>(set: &Option<SampleSet>, serializer: S) -> Result<S::Ok, S::Error> {
        NAMES.iter().find(|(known, _)| Some(*known) == *set).map(|(_, name)| *name).serialize(serializer)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<SampleSet>, D::Error> {
        let name = Option::<String>::deserialize(deserializer)?;
        Ok(NAMES.iter().find(|(_, known)| Some(*known) == name.as_deref()).map(|(set, _)| *set))
    }
}

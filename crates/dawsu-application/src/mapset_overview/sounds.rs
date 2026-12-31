//! Which sounds a difficulty's lanes play, and how far its hitsounds go.

use dawsu_foundation::{Hitsound, SampleIdentity, Sound};
use dawsu_hitsounding::Hitsounds;
use dawsu_osu_format::OsuFile;
use std::collections::BTreeMap;

/// A difficulty's sounds. Empty for a difficulty whose hits cannot be read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DiffSounds {
    /// The lanes' sounds in slot order: bit `n` of an `OverviewHit` is `lanes[n]`. Name one with
    /// `crate::lane_name`.
    pub lanes: Vec<SampleIdentity>,
    /// How many hitsounds the difficulty has (see `is_hitsound`): one for each moment that plays
    /// one, each slider whistle and each storyboard sample.
    pub hitsounds: usize,
    /// When the last of them sounds; a slider whistle sounds until its slider ends.
    pub last_hitsound_ms: Option<f64>,
}

/// A hit the mapper chose, not the plain hitnormal every object has: a whistle, finish or clap, a
/// hitnormal with a number of its own, or a sample file the object names itself. `usual` is the
/// number the difficulty's hitnormals mostly have: a timing line can give one to every object, so
/// it says nothing. Numbers 0 and 1 are osu!'s own hitnormal and never do.
fn is_hitsound(lane: &SampleIdentity, usual: u32) -> bool {
    match lane {
        SampleIdentity::File(_) => true,
        SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Normal), index, .. } => index.get() > 1 && index.get() != usual,
        SampleIdentity::Standard { sound, .. } => matches!(sound, Sound::Hit(_)),
    }
}

/// The number most hitnormals of the difficulty have; the lowest one when several are as common.
fn usual_number(h: &Hitsounds) -> u32 {
    let mut counts = BTreeMap::<u32, usize>::new();
    for lane in h.moments().iter().flat_map(|m| m.hits()) {
        if let SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Normal), index, .. } = lane {
            *counts.entry(index.get()).or_default() += 1;
        }
    }
    counts.into_iter().rev().max_by_key(|(_, count)| *count).map_or(1, |(number, _)| number)
}

impl DiffSounds {
    pub(super) fn of(h: &Hitsounds, file: &OsuFile, lanes: Vec<SampleIdentity>) -> Self {
        let usual = usual_number(h);
        let moments = h.moments().iter().filter(|m| m.hits().any(|lane| is_hitsound(lane, usual))).map(|m| m.time().ms());
        let whistles = h.bodies().iter().filter(|b| b.whistle()).map(|b| b.end().ms());
        let samples = file.storyboard_samples();
        let samples = samples.iter().map(|s| s.time);
        let (mut hitsounds, mut last_hitsound_ms) = (0, None::<f64>);
        for ms in moments.chain(whistles).chain(samples) {
            hitsounds += 1;
            last_hitsound_ms = Some(last_hitsound_ms.map_or(ms, |last| last.max(ms)));
        }
        Self { lanes, hitsounds, last_hitsound_ms }
    }
}

#[cfg(test)]
#[path = "../../../../tests/crates/dawsu-application/unit/mapset_overview/sounds.rs"]
mod tests;

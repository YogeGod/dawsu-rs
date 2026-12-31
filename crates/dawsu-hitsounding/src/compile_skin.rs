//! Skin-equivalence fallback during compilation: `SampleIdentity::Standard` lanes at index 0
//! and index 1 both play from the player's default skin whenever `LaneSource::Skin` holds and no
//! beatmap sample file shadows that slot at index 1. Treating them as one native skin hit avoids
//! false `IndexesDiffer` sample mixes when a beatmap's timing points use `sampleIndex = 1`.

use crate::compile::{Native, Slot};
use crate::model::{Hitsounds, LaneSource, Moment, SliderBody, legacy_sample};
use crate::rules::{self, saved_volume};
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
use dawsu_osu_format::FolderIndex;

const WHISTLE: i32 = 2;
const FINISH: i32 = 4;
const CLAP: i32 = 8;

/// Falls back to native osu! encoding when `native(m)` rejected a moment solely because its
/// pure-skin standard hits split between index 0 and index 1. Returns `Err(original_reason)`
/// whenever any non-skin source, custom index `>= 2`, mismatched volume, multiple addition sets,
/// or missing hitnormal makes the moment non-native.
pub(crate) fn resolve_native(
    hitsounds: &Hitsounds,
    folder: &FolderIndex,
    point_index: i32,
    m: &Moment,
    native_res: Result<Native, crate::compile::ProblemKind>,
) -> Result<Native, crate::compile::ProblemKind> {
    if native_res.is_ok() {
        return native_res;
    }
    match native_skin_fallback(hitsounds, folder, point_index, m) {
        Some(resolved) => Ok(resolved),
        None => native_res,
    }
}

pub(crate) fn native_skin_fallback(hitsounds: &Hitsounds, folder: &FolderIndex, point_index: i32, m: &Moment) -> Option<Native> {
    let volume = m.hits().next().map_or_else(|| saved_volume(m.volume()), |lane| saved_volume(m.hit_volume(lane)));
    let mut slot: Option<SampleSet> = None;
    let mut addition: Option<SampleSet> = None;
    let mut additions = 0i32;
    let mut used = Vec::new();

    for h in m.hits() {
        if saved_volume(m.hit_volume(h)) != volume {
            return None;
        }
        let SampleIdentity::Standard { set, sound: Sound::Hit(role), index } = h else {
            return None;
        };
        if index.get() > 1 || !hitsounds.lane(h).is_some_and(|l| matches!(l.source, LaneSource::Skin)) {
            return None;
        }
        used.push((*set, *role));
        match role {
            Hitsound::Normal => {
                if slot.is_some() {
                    return None;
                }
                slot = Some(*set);
            }
            Hitsound::Whistle | Hitsound::Finish | Hitsound::Clap => {
                if addition.is_some_and(|a| a != *set) {
                    return None;
                }
                addition = Some(*set);
                additions |= match role {
                    Hitsound::Whistle => WHISTLE,
                    Hitsound::Finish => FINISH,
                    Hitsound::Clap => CLAP,
                    Hitsound::Normal => 0,
                };
            }
        }
    }

    let slot_set = slot?;
    let can_use_point_1 = point_index == 1 && used.iter().all(|&(set, role)| rules::standard_plays_skin(folder, set, role, 1));
    let target_index = if can_use_point_1 { 1 } else { 0 };
    Some(Native { slot: Slot::Normal(slot_set), additions, addition_set: addition, index: Some(target_index), volume })
}

/// Whether a slider body plays the same sounds with its timing line at custom index `from` and at
/// `to`: its slide, its ticks when it has any, and its whistle when it is on. All three read the
/// index at the body's lookup (`rules::slider_answer`), so the green line a head shares with its
/// body may take the head's index only when this holds (owner, 2026-12-11).
pub(crate) fn body_plays_same(folder_files: &[String], body: &SliderBody, from: i32, to: i32) -> bool {
    let plays = |lane: &SampleIdentity, index: i32| match lane {
        SampleIdentity::Standard { set, sound, .. } => {
            let at = SampleIdentity::Standard { set: *set, sound: *sound, index: CustomIndex::new(index.max(0) as u32) };
            Some(rules::resolve_one(&legacy_sample(&at), folder_files).plays)
        }
        SampleIdentity::File(_) => None,
    };
    let mut lanes = vec![body.slide().clone()];
    if !body.ticks().is_empty() {
        lanes.push(body.tick().clone());
    }
    if body.whistle() {
        lanes.push(body.whistle_lane());
    }
    lanes.iter().all(|lane| plays(lane, from).is_some_and(|a| Some(a) == plays(lane, to)))
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-hitsounding/unit/compile_skin.rs"]
mod tests;

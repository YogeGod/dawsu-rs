//! Sample-set merge detection for inline timeline markers and Difficulty review.
//!
//! Evaluates hitnormal and addition groups independently at each moment and delegates
//! winning-set selection directly to [`crate::compile::merge_roles`] so inline markers
//! stay 1:1 with what Save and Export compile.

use crate::compile::merge_roles;
use crate::model::{Hitsounds, MomentId};
use crate::rules::saved_volume;
use dawsu_foundation::{Hitsound, SampleIdentity, SampleSet, Sound};

/// Which osu! sample-set slot at a moment has conflicting sample sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SetMergeGroup {
    /// Two or more hitnormal hits at the same moment use distinct `SampleSet`s.
    Normal,
    /// Two or more addition hits (`Whistle` / `Finish` / `Clap`) at the same moment use distinct `SampleSet`s.
    Additions,
}

/// One sample-set merge detected at a moment, matching [`crate::compile::merge_roles`].
#[derive(Debug, Clone, PartialEq)]
pub struct SetMergeInfo {
    pub moment: MomentId,
    pub time_ms: f64,
    pub group: SetMergeGroup,
    pub winning_set: SampleSet,
    /// Only the participating lanes of `group` (never unrelated lanes at the same moment).
    pub lanes: Vec<SampleIdentity>,
}

fn has_distinct_sets(lanes: &[SampleIdentity]) -> bool {
    let mut first: Option<SampleSet> = None;
    for lane in lanes {
        if let SampleIdentity::Standard { set, .. } = lane {
            match first {
                None => first = Some(*set),
                Some(prev) if prev != *set => return true,
                Some(_) => {}
            }
        }
    }
    false
}

/// Single `O(M)` pass detecting moments where multiple hitnormals or multiple additions
/// use distinct `SampleSet`s and therefore merge into one sample set during compilation.
///
/// Same-set multi-index conflicts and `SampleIdentity::File` layers are mix problems,
/// not sample-set merges, and are intentionally excluded.
pub fn detect_set_merges(hits: &Hitsounds) -> Vec<SetMergeInfo> {
    let mut out = Vec::new();
    for (idx, moment) in hits.moments().iter().enumerate() {
        let mut probe = moment.hits();
        if probe.next().is_none() || probe.next().is_none() {
            continue;
        }
        let mut normal_lanes = Vec::new();
        let mut addition_lanes = Vec::new();
        let mut layers = Vec::new();
        for lane in moment.hits() {
            layers.push((lane.clone(), saved_volume(moment.hit_volume(lane))));
            if let SampleIdentity::Standard { sound: Sound::Hit(role), .. } = lane {
                if *role == Hitsound::Normal {
                    normal_lanes.push(lane.clone());
                } else {
                    addition_lanes.push(lane.clone());
                }
            }
        }
        let normal_merge = has_distinct_sets(&normal_lanes);
        let additions_merge = has_distinct_sets(&addition_lanes);
        if !normal_merge && !additions_merge {
            continue;
        }
        let merged = merge_roles(&layers);
        let moment_id = MomentId(idx);
        let time_ms = moment.time().ms();
        if normal_merge && let Some(file) = merged.files.iter().find(|f| f.role == Hitsound::Normal) {
            out.push(SetMergeInfo { moment: moment_id, time_ms, group: SetMergeGroup::Normal, winning_set: file.set, lanes: normal_lanes });
        }
        if additions_merge && let Some(file) = merged.files.iter().find(|f| f.role != Hitsound::Normal) {
            out.push(SetMergeInfo { moment: moment_id, time_ms, group: SetMergeGroup::Additions, winning_set: file.set, lanes: addition_lanes });
        }
    }
    out
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-hitsounding/unit/compile_merges.rs"]
mod tests;

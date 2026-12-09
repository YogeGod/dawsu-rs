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
mod tests {
    use super::*;
    use crate::decompile::decompile;
    use dawsu_foundation::CustomIndex;
    use dawsu_osu_format::OsuFile;

    fn std_lane(set: SampleSet, hit: Hitsound, index: u32) -> SampleIdentity {
        SampleIdentity::Standard { set, sound: Sound::Hit(hit), index: CustomIndex::new(index) }
    }

    fn one_circle_map() -> Hitsounds {
        let text = concat!(
            "osu file format v14\r\n\r\n",
            "[General]\r\nSampleSet: Normal\r\n\r\n",
            "[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n",
            "[TimingPoints]\r\n0,500,4,1,0,100,1,0\r\n\r\n",
            "[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n",
        );
        let parsed = OsuFile::read(text.as_bytes().to_vec());
        let crate::decompile::Decompiled::Done(mut hits) = decompile(&parsed.file, &[], &|| false, &mut |_, _| {}) else {
            panic!("decompile cancelled");
        };
        // Clear initial default hit so each test controls exact layers.
        let m = MomentId(0);
        let existing: Vec<SampleIdentity> = hits.moment(m).hits().cloned().collect();
        for lane in existing {
            hits.remove_hit(m, &lane);
        }
        hits
    }

    #[test]
    fn native_normal_plus_different_set_addition_is_not_a_merge() {
        let mut hits = one_circle_map();
        let m = MomentId(0);
        hits.add_hit_with_volume(m, std_lane(SampleSet::Normal, Hitsound::Normal, 0), 80);
        hits.add_hit_with_volume(m, std_lane(SampleSet::Soft, Hitsound::Clap, 0), 80);
        assert!(detect_set_merges(&hits).is_empty());
    }

    #[test]
    fn mixed_additions_report_only_addition_lanes_and_match_merge_roles() {
        let mut hits = one_circle_map();
        let m = MomentId(0);
        let normal = std_lane(SampleSet::Normal, Hitsound::Normal, 0);
        let soft_whistle = std_lane(SampleSet::Soft, Hitsound::Whistle, 0);
        let drum_clap = std_lane(SampleSet::Drum, Hitsound::Clap, 0);
        hits.add_hit_with_volume(m, normal.clone(), 80);
        hits.add_hit_with_volume(m, soft_whistle.clone(), 80);
        hits.add_hit_with_volume(m, drum_clap.clone(), 80);

        let merges = detect_set_merges(&hits);
        assert_eq!(merges.len(), 1);
        assert_eq!(merges[0].group, SetMergeGroup::Additions);
        assert_eq!(merges[0].winning_set, SampleSet::Soft);
        assert_eq!(merges[0].lanes.len(), 2);
        assert!(merges[0].lanes.contains(&soft_whistle));
        assert!(merges[0].lanes.contains(&drum_clap));
        assert!(!merges[0].lanes.contains(&normal));
    }

    #[test]
    fn mixed_hitnormals_report_only_normal_lanes_and_honor_tie_breaks() {
        let mut hits = one_circle_map();
        let m = MomentId(0);
        let normal = std_lane(SampleSet::Normal, Hitsound::Normal, 0);
        let drum = std_lane(SampleSet::Drum, Hitsound::Normal, 0);
        let soft_clap = std_lane(SampleSet::Soft, Hitsound::Clap, 0);
        hits.add_hit_with_volume(m, normal.clone(), 70);
        hits.add_hit_with_volume(m, drum.clone(), 70);
        hits.add_hit_with_volume(m, soft_clap.clone(), 70);

        let merges = detect_set_merges(&hits);
        assert_eq!(merges.len(), 1);
        assert_eq!(merges[0].group, SetMergeGroup::Normal);
        assert_eq!(merges[0].winning_set, SampleSet::Drum);
        assert_eq!(merges[0].lanes.len(), 2);
        assert!(merges[0].lanes.contains(&normal));
        assert!(merges[0].lanes.contains(&drum));
        assert!(!merges[0].lanes.contains(&soft_clap));
    }

    #[test]
    fn simultaneous_normal_and_additions_merges_emit_two_entries_with_loudness_and_count_parity() {
        let mut hits = one_circle_map();
        let m = MomentId(0);
        // Normals: Normal at 95 beats Soft at 60 (louder wins).
        hits.add_hit_with_volume(m, std_lane(SampleSet::Normal, Hitsound::Normal, 0), 95);
        hits.add_hit_with_volume(m, std_lane(SampleSet::Soft, Hitsound::Normal, 0), 60);
        // Additions: 2 Drum additions beat 1 Soft addition (count wins).
        hits.add_hit_with_volume(m, std_lane(SampleSet::Drum, Hitsound::Whistle, 0), 70);
        hits.add_hit_with_volume(m, std_lane(SampleSet::Drum, Hitsound::Clap, 0), 70);
        hits.add_hit_with_volume(m, std_lane(SampleSet::Soft, Hitsound::Finish, 0), 90);

        let merges = detect_set_merges(&hits);
        assert_eq!(merges.len(), 2);
        assert_eq!(merges[0].group, SetMergeGroup::Normal);
        assert_eq!(merges[0].winning_set, SampleSet::Normal);
        assert_eq!(merges[1].group, SetMergeGroup::Additions);
        assert_eq!(merges[1].winning_set, SampleSet::Drum);

        // Verify direct parity with merge_roles.
        let layers: Vec<(SampleIdentity, i32)> = hits.moment(m).hits().map(|l| (l.clone(), saved_volume(hits.moment(m).hit_volume(l)))).collect();
        let expected = merge_roles(&layers);
        let exp_normal = expected.files.iter().find(|f| f.role == Hitsound::Normal).unwrap().set;
        let exp_add = expected.files.iter().find(|f| f.role != Hitsound::Normal).unwrap().set;
        assert_eq!(merges[0].winning_set, exp_normal);
        assert_eq!(merges[1].winning_set, exp_add);
    }

    #[test]
    fn same_set_multi_index_and_file_samples_are_not_set_merges() {
        let mut hits = one_circle_map();
        let m = MomentId(0);
        hits.add_hit_with_volume(m, std_lane(SampleSet::Soft, Hitsound::Whistle, 1), 80);
        hits.add_hit_with_volume(m, std_lane(SampleSet::Soft, Hitsound::Clap, 2), 80);
        hits.add_hit_with_volume(m, SampleIdentity::File("custom.wav".into()), 80);
        assert!(detect_set_merges(&hits).is_empty());
    }
}

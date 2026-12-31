use super::*;
use crate::decompile::decompile;
use crate::test_hits::std as std_lane;
use dawsu_osu_format::OsuFile;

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

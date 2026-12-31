use super::*;
use crate::{Decompiled, decompile};

fn map_with_objects(objects: &str) -> (OsuFile, Hitsounds) {
    let text = format!(
        "osu file format v14\r\n\
             [General]\r\nMode: 0\r\n\
             [Difficulty]\r\nSliderMultiplier: 1.4\r\nSliderTickRate: 1\r\n\
             [TimingPoints]\r\n0,500,4,1,0,80,1,0\r\n\
             [HitObjects]\r\n{objects}\r\n"
    );
    let file = OsuFile::read(text.into_bytes()).file;
    let Decompiled::Done(hits) = decompile(&file, &[], &|| false, &mut |_, _| {}) else {
        panic!("decompile should succeed");
    };
    (file, hits)
}

#[test]
fn finds_and_mutes_empty_tails_idempotently_while_preserving_accented_short_and_reverses() {
    // 120 BPM (500 ms/beat), SliderMultiplier = 1.4 -> 140 px = 1 beat, 70 px = 0.5 beat, 35 px = 0.25 beat.
    // 1) 1-beat unaccented slider at 1000..1500 -> SHOULD mute tail (1500).
    // 2) 1-beat slider with clap on tail at 2000..2500 -> accented tail, MUST preserve.
    // 3) 0.25-beat short slider at 3000..3125 -> < 0.5 beats, MUST preserve.
    // 4) 2-repeat slider (slides=2, 1 beat per slide) at 4000..5000 -> reverse at 4500 preserved, tail at 5000 muted.
    let objects = concat!(
        "100,192,1000,2,0,L|240:192,1,140,0|0,0:0|0:0,0:0:0:0:\r\n",
        "100,192,2000,2,0,L|240:192,1,140,0|8,0:0|0:0,0:0:0:0:\r\n",
        "100,192,3000,2,0,L|135:192,1,35,0|0,0:0|0:0,0:0:0:0:\r\n",
        "100,192,4000,2,0,L|240:192,2,140,0|0|0,0:0|0:0|0:0,0:0:0:0:",
    );
    let (file, mut hits) = map_with_objects(objects);
    let opts = default_open_diff_mute_options();

    let first = find_unmuted_empty_slider_ends(&hits, &file, &opts);
    let times: Vec<i64> = first.iter().map(|c| hits.moments()[c.moment_index].time().ms().round() as i64).collect();
    assert_eq!(times, vec![1500, 5000], "only >=0.5 beat unaccented final tails should be candidates");

    let changed = apply_slider_end_mutes(&mut hits, &first);
    assert_eq!(changed, 2);

    // Tail 1500 and 5000 are at 5%; accented 2500, short 3125, and reverse 4500 stay at 80%.
    let vol_at = |ms: f64| hits.moments().iter().find(|m| (m.time().ms() - ms).abs() < 1.0).unwrap().volume();
    assert_eq!(vol_at(1500.0), MINIMUM_PLAYED_VOLUME);
    assert_eq!(vol_at(5000.0), MINIMUM_PLAYED_VOLUME);
    assert_eq!(vol_at(2500.0), 80);
    assert_eq!(vol_at(3125.0), 80);
    assert_eq!(vol_at(4500.0), 80);

    // Repeat pass is strictly idempotent: 0 candidates, 0 changes.
    let second = find_unmuted_empty_slider_ends(&hits, &file, &opts);
    assert!(second.is_empty(), "already-muted tails must not reappear as candidates");
    assert_eq!(apply_slider_end_mutes(&mut hits, &second), 0);
}

#[test]
fn empty_difficulty_has_zero_candidates() {
    let (file, hits) = map_with_objects("256,192,1000,1,0,0:0:0:0:");
    assert!(find_unmuted_empty_slider_ends(&hits, &file, &default_open_diff_mute_options()).is_empty());
}

#[test]
fn slider_tail_with_per_hit_volume_override_is_muted_and_becomes_idempotent() {
    let (file, mut hits) = map_with_objects("100,192,1000,2,0,L|240:192,1,140,0|0,0:0|0:0,0:0:0:0:");
    let tail_idx = hits.moments().iter().position(|m| (m.time().ms() - 1500.0).abs() < 1.0).unwrap();
    let normal = hits.moments()[tail_idx].hits().next().unwrap().clone();
    // Moment default is 5%, but the hit itself has an 80% per-hit override -> still audible!
    hits.set_volume(MomentId(tail_idx), MINIMUM_PLAYED_VOLUME);
    hits.set_hit_volume(MomentId(tail_idx), &normal, 80);
    assert_eq!(hits.moments()[tail_idx].hit_volume(&normal), 80);

    let opts = default_open_diff_mute_options();
    let candidates = find_unmuted_empty_slider_ends(&hits, &file, &opts);
    assert_eq!(candidates.len(), 1);
    assert_eq!(apply_slider_end_mutes(&mut hits, &candidates), 1);
    assert!(!hits.moments()[tail_idx].has_hit_volume_overrides());
    assert_eq!(hits.moments()[tail_idx].hit_volume(&normal), MINIMUM_PLAYED_VOLUME);
    assert!(find_unmuted_empty_slider_ends(&hits, &file, &opts).is_empty());
}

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
fn two_sample_sets_in_one_role_are_reported_with_the_set_that_wins() {
    use Hitsound::{Clap, Finish, Whistle};
    use SampleSet::{Drum, Normal, Soft};
    use SetMergeGroup::{Additions, Normal as Hitnormals};
    type Want<'a> = &'a [(SetMergeGroup, SampleSet, &'a [SampleIdentity])];
    type Case<'a> = (&'a str, &'a [(SampleIdentity, i32)], Want<'a>);
    let lane = std_lane;
    let hitnormal = |set| std_lane(set, Hitsound::Normal, 0);
    let (whistle, clap) = (lane(Soft, Whistle, 0), lane(Drum, Clap, 0));
    let cases: [Case; 5] = [
        ("an addition of another set than the hitnormal", &[(hitnormal(Normal), 80), (lane(Soft, Clap, 0), 80)], &[]),
        (
            "one set with two indexes, and a named file",
            &[(lane(Soft, Whistle, 1), 80), (lane(Soft, Clap, 2), 80), (SampleIdentity::File("custom.wav".into()), 80)],
            &[],
        ),
        ("two additions", &[(hitnormal(Normal), 80), (whistle.clone(), 80), (clap.clone(), 80)], &[(Additions, Soft, &[whistle, clap])]),
        (
            "two hitnormals",
            &[(hitnormal(Normal), 70), (hitnormal(Drum), 70), (lane(Soft, Clap, 0), 70)],
            &[(Hitnormals, Drum, &[hitnormal(Normal), hitnormal(Drum)])],
        ),
        (
            // Normals: Normal at 95 beats Soft at 60 (louder wins). Additions: 2 Drum additions beat 1 Soft addition (count wins).
            "both at once",
            &[(hitnormal(Normal), 95), (hitnormal(Soft), 60), (lane(Drum, Whistle, 0), 70), (lane(Drum, Clap, 0), 70), (lane(Soft, Finish, 0), 90)],
            &[
                (Hitnormals, Normal, &[hitnormal(Normal), hitnormal(Soft)]),
                (Additions, Drum, &[lane(Drum, Whistle, 0), lane(Drum, Clap, 0), lane(Soft, Finish, 0)]),
            ],
        ),
    ];
    for (what, layers, want) in cases {
        let mut hits = one_circle_map();
        for (lane, volume) in layers {
            hits.add_hit_with_volume(MomentId(0), lane.clone(), *volume);
        }
        let merges = detect_set_merges(&hits);
        assert_eq!(merges.iter().map(|m| (m.group, m.winning_set)).collect::<Vec<_>>(), want.iter().map(|w| (w.0, w.1)).collect::<Vec<_>>(), "{what}");
        for (merge, (_, _, lanes)) in merges.iter().zip(want) {
            assert_eq!(merge.lanes.len(), lanes.len(), "{what}: only the sounds of that role");
            assert!(lanes.iter().all(|lane| merge.lanes.contains(lane)), "{what}: {merge:?}");
        }
    }
}

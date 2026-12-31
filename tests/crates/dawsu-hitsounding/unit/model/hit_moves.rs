use crate::model::{DrumStrike, Hitsounds, MomentId};
use crate::test_hits::{dec, std as lane};
use dawsu_foundation::{Hitsound, SampleIdentity, SampleSet, SongTime};

fn empty() -> Hitsounds {
    dec(&dawsu_osu_format::OsuFile::read(b"osu file format v14\n\n[TimingPoints]\n0,500,4,1,0,70,1,0\n\n[HitObjects]\n".to_vec()).file)
}

fn lanes() -> [SampleIdentity; 3] {
    [Hitsound::Whistle, Hitsound::Finish, Hitsound::Clap].map(|sound| lane(SampleSet::Drum, sound, 0))
}

#[test]
fn swapped_lanes_keep_volume_color_strength_and_sound_set_link() {
    let [a, b, _] = lanes();
    let mut hits = empty();
    let at = hits.add_moment(SongTime::from_ms(1000.0), 60);
    hits.place_sound_set(at, "set", "digest", 100, &[("m".into(), a.clone(), 31)]).unwrap();
    hits.add_hit_with_volume(at, b.clone(), 60);
    hits.set_hit_color(at, &a, Some("#102030"));
    let strike = DrumStrike { velocity: 99, row_id: Some("ghost".into()) };
    assert!(hits.set_strike(at, &a, strike.clone()));
    let swap = |_: &super::Moment, lane: &SampleIdentity| Some(if *lane == a { b.clone() } else { a.clone() });
    assert_eq!(hits.move_hits_to(swap), Ok(2));
    let moment = hits.moment(at);
    assert_eq!((moment.hit_volume(&b), moment.hit_volume(&a)), (31, 60));
    assert_eq!((moment.strike(&b), moment.strike(&a)), (Some(&strike), None));
    assert_eq!((hits.hit_color(at, &b), hits.hit_color(at, &a)), (Some("#102030"), None));
    assert_eq!(hits.placements()[0].applied[0].lane, b);
    assert!(hits.is_placement_live(&hits.placements()[0]) && !hits.is_member_edited(&hits.placements()[0], &hits.placements()[0].applied[0]));
}

#[test]
fn a_hit_in_the_way_changes_nothing() {
    let [a, b, c] = lanes();
    let mut hits = empty();
    let first = hits.add_moment(SongTime::from_ms(1000.0), 60);
    hits.add_hit(first, a.clone());
    let second = hits.add_moment(SongTime::from_ms(2000.0), 60);
    hits.add_hit(second, a.clone());
    hits.add_hit(second, b.clone());
    let before = hits.clone();
    assert_eq!(hits.move_hits_to(|_, lane| (*lane == a).then(|| b.clone())), Err(SongTime::from_ms(2000.0)));
    assert_eq!(hits.move_hits_to(|_, _| Some(c.clone())), Err(SongTime::from_ms(2000.0)), "two hits on one new lane");
    assert_eq!(hits, before);
    assert_eq!(hits.move_hits_to(|m, lane| (*lane == a && m.time() == SongTime::from_ms(1000.0)).then(|| b.clone())), Ok(1));
    assert!(hits.moment(MomentId(0)).has_hit(&b) && hits.moment(second).has_hit(&a));
}

use super::*;
use dawsu_foundation::{CustomIndex, Hitsound, SampleSet, Sound};

fn multi_moment_composer() -> (Composer, SampleIdentity, SampleIdentity) {
    let mut composer = crate::tests::empty_composer();
    let normal = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(0) };
    let clap = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(0) };
    // Moment 0 at 1000 ms: normal=80, clap=80.
    composer.add(1000.0, normal.clone(), 80, 5.0);
    composer.add(1000.0, clap.clone(), 80, 5.0);
    // Moment 1 at 2000 ms (unselected): normal=90, clap=90.
    composer.add(2000.0, normal.clone(), 90, 5.0);
    composer.add(2000.0, clap.clone(), 90, 5.0);
    (composer, normal, clap)
}

#[test]
fn scale_volume_for_selected_hits_leaves_sibling_lanes_and_other_moments_untouched() {
    let (mut composer, normal, clap) = multi_moment_composer();
    composer.selected.replace([HitKey { moment: 0, lane: normal.clone() }]);

    assert!(composer.scale_volume_for_selected_hits(50.0));
    let m0 = composer.hitsounds().moment(MomentId(0));
    let m1 = composer.hitsounds().moment(MomentId(1));
    assert_eq!(m0.hit_volume(&normal), 40);
    assert_eq!(m0.hit_volume(&clap), 80, "unselected sibling lane must stay untouched");
    assert_eq!(m1.hit_volume(&normal), 90, "unselected timestamp must stay untouched");
    assert_eq!(m1.hit_volume(&clap), 90, "unselected timestamp must stay untouched");

    composer.undo();
    assert_eq!(composer.hitsounds().moment(MomentId(0)).hit_volume(&normal), 80);
}

#[test]
fn scale_volume_for_lanes_only_touches_selected_timestamps_and_allowed_lanes() {
    let (mut composer, normal, clap) = multi_moment_composer();
    composer.selected.replace([HitKey { moment: 0, lane: normal.clone() }]);

    // SelectedLanes (clap only) at selected timestamp 0.
    let clap_only = BTreeSet::from([clap.clone()]);
    assert!(composer.scale_volume_for_lanes(50.0, Some(&clap_only)));
    assert_eq!(composer.hitsounds().moment(MomentId(0)).hit_volume(&normal), 80);
    assert_eq!(composer.hitsounds().moment(MomentId(0)).hit_volume(&clap), 40);
    assert_eq!(composer.hitsounds().moment(MomentId(1)).hit_volume(&normal), 90);
    assert_eq!(composer.hitsounds().moment(MomentId(1)).hit_volume(&clap), 90);
    composer.undo();

    // AllLanes at selected timestamp 0 only.
    assert!(composer.scale_volume_for_lanes(50.0, None));
    assert_eq!(composer.hitsounds().moment(MomentId(0)).hit_volume(&normal), 40);
    assert_eq!(composer.hitsounds().moment(MomentId(0)).hit_volume(&clap), 40);
    assert_eq!(composer.hitsounds().moment(MomentId(1)).hit_volume(&normal), 90);
    assert_eq!(composer.hitsounds().moment(MomentId(1)).hit_volume(&clap), 90);
}

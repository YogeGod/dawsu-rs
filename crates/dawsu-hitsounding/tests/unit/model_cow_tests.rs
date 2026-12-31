use super::*;
use crate::test_hits::skin_normal as lane;

fn make_dense_hitsounds(count: usize) -> Hitsounds {
    let normal = lane(Hitsound::Normal);
    let mut hs = Hitsounds {
        lanes: Vec::new(),
        moments: Vec::new(),
        bodies: Vec::new(),
        folder_files: Default::default(),
        lane_slots: BTreeMap::new(),
        hidden_lanes: BTreeSet::new(),
        placements: Vec::new(),
        lane_colors: BTreeMap::new(),
        sample_rate_matching: Default::default(),
        choke_rules: Default::default(),
        object_xs: Default::default(),
    };
    for i in 0..count {
        let id = hs.add_moment(SongTime::from_ms(i as f64 * 100.0), 80);
        hs.add_hit(id, normal.clone());
    }
    hs
}

#[test]
fn cloning_hitsounds_shares_untouched_moments_and_copies_only_edited_ones() {
    let clap = lane(Hitsound::Clap);
    let whistle = lane(Hitsound::Whistle);
    let original = make_dense_hitsounds(256);
    let mut edited = original.clone();
    edited.add_hit(MomentId(42), clap.clone());

    assert!(!original.moments()[42].shares_allocation(&edited.moments()[42]), "edited moment must detach via copy-on-write");
    for i in 0..256 {
        if i != 42 {
            assert!(original.moments()[i].shares_allocation(&edited.moments()[i]), "untouched moment {i} must keep sharing Arc allocation");
        }
    }

    // replace_lane must also skip untouched moments without detaching them.
    let before_replace = edited.clone();
    edited.replace_lane(&clap, whistle);
    assert!(!before_replace.moments()[42].shares_allocation(&edited.moments()[42]));
    assert!(before_replace.moments()[10].shares_allocation(&edited.moments()[10]));
}

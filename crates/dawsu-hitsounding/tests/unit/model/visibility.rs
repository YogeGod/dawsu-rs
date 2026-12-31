use super::*;
use std::collections::BTreeMap;

#[test]
fn a_lane_hidden_by_hand_stays_so_until_it_shows_again() {
    let mut hits = Hitsounds {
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
    let [kick, other_capitals] = ["Drums/Kick.wav", "drums\\kick.WAV"].map(|name| SampleIdentity::File(name.into()));
    hits.ensure_virtual_lane(&kick);
    hits.set_lane_hidden(&kick, true);
    assert!(hits.is_lane_hidden(&kick) && !hits.is_lane_hidden_by_hand(&kick));

    let waiting = hits.clone();
    hits.hide_lane_by_hand(&other_capitals);
    hits.set_lane_hidden(&kick, true);
    assert!(hits.is_lane_hidden_by_hand(&kick));
    assert_eq!(hits, waiting, "who hid it is no difference between two maps");
    assert_eq!(hits.hidden_lanes().count(), 1);

    hits.set_lane_hidden(&kick, false);
    assert!(!hits.is_lane_hidden(&kick) && !hits.is_lane_hidden_by_hand(&kick));
    hits.set_lane_hidden(&kick, true);
    assert!(!hits.is_lane_hidden_by_hand(&kick));
}

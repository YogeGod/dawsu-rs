use super::*;
use crate::model::Hitsounds;
use crate::test_hits::skin_normal as std_lane;
use dawsu_foundation::{Hitsound, SongTime};
use std::collections::{BTreeMap, BTreeSet};

fn empty_hs() -> Hitsounds {
    Hitsounds {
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
    }
}

#[test]
fn hex_validation_and_rgb_parsing_reject_malformed_values() {
    assert_eq!(normalize_hex_color(" #5AC8FA "), Some("#5ac8fa".into()));
    assert_eq!(parse_hex_rgb("#5AC8FA"), Some([0x5a, 0xc8, 0xfa]));
    assert_eq!(normalize_hex_color("#fff"), None);
    assert_eq!(normalize_hex_color("5ac8fa"), None);
    assert_eq!(normalize_hex_color("#5ac8fg"), None);
    assert_eq!(normalize_hex_color(""), None);
}

#[test]
fn hit_color_does_not_mark_moment_changed_and_respects_subset_invariant() {
    let mut hs = empty_hs();
    let clap = std_lane(Hitsound::Clap);
    let whistle = std_lane(Hitsound::Whistle);
    let m0 = hs.add_moment(SongTime::from_ms(1000.0), 80);
    hs.restore_moment_hits(m0, 80, [(clap.clone(), 80)]);
    assert!(!hs.moment(m0).is_changed());

    assert!(hs.set_hit_color(m0, &clap, Some("#E04545")));
    assert_eq!(hs.hit_color(m0, &clap), Some("#e04545"));
    assert!(!hs.moment(m0).is_changed(), "color override must not dirty .osu moment baseline");
    assert!(!hs.set_hit_color(m0, &whistle, Some("#e04545")), "cannot color non-existent hit");

    // replace_lane migrates color; remove_hit drops it; reset_moment prunes non-baseline hits.
    hs.replace_lane(&clap, whistle.clone());
    assert_eq!(hs.hit_color(m0, &clap), None);
    assert_eq!(hs.hit_color(m0, &whistle), Some("#e04545"));

    hs.remove_hit(m0, &whistle);
    assert_eq!(hs.hit_color(m0, &whistle), None);

    hs.add_hit(m0, whistle.clone());
    hs.set_hit_color(m0, &whistle, Some("#38c2b4"));
    hs.reset_moment(m0);
    assert_eq!(hs.hit_color(m0, &whistle), None);
}

#[test]
fn lane_color_uses_canonical_case_insensitive_file_key() {
    let mut hs = empty_hs();
    let upper = SampleIdentity::File("Samples\\Kick_Hard.WAV".into());
    let lower = SampleIdentity::File("samples/kick_hard.wav".into());
    assert!(hs.set_lane_color(&upper, Some("#38C2B4")));
    assert_eq!(hs.lane_color(&lower), Some("#38c2b4"));
    assert!(!hs.set_lane_color(&lower, Some("#38c2b4")), "idempotent set returns false");
    assert!(hs.set_lane_color(&lower, None));
    assert_eq!(hs.lane_color(&upper), None);
}

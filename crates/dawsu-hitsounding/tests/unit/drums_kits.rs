use super::*;
use crate::drums::drum_map_from_kit;
use crate::test_hits::std as lane;
use std::collections::HashSet;

#[test]
fn the_owners_table_on_a_small_kit() {
    let names = ["Kick", "Snare", "Tom 1", "Tom 2", "Tom 3", "Tom 4", "Hi-Hat", "Closed Hi-Hat", "Crash", "Crash 2", "Ride", "China", "Cowbell"];
    let got = default_osu_lanes_with(&names, &HashSet::new(), &DrumSoundTable::default());
    use Hitsound::{Clap, Finish, Whistle};
    use SampleSet::{Drum, Soft};
    let (n, normal) = (Hitsound::Normal, SampleSet::Normal);
    let want = [
        lane(Drum, n, 0),
        lane(Soft, Clap, 0),
        lane(Drum, Clap, 0),
        lane(Drum, Clap, 2),
        lane(Drum, Finish, 2),
        lane(Drum, Finish, 0),
        lane(Soft, n, 0),
        lane(Drum, Whistle, 0),
        lane(Soft, Finish, 0),
        lane(normal, Finish, 0),
        lane(Soft, Finish, 2),
        lane(normal, Finish, 2),
        lane(normal, Whistle, 0),
    ];
    assert_eq!(got, want);
    // A hitsound another row plays is never given out.
    let taken = HashSet::from([lane(Drum, n, 0)]);
    assert_eq!(default_osu_lanes_with(&["Kick"], &taken, &DrumSoundTable::default()), [lane(Drum, n, 2)]);
}

fn choices(pairs: &[(&str, &str)]) -> std::collections::BTreeMap<String, String> {
    pairs.iter().map(|(k, v)| ((*k).to_string(), (*v).to_string())).collect()
}

#[test]
fn pinned_articulations_keep_the_family_even_when_the_first_slot_is_taken() {
    let table = DrumSoundTable::with_choices(&choices(&[("ride", "soft-hitwhistle"), ("ride-bell", "soft-hitwhistle"), ("china", "soft-hitfinish")]));
    let got = default_osu_lanes_with(&["Ride Bow", "Ride Bell", "Ride Crash", "Crash Left", "China"], &HashSet::new(), &table);
    for (i, index) in [0, 2, 3].into_iter().enumerate() {
        assert_eq!(got[i], lane(SampleSet::Soft, Hitsound::Whistle, index));
    }
    assert_eq!(got[4], lane(SampleSet::Soft, Hitsound::Finish, 2));
}

#[test]
fn the_users_defaults_change_what_rows_get() {
    let names = ["Kick", "Snare", "Ride", "China"];
    let table = DrumSoundTable::with_choices(&choices(&[("kick", "normal-hitnormal"), ("ride", "drum-hitwhistle")]));
    let got = default_osu_lanes_with(&names, &HashSet::new(), &table);
    assert_eq!(got[0], lane(SampleSet::Normal, Hitsound::Normal, 0), "the Kick takes the user's sound");
    assert_eq!(got[1], lane(SampleSet::Soft, Hitsound::Clap, 0), "the Snare keeps the owner's sound");
    assert_eq!(got[2], lane(SampleSet::Drum, Hitsound::Whistle, 0), "a pinned Ride takes its own sound");
    assert_eq!(got[3], lane(SampleSet::Soft, Hitsound::Finish, 0), "an automatic China follows the cymbal slots");
    // Unknown ids and values change nothing; a family slot cannot be automatic.
    let junk = DrumSoundTable::with_choices(&choices(&[("kick", AUTOMATIC), ("nope", "drum-hitclap"), ("snare", "drum-sliderslide")]));
    assert_eq!(junk, DrumSoundTable::default());
    assert!(is_valid_drum_sound_choice("ride", AUTOMATIC) && !is_valid_drum_sound_choice("kick", AUTOMATIC));
    assert_eq!(junk.sound("kick"), Some((SampleSet::Drum, Hitsound::Normal)));
}

fn row(name: &str, lane: Option<&str>) -> crate::drums::DrumRow {
    crate::drums::DrumRow {
        id: format!("id-{name}"),
        name: name.into(),
        lane: lane.map(str::to_string),
        slot: None,
        midi_note: Some(36),
        choke_group: None,
        input_note: None,
        midi_channel: None,
        strength: None,
        input_velocity: None,
        snap_divisor: None,
        muted: false,
        piece: None,
        kind: crate::drums::DrumKind::from_name(name),
        color: None,
    }
}

/// The user's own kick sound, and a saved map: a chosen Kick, a Snare without a lane and a Tom
/// on a `vst-drum-*` file.
fn kick_choice_and_saved_map() -> (DrumSoundTable, crate::drums::DrumMap) {
    let table = DrumSoundTable::with_choices(&choices(&[("kick", "normal-hitnormal")]));
    let map = crate::drums::DrumMap {
        id: "m".into(),
        name: "Saved".into(),
        rows: vec![row("Kick", Some("Skin|soft-hitwhistle")), row("Snare", None), row("Tom 1", Some("BeatmapFile|vst-drum-033-tom.wav"))],
        audio: Vec::new(),
    };
    (table, map)
}

#[test]
fn apply_keeps_chosen_rows_unless_replace_is_on() {
    let (table, map) = kick_choice_and_saved_map();
    let mut off = map.clone();
    assert_eq!(apply_drum_sound_defaults(&mut off, false, &table), 2);
    let lanes = |m: &crate::drums::DrumMap| m.rows.iter().map(|r| r.lane.clone().unwrap_or_default()).collect::<Vec<_>>();
    assert_eq!(lanes(&off), ["Skin|soft-hitwhistle", "Skin|soft-hitclap", "Skin|drum-hitclap"], "the user's Kick row is kept");
    let mut on = map;
    assert_eq!(apply_drum_sound_defaults(&mut on, true, &table), 3);
    assert_eq!(lanes(&on), ["Skin|normal-hitnormal", "Skin|soft-hitclap", "Skin|drum-hitclap"], "Replace overwrites it");
    // A kept row's hitsound is never given out again.
    let mut kept = crate::drums::DrumMap { rows: vec![row("Snare", Some("Skin|normal-hitnormal")), row("Kick", None)], ..on };
    apply_drum_sound_defaults(&mut kept, false, &table);
    assert_eq!(kept.rows[1].lane.as_deref(), Some("Skin|normal-hitnormal2"));
    assert_eq!(osu_lane_of_key("BeatmapFile|soft-hitclap3.wav"), Some(lane(SampleSet::Soft, Hitsound::Clap, 3)));
    assert_eq!(osu_lane_of_key("BeatmapFile|kick.wav"), None);
}

/// R-DRUM-DEFAULTS-FOLLOWUP: a closed difficulty's `vst-drum-*` row waits for its next open
/// (its notes move then); Replace off fills only rows without a lane.
#[test]
fn a_closed_difficulty_keeps_its_vst_drum_rows() {
    let (table, map) = kick_choice_and_saved_map();
    let lanes = |m: &crate::drums::DrumMap| m.rows.iter().map(|r| r.lane.clone().unwrap_or_default()).collect::<Vec<_>>();
    let mut off = map.clone();
    assert_eq!(apply_drum_sound_defaults_to_closed_difficulty(&mut off, false, &table), 1);
    assert_eq!(lanes(&off), ["Skin|soft-hitwhistle", "Skin|soft-hitclap", "BeatmapFile|vst-drum-033-tom.wav"]);
    let mut on = map;
    assert_eq!(apply_drum_sound_defaults_to_closed_difficulty(&mut on, true, &table), 2);
    assert_eq!(lanes(&on), ["Skin|normal-hitnormal", "Skin|soft-hitclap", "BeatmapFile|vst-drum-033-tom.wav"]);
}

#[test]
fn every_built_in_instrument_kit_gets_the_owners_sounds() {
    for &name in INSTRUMENT_KIT_PRESETS {
        for chokes in [false, true] {
            let mut n = 0;
            let map = drum_map_from_kit(name, &instrument_kit_by_name(name).unwrap(), chokes, &mut || {
                n += 1;
                format!("id-{n}")
            });
            let names: Vec<&str> = map.rows.iter().map(|r| r.name.as_str()).collect();
            let lanes = default_osu_lanes_with(&names, &HashSet::new(), &DrumSoundTable::default());
            assert_eq!(lanes.iter().collect::<HashSet<_>>().len(), lanes.len(), "{name}: every row has its own hitsound");
            let first = |family: DrumFamily| names.iter().position(|n| drum_family(n) == family).map(|i| lanes[i].clone());
            assert_eq!(first(DrumFamily::Kick), Some(lane(SampleSet::Drum, Hitsound::Normal, 0)), "{name}: kick");
            let snare = names.iter().position(|n| n.eq_ignore_ascii_case("snare")).unwrap();
            assert_eq!(lanes[snare], lane(SampleSet::Soft, Hitsound::Clap, 0), "{name}: snare");
            assert_eq!(first(DrumFamily::Tom), Some(lane(SampleSet::Drum, Hitsound::Clap, 0)), "{name}: first tom");
            let last_tom = names.iter().rposition(|n| drum_family(n) == DrumFamily::Tom).unwrap();
            assert_eq!(lanes[last_tom], lane(SampleSet::Drum, Hitsound::Finish, 0), "{name}: floor tom");
            let crash = names.iter().position(|n| n.to_ascii_lowercase().contains("crash")).unwrap();
            assert_eq!(lanes[crash], lane(SampleSet::Soft, Hitsound::Finish, 0), "{name}: crash");
            for (row, lane_got) in names.iter().zip(&lanes) {
                let family = drum_family(row);
                let sounds = DRUM_FAMILY_SOUNDS.iter().find(|(f, _)| *f == family).unwrap().1;
                let SampleIdentity::Standard { set, sound: Sound::Hit(sound), .. } = lane_got else { panic!("{row}: not an osu! hitsound") };
                assert!(sounds.contains(&(*set, *sound)), "{name}: {row} left its family");
            }
        }
    }
}

#[test]
fn hi_hats_and_cross_sticks_get_the_sounds_of_their_family() {
    let alone = |name: &str| default_osu_lanes_with(&[name], &HashSet::new(), &DrumSoundTable::default()).remove(0);
    let got = ["Tight Tip", "Closed Edge", "Cross Stick", "Reverse Crash"].map(|name| (name, drum_family(name), alone(name)));
    let want = [
        ("Tight Tip", DrumFamily::HiHat, lane(SampleSet::Drum, Hitsound::Whistle, 0)),
        ("Closed Edge", DrumFamily::HiHat, lane(SampleSet::Drum, Hitsound::Whistle, 0)),
        ("Cross Stick", DrumFamily::Snare, lane(SampleSet::Soft, Hitsound::Clap, 0)),
        ("Reverse Crash", DrumFamily::Cymbal, lane(SampleSet::Soft, Hitsound::Finish, 0)),
    ];
    assert_eq!(got, want);
}

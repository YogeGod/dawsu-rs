use super::*;

#[test]
fn index_1_is_a_slot_of_its_own_next_to_the_skin() {
    assert_eq!(lane_slot_stem("Skin|drum-hitnormal").as_deref(), Some("drum-hitnormal"));
    let one = lane_slot_stem("BeatmapFile|drum-hitnormal.wav").unwrap();
    assert_eq!(lane_slot_stem("Skin|drum-hitnormal1"), Some(one.clone()), "index 1 before its file is there");
    assert_eq!((stem_index(&one), stem_file(&one)), (Some(1), "drum-hitnormal"));
    assert_eq!(lane_slot_stem("BeatmapFile|drum-hitnormal2.wav").as_deref(), Some("drum-hitnormal2"));
    assert_eq!(
        (lane_slot_stem("BeatmapFile|kick1.wav").as_deref(), stem_file("kick1"), stem_file("drum-hitclap11")),
        (Some("kick1"), "kick1", "drum-hitclap11")
    );

    assert_eq!((stem_label(&one), stem_label("drum-hitnormal")), ("drum-hitnormal (index 1)".to_owned(), "drum-hitnormal".to_owned()));

    let mut used = std::collections::HashMap::new();
    assert_eq!(next_free_slot(&used, 1, 1), (SampleSet::Normal, Hitsound::Normal, 1), "a pack starts at 1");
    for (_, set) in SETS {
        for (_, sound) in SOUNDS {
            used.insert(format!("{set}-hit{sound}"), "Kick".to_owned());
        }
    }
    assert_eq!(next_free_slot(&used, 0, 1).2, 1, "after the skin's sounds comes 1, not 2");
    used.insert("normal-hitnormal2".to_owned(), "Snare".to_owned());
    assert_eq!(next_free_slot(&used, 1, 3), (SampleSet::Normal, Hitsound::Whistle, 1), "three rows need 1, 2 and 3 free");

    assert_eq!(stem_slot("soft-hitclap12"), Some((SampleSet::Soft, Hitsound::Clap, 12)));
    assert_eq!((stem_slot(&one), stem_slot("kick1")), (Some((SampleSet::Drum, Hitsound::Normal, 1)), None));
}

use super::*;

fn circle(t: i32, sound: i32, set: i32, add: i32, selected: bool) -> LiveHitObject {
    LiveHitObject {
        start_time_ms: t,
        end_time_ms: t,
        kind: LiveObjectKind::Circle,
        sound_type: sound,
        sample_set: set,
        addition_set: add,
        selected,
        edge_sounds: Vec::new(),
    }
}

#[test]
fn tracker_primes_silently_then_emits_only_changed_hitsounds_and_selections() {
    let mut tracker = LiveEditorTracker::new();
    let initial = vec![circle(1000, 0, 0, 0, false), circle(2000, 2, 1, 0, false)];

    // First ingest primes without emitting spurious edits or selection changes.
    let first = tracker.ingest("map-a.osu", initial.clone());
    assert!(first.is_empty());

    // Press R (Clap = 8) on object 0 + select object 0.
    let mut step2 = initial.clone();
    step2[0].sound_type = 8;
    step2[0].selected = true;
    let diff2 = tracker.ingest("map-a.osu", step2.clone());
    assert_eq!(diff2.beatmap_file, "map-a.osu");
    assert_eq!(diff2.hitsound_deltas.len(), 1);
    assert_eq!(diff2.hitsound_deltas[0].start_time_ms, 1000);
    assert_eq!(diff2.hitsound_deltas[0].sound_type, 8);
    assert_eq!(diff2.selection_changed.as_ref().unwrap().selected, vec![(1000, LiveObjectKind::Circle)]);

    // Unchanged poll emits nothing.
    assert!(tracker.ingest("map-a.osu", step2.clone()).is_empty());

    // Switching beatmap re-primes cleanly without emitting deltas.
    let map_b = vec![circle(500, 4, 2, 3, true)];
    assert!(tracker.ingest("map-b.osu", map_b).is_empty());
}

#[test]
fn tracker_detects_slider_edge_edits_and_survives_object_insertions() {
    let mut tracker = LiveEditorTracker::new();
    let slider = LiveHitObject {
        start_time_ms: 1000,
        end_time_ms: 1500,
        kind: LiveObjectKind::Slider,
        sound_type: 0,
        sample_set: 2,
        addition_set: 0,
        selected: false,
        edge_sounds: vec![LiveEdgeSound { sound_type: 2, sample_set: 2, addition_set: 0 }, LiveEdgeSound { sound_type: 0, sample_set: 0, addition_set: 0 }],
    };
    assert!(tracker.ingest("map.osu", vec![slider.clone()]).is_empty());

    // Insert a brand-new circle at 500 ms AND add Clap (8) to the slider tail edge!
    let mut edited_slider = slider.clone();
    edited_slider.edge_sounds[1].sound_type = 8;
    let diff = tracker.ingest("map.osu", vec![circle(500, 0, 0, 0, false), edited_slider]);
    assert_eq!(diff.hitsound_deltas.len(), 1);
    assert_eq!(diff.hitsound_deltas[0].kind, LiveObjectKind::Slider);
    assert_eq!(diff.hitsound_deltas[0].edge_sounds[1].sound_type, 8);
}

#[test]
fn valid_osu_beat_divisor_and_sample_set_reject_corrupt_values() {
    for ok in OSU_BEAT_DIVISORS {
        assert_eq!(valid_osu_beat_divisor(ok as i32), Some(ok));
    }
    for bad in [-1, 0, 5, 7, 10, 32, 999] {
        assert_eq!(valid_osu_beat_divisor(bad), None);
    }
    assert_eq!(validate_osu_sample_set(0), Some(0));
    assert_eq!(validate_osu_sample_set(1), Some(1));
    assert_eq!(validate_osu_sample_set(2), Some(2));
    assert_eq!(validate_osu_sample_set(3), Some(3));
    assert_eq!(validate_osu_sample_set(4), Some(1));
    assert_eq!(validate_osu_sample_set(-1), None);
    assert_eq!(validate_osu_sample_set(999999), None);
}

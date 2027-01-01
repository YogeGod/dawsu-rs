use super::*;

#[test]
fn a_keysound_project_is_read_back_whole_and_deleting_a_track_leaves_the_others() {
    let mut project = KeysoundProject::new("audio.mp3", "Artist - Song (Mapper) [Normal].osu");
    project.document.add_track("Lead Piano", 0, false);
    project.document.tracks[0].name = "Grand Piano".into();
    project.document.tracks[0].color = Some("#5ac8fa".into());
    project.document.tracks[0].notes.push(KeysoundNote {
        voice_id: None,
        start_ms: 1000.0,
        end_ms: 1500.0,
        pitch: 60,
        velocity: 100,
        muted: false,
        split_group: Some(7),
        color: Some("#e04545".into()),
    });
    project.document.bookmarks.push(Bookmark { time_ms: 1000.0, label: "Chorus".into() });

    let json = project.to_json().expect("serialize .dawsuks");
    assert!(json.contains("\"version\": 1"));
    assert!(json.contains("\"tracks\""));
    assert!(json.contains("\"target_difficulty\""));
    assert!(json.contains("\"export_settings\""));

    let loaded = KeysoundProject::from_json(&json).expect("deserialize .dawsuks");
    assert_eq!(loaded, project);

    // Deleting a track takes only that one.
    let mut doc = KeysoundDocument::default();
    let t1 = doc.add_track("Bass", 1, false);
    let t2 = doc.add_track("Drums", 9, true);
    assert_eq!(doc.tracks.len(), 2);
    assert!(doc.delete_track(t2).is_some());
    assert_eq!(doc.tracks.len(), 1);
    assert_eq!(doc.tracks[0].id, t1);
}

#[test]
fn notes_ring_under_the_sustain_pedal_and_switching_it_off_is_saved() {
    let mut track = KeysoundTrack::new(1, "Piano", 0, false);
    track.notes = vec![
        KeysoundNote::new(0.0, 200.0, 60, 100),     // held to pedal up
        KeysoundNote::new(100.0, 300.0, 62, 100),   // held, but struck again at 600
        KeysoundNote::new(600.0, 700.0, 62, 100),   // held to pedal up
        KeysoundNote::new(800.0, 1000.0, 64, 100),  // ends at pedal up: unchanged
        KeysoundNote::new(1100.0, 1200.0, 65, 100), // after the pedal: unchanged
        KeysoundNote::new(0.0, 50.0, 67, 100),      // released as the pedal goes down: unchanged
    ];
    track.sustain_spans = vec![SustainSpan { start_ms: 50.0, end_ms: 1000.0 }];
    assert_eq!(track.sounding_ends_ms(), vec![1000.0, 600.0, 1000.0, 1000.0, 1200.0, 50.0]);

    track.sustain_spans.clear();
    let own_ends: Vec<f64> = track.notes.iter().map(|n| n.end_ms).collect();
    assert_eq!(track.sounding_ends_ms(), own_ends);

    // With the switch off, notes stop at their own end.
    let mut doc = KeysoundDocument::default();
    doc.add_track("Piano", 2, false);
    let track = &mut doc.tracks[0];
    assert!(track.use_sustain_pedal, "the switch is on by default");
    track.notes = vec![KeysoundNote::new(0.0, 200.0, 60, 100), KeysoundNote::new(100.0, 300.0, 62, 100)];
    track.sustain_spans = vec![SustainSpan { start_ms: 50.0, end_ms: 1000.0 }];
    assert_eq!(track.sounding_ends_ms(), vec![1000.0, 1000.0]);

    track.use_sustain_pedal = false;
    assert_eq!(track.sounding_ends_ms(), vec![200.0, 300.0]);

    // Saved only when off, and older files load with it on.
    let mut track = KeysoundTrack::new(1, "Piano", 0, false);
    let on = serde_json::to_value(&track).unwrap();
    assert!(on.get("use_sustain_pedal").is_none(), "an on switch keeps saved files unchanged: {on}");
    let loaded: KeysoundTrack = serde_json::from_value(on).unwrap();
    assert!(loaded.use_sustain_pedal, "a file without the key loads with the pedal on");

    track.use_sustain_pedal = false;
    let off = serde_json::to_value(&track).unwrap();
    assert_eq!(off["use_sustain_pedal"], serde_json::json!(false));
    let loaded: KeysoundTrack = serde_json::from_value(off).unwrap();
    assert!(!loaded.use_sustain_pedal);
}

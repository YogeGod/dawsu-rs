//! Which `.dawsuks` versions are read, and which one a project is written in.

use dawsu_keysounding::{KeysoundProject, ProjectError};

/// What a build before performances wrote, letter for letter.
const FIRST: &str = r#"{
  "version": 1,
  "song_path": "audio.mp3",
  "target_difficulty": "Keysounds",
  "export_settings": {
    "velocity_buckets": 16,
    "duration_bucket_ms": 50.0,
    "sample_prefix": "ks",
    "sample_extension": "wav",
    "sync_tolerance_ms": 10.0,
    "target_version": "Keysounds",
    "flatten_chords": true
  },
  "tracks": [],
  "ticks_per_quarter": 480,
  "tempo_points": [
    {
      "tick": 0,
      "time_ms": 0.0,
      "us_per_quarter": 500000
    }
  ],
  "time_signatures": [
    {
      "time_ms": 0.0,
      "numerator": 4,
      "denominator": 4
    }
  ],
  "bookmarks": []
}"#;

#[test]
fn ordinary_keysounds_are_written_as_before() {
    assert_eq!(KeysoundProject::new("audio.mp3", "Keysounds").to_json().unwrap(), FIRST);
    assert_eq!(KeysoundProject::from_json(FIRST).unwrap().to_json().unwrap(), FIRST);
}

/// A newer file can hold anything else, so its version counts also when the rest cannot be read.
#[test]
fn a_newer_file_is_told_from_a_damaged_one() {
    for newer in [
        FIRST.replace("\"version\": 1", "\"version\": 99"),
        r#"{"version": 3, "tracks": "somewhere else"}"#.into(),
        r#"{"version": 5000000000, "tracks": []}"#.into(),
    ] {
        let error = KeysoundProject::from_json(&newer).unwrap_err();
        assert!(error.is_newer() && matches!(error, ProjectError::UnsupportedVersion { .. }), "{error}");
    }
    for damaged in ["", "{ damaged", "{}", "[]", r#"{"version": 1, "tracks": "x"}"#, r#"{"version": "1"}"#, &FIRST.replace("\"version\": 1", "\"version\": 0")]
    {
        assert!(!KeysoundProject::from_json(damaged).unwrap_err().is_newer(), "{damaged}");
    }
}

#[test]
fn repeated_voices_and_target_order_survive_and_removing_the_last_edit_restores_v1() {
    use dawsu_keysounding::KeysoundNote;
    use dawsu_keysounding::performance::{Assignment, Target};
    let mut project = KeysoundProject::new("", "Keysounds");
    let track_id = project.document.add_track("Strings", 0, false);
    for (id, onset, velocity) in [(12, 1000., 80), (7, 1012., 50)] {
        let mut note = KeysoundNote::new(onset, onset + 220., 60, velocity);
        note.voice_id = Some(id);
        project.document.tracks[0].notes.push(note);
    }
    let target = Target { difficulty: "Hard".into(), x: 64., column: 1, y: 192., time_ms: 1000., end_ms: None };
    project.document.assignments.push(Assignment { track_id, target, voices: vec![12, 7], keep_timing: true, anchor_ms: 1000. });
    let output = project.to_json().unwrap();
    let wrong = output.replacen("\"version\": 2", "\"version\": 1", 1);
    assert!(KeysoundProject::from_json(&wrong).is_err());
    let mut read = KeysoundProject::from_json(&output).unwrap();
    assert_eq!(read.version, 2);
    assert_eq!(read.document, project.document);
    read.document.assignments.clear();
    assert_eq!(KeysoundProject::from_json(&read.to_json().unwrap()).unwrap().version, 2);
    for note in &mut read.document.tracks[0].notes {
        note.voice_id = None;
    }
    assert_eq!(KeysoundProject::from_json(&read.to_json().unwrap()).unwrap().version, 1);
}

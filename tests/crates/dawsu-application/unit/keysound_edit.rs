use dawsu_test_support::Scratch;
use serde_json::json;

#[test]
fn split_nudge_and_velocity_adjust_actions_record_single_undo_steps() {
    let scratch = Scratch::new("ks-edit-actions");
    let mut app = crate::Application::headless_with_projects(scratch.path("data"));
    let tid = app.keysounds_add_track("Lead", None);
    app.keysounds_action(&json!({ "kind": "add_note", "trackId": tid, "startMs": 100.0, "endMs": 500.0, "pitch": 60, "velocity": 80 })).unwrap();
    app.keysounds_action(&json!({ "kind": "add_note", "trackId": tid, "startMs": 150.0, "endMs": 550.0, "pitch": 64, "velocity": 90 })).unwrap();

    app.keysounds_action(&json!({ "kind": "split_notes", "trackId": tid, "noteIndices": [0, 1], "splitMs": 300.0 })).unwrap();
    assert_eq!(app.keysound.keysounds.document.tracks[0].notes.len(), 4);

    app.keysounds_action(&json!({ "kind": "undo" })).unwrap();
    assert_eq!(app.keysound.keysounds.document.tracks[0].notes.len(), 2);

    app.keysounds_action(&json!({ "kind": "nudge_notes", "trackId": tid, "noteIndices": [0, 1], "deltaMs": 50.0 })).unwrap();
    assert_eq!(app.keysound.keysounds.document.tracks[0].notes[0].start_ms, 150.0);
    assert_eq!(app.keysound.keysounds.document.tracks[0].notes[1].start_ms, 200.0);

    app.keysounds_action(&json!({ "kind": "nudge_note_edges", "trackId": tid, "noteIndices": [0], "deltaStartMs": 0.0, "deltaEndMs": 100.0 })).unwrap();
    assert_eq!(app.keysound.keysounds.document.tracks[0].notes[0].end_ms, 650.0);

    app.keysounds_action(&json!({ "kind": "adjust_velocities", "trackId": tid, "noteIndices": [0, 1], "delta": -10 })).unwrap();
    assert_eq!(app.keysound.keysounds.document.tracks[0].notes[0].velocity, 70);
    assert_eq!(app.keysound.keysounds.document.tracks[0].notes[1].velocity, 80);
}

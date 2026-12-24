//! What you record goes to the view you play in, and only there.

use super::*;
use crate::midi_record::routing::Routes;
use dawsu_audio_instruments::MidiInputEvent;
use dawsu_hitsounding::drums::{DrumMap, DrumRow};
use dawsu_test_support::Scratch;

fn fixture(name: &str) -> (Scratch, Application) {
    let (scratch, _, mut app) = super::tests::setup_fixture(name, "0,500,4,1,0,100,1,0", "256,192,1000,1,0,0:0:0:0:\r\n", Application::headless_with_projects);
    app.reset_fresh_open_for_tests();
    (scratch, app)
}

fn press(app: &mut Application, time_ms: f64, pitch: u8) {
    app.keysound.midi_recorder.record_event(time_ms, MidiInputEvent::NoteOn { channel: 0, pitch, velocity: 100 });
}

fn record_button(app: &mut Application) -> crate::MidiRecordStatus {
    app.toggle_midi_recording(None, None, None).unwrap()
}

fn hits(app: &Application) -> usize {
    app.document().unwrap().composer.hitsounds().moments().iter().map(|m| m.hits().count()).sum()
}

/// The time and pitch of each keysound note.
fn notes(app: &Application) -> Vec<(f64, u8)> {
    app.keysound.keysounds.document.tracks.iter().flat_map(|t| &t.notes).map(|n| (n.start_ms, n.pitch)).collect()
}

/// A note that a lane plays without a drum map.
fn lane_note(app: &Application) -> u8 {
    let lanes = crate::midi_record::build_pitch_to_lane_map(&app.document().unwrap().composer, None);
    *lanes.keys().min().unwrap()
}

#[test]
fn a_take_in_keysounds_goes_only_to_the_track() {
    let (_scratch, mut app) = fixture("record-in-keysounds");
    handle(&mut app, &json!({ "kind": "add_track", "name": "Track 1" })).unwrap();
    app.set_keysounds_playback(true);
    let before = hits(&app);
    record_button(&mut app);
    for pitch in 60..=72 {
        press(&mut app, 500.0 + f64::from(pitch), pitch);
    }
    // Playback reads the notes again without another edit.
    app.playback.cached_listen_version = u64::MAX;
    let done = record_button(&mut app);
    assert_eq!(hits(&app), before, "{}", app.shell.status);
    assert_eq!(notes(&app).len(), 13);
    assert_eq!((done.committed_notes, done.keysounds), (13, true));
    assert_eq!(app.status(), "Recorded 13 notes.");
    assert_eq!(app.playback.cached_listen_version, app.document().unwrap().composer.listen_version, "playback has the new notes");
}

#[test]
fn a_take_in_hitsounds_leaves_the_track_alone() {
    let (_scratch, mut app) = fixture("record-in-hitsounds");
    handle(&mut app, &json!({ "kind": "add_track", "name": "Track 1" })).unwrap();
    let (before, pitch) = (hits(&app), lane_note(&app));
    record_button(&mut app);
    press(&mut app, 1125.0, pitch);
    let done = record_button(&mut app);
    assert_eq!(hits(&app), before + 1);
    assert!(notes(&app).is_empty());
    assert!(!done.keysounds);
    assert_eq!(app.status(), "Recorded 1 hit.");
}

#[test]
fn a_take_without_a_track_makes_one_and_one_undo_removes_both() {
    let (_scratch, mut app) = fixture("record-makes-track");
    app.set_keysounds_playback(true);
    record_button(&mut app);
    record_button(&mut app);
    assert!(app.keysound.keysounds.document.tracks.is_empty(), "an empty take makes no track");
    record_button(&mut app);
    press(&mut app, 1000.0, 60);
    press(&mut app, 1500.0, 64);
    record_button(&mut app);
    assert_eq!(app.keysound.keysounds.document.tracks.len(), 1);
    assert_eq!(notes(&app), [(1000.0, 60), (1500.0, 64)]);
    handle(&mut app, &json!({ "kind": "undo" })).unwrap();
    assert!(app.keysound.keysounds.document.tracks.is_empty());
}

#[test]
fn switching_the_view_while_recording_splits_the_take() {
    let (_scratch, mut app) = fixture("record-across-views");
    let (before, pitch) = (hits(&app), lane_note(&app));
    record_button(&mut app);
    press(&mut app, 1125.0, pitch);
    app.set_keysounds_playback(true);
    assert_eq!(app.status(), "Recorded 1 hit. Still recording.");
    let notices = app.take_notices();
    assert_eq!(
        notices.iter().map(|n| (n.title.as_str(), n.body.as_str(), n.stays)).collect::<Vec<_>>(),
        [("Recorded", "Recorded 1 hit. Still recording.", false)]
    );
    assert_eq!((hits(&app), notes(&app).len()), (before + 1, 0));
    assert!(app.tap_recording_armed());
    press(&mut app, 2000.0, 60);
    app.set_keysounds_playback(false);
    assert_eq!(app.status(), "Recorded 1 note. Still recording.");
    assert_eq!((hits(&app), notes(&app)), (before + 1, vec![(2000.0, 60)]));
    assert_eq!(record_button(&mut app).committed_notes, 0, "nothing lands twice");
    assert_eq!((hits(&app), notes(&app).len()), (before + 1, 1));
}

/// Drums with one note on two rows, so that the mapper has to pick a row first.
fn shared_drum_note(app: &mut Application) {
    let composer = &app.document().unwrap().composer;
    let lanes: Vec<_> = composer.lanes.iter().take(3).cloned().collect();
    assert_eq!(lanes.len(), 3, "two rows and one that is neither");
    let row = |id: usize| DrumRow {
        id: format!("row{id}"),
        name: format!("Row {id}"),
        lane: Some(crate::project::lane_key(&lanes[id])),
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
        kind: dawsu_hitsounding::drums::DrumKind::from_name("Snare"),
        color: None,
    };
    let kit = DrumMap { id: "kit".into(), name: "Kit".into(), rows: vec![row(0), row(1)], audio: Vec::new() };
    let routes = Routes::new(composer, Some(&kit));
    app.editor_view.drum_inputs = Some((app.document_generation(), routes));
    app.editor_view.drum_row_groups = Some(Default::default());
    app.set_active_lane(2);
}

fn tap(app: &mut Application, time_ms: f64) {
    let lane = app.document().unwrap().composer.lanes[2].clone();
    app.keysound.tap_recorded_hits.push(crate::midi_record::RecordedTap { time_ms, lane, volume: 70, strike: None });
}

#[test]
fn a_shared_drum_note_does_not_refuse_a_take_in_keysounds() {
    let (_scratch, mut app) = fixture("record-shared-note");
    shared_drum_note(&mut app);
    app.set_keysounds_playback(true);
    let before = hits(&app);
    record_button(&mut app);
    press(&mut app, 1000.0, 36);
    assert_eq!(record_button(&mut app).committed_notes, 1);
    assert_eq!((hits(&app), notes(&app)), (before, vec![(1000.0, 36)]));
}

#[test]
fn a_drum_take_that_needs_a_row_waits_while_keysounds_shows() {
    let (_scratch, mut app) = fixture("record-waits-for-row");
    shared_drum_note(&mut app);
    let before = hits(&app);
    record_button(&mut app);
    press(&mut app, 1125.0, 36);
    tap(&mut app, 1500.0);
    app.set_keysounds_playback(true);
    assert!(app.take_error().is_some_and(|error| error.contains("shared MIDI note 36")));
    app.set_keysounds_playback(true);
    assert_eq!(app.error(), None, "the next frame does not try again");
    assert_eq!((hits(&app), notes(&app).len(), app.tap_recorded_count()), (before, 0, 1));

    // A note played here is for the track. The drum note still waits for its row.
    press(&mut app, 2000.0, 60);
    app.set_keysounds_playback(false);
    assert_eq!((hits(&app), notes(&app)), (before, vec![(2000.0, 60)]));
    app.set_active_lane(0);
    assert_eq!(record_button(&mut app).committed_notes, 2, "the drum note and the tap");
    assert_eq!((hits(&app), notes(&app).len()), (before + 2, 1));
}

#[test]
fn stopping_in_keysounds_puts_the_notes_in_the_track_and_the_taps_on_their_lanes_later() {
    let (_scratch, mut app) = fixture("record-stops-in-keysounds");
    shared_drum_note(&mut app);
    let before = hits(&app);
    record_button(&mut app);
    press(&mut app, 1125.0, 36);
    tap(&mut app, 1500.0);
    app.set_keysounds_playback(true);
    app.clear_error();
    assert_eq!(record_button(&mut app).committed_notes, 1);
    assert_eq!((hits(&app), notes(&app)), (before, vec![(1125.0, 36)]), "no hits on lanes that are not on the screen");
    // Another recording here does not drop the tap.
    record_button(&mut app);
    record_button(&mut app);
    app.set_keysounds_playback(false);
    assert_eq!((hits(&app), app.tap_recorded_count()), (before + 1, 0));
    assert_eq!(app.status(), "Recorded 1 hit.");
}

#[test]
fn the_help_for_tap_recording_names_the_keys() {
    let (_scratch, mut app) = fixture("record-help");
    app.toggle_tap_recording().unwrap();
    assert_eq!(app.status(), "Tap recording armed. Press Space and tap A–; (Esc or Stop to finish).");
    app.toggle_tap_recording().unwrap();
    if record_button(&mut app).port_name.is_none() {
        assert_eq!(app.status(), "Tap recording armed. Press Space and tap A–; (Esc or Stop to finish).");
    }
}

use super::*;
use dawsu_editor::tempo::TempoMap;
use dawsu_hitsounding::{Decompiled, decompile};
use dawsu_osu_format::OsuFile;

/// A map at 120 BPM with these hit objects.
fn composer_with(objects: &str) -> Composer {
    let map = format!("osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n{objects}");
    let Decompiled::Done(hitsounds) = decompile(&OsuFile::read(map.into_bytes()).file, &[], &|| false, &mut |_, _| {}) else {
        panic!("minimal osu file must decompile");
    };
    let mut composer = Composer::new(hitsounds);
    composer.tempo = TempoMap::new(vec![dawsu_editor::tempo::TimingSection { start: SongTime::from_ms(0.0), beat_length_ms: 500.0, beats_per_bar: 4 }]);
    composer
}

#[test]
fn simulated_midi_recording_quantizes_commits_one_undo_step_and_captures_keysounds() {
    let mut composer = composer_with("256,192,1000,1,0,0:0:0:0:\n");

    let mut rec = MidiRecorder::new();
    rec.arm(None).unwrap();
    assert!(rec.armed);
    // 120 BPM = 500 ms/beat; 1/4 snap = 125 ms. 1120 ms snaps to 1125 ms.
    rec.record_event(1120.0, MidiInputEvent::NoteOn { channel: 9, pitch: 36, velocity: 100 });
    rec.record_event(1490.0, MidiInputEvent::NoteOn { channel: 9, pitch: 38, velocity: 80 });
    // Velocity 0 NoteOn is ignored as NoteOff.
    rec.record_event(1600.0, MidiInputEvent::NoteOn { channel: 9, pitch: 36, velocity: 0 });

    let captured = rec.disarm_with_snapshot(None, 1600.0, false, 1.0);
    assert!(!rec.armed);
    assert_eq!(captured.len(), 2);

    let before = composer.hitsounds().moments().len();
    let added = record_notes(&captured, &mut composer, None, Some(4), None).unwrap();
    assert_eq!(added, 2);
    assert_eq!(composer.hitsounds().moments().len(), before + 2);
    let times: Vec<f64> = composer.hitsounds().moments().iter().map(|m| m.time().ms()).collect();
    assert!(times.iter().any(|t| (*t - 1125.0).abs() < 1e-6));
    assert!(times.iter().any(|t| (*t - 1500.0).abs() < 1e-6));

    composer.undo();
    assert_eq!(composer.hitsounds().moments().len(), before);

    // Also commits pitched notes to a KeysoundProject track.
    let mut ks = KeysoundProject::new("audio.mp3", "Keysounds");
    let tid = ks.document.add_track("Piano", 0, false);
    assert_eq!(commit_to_keysounds(&captured, &mut ks, tid, 200.0), 2);
    assert_eq!(ks.document.tracks[0].notes.len(), 2);
}

#[test]
fn hardware_input_queues_before_waking_the_editor_without_waiting_for_a_poll() {
    let mut app = crate::Application::headless();
    let (tx, rx) = mpsc::channel();
    let (wake, ready) = mpsc::channel();
    app.set_live_sync_wake(std::sync::Arc::new(move || {
        wake.send(()).unwrap();
    }));
    let callback = app.keysound.midi_recorder.listener.input_callback(tx);
    for event in [MidiInputEvent::NoteOn { channel: 9, pitch: 36, velocity: 68 }, MidiInputEvent::NoteOff { channel: 9, pitch: 36 }] {
        let received_at = Instant::now();
        callback(TimestampedMidiEvent { received_at, event });
        assert_eq!(ready.try_recv(), Ok(()), "the next frame should be requested immediately");
        let queued = rx.try_recv().unwrap();
        assert_eq!(queued.received_at, received_at);
        assert_eq!(queued.event, event);
    }
    drop(rx);
    callback(TimestampedMidiEvent { received_at: Instant::now(), event: MidiInputEvent::NoteOff { channel: 9, pitch: 36 } });
    assert!(ready.try_recv().is_err());
}

#[test]
fn poll_preserves_distinct_capture_timestamps_and_disarm_drains_tail() {
    use std::time::Duration;

    let (tx, rx) = mpsc::channel();
    let mut rec = MidiRecorder::new();
    rec.armed = true;
    rec.listener.attach_test_receiver(rx);

    let poll_now = Instant::now();
    // Two hits arrived 80 ms and 20 ms BEFORE this poll at song time 1000 ms (1.0x speed).
    tx.send(TimestampedMidiEvent { received_at: poll_now - Duration::from_millis(80), event: MidiInputEvent::NoteOn { channel: 0, pitch: 60, velocity: 100 } })
        .unwrap();
    tx.send(TimestampedMidiEvent { received_at: poll_now - Duration::from_millis(20), event: MidiInputEvent::NoteOn { channel: 0, pitch: 64, velocity: 95 } })
        .unwrap();

    let drained = rec.poll_with_snapshot(None, 1000.0, true, 1.0, poll_now);
    assert_eq!(drained.len(), 2);

    // A final hit arrives right before disarming with no intermediate poll.
    tx.send(TimestampedMidiEvent { received_at: Instant::now(), event: MidiInputEvent::NoteOn { channel: 0, pitch: 67, velocity: 110 } }).unwrap();

    let notes = rec.disarm_with_snapshot(None, 1050.0, true, 1.0);
    assert_eq!(notes.len(), 3, "final queued hit must be drained before closing port");
    assert!((notes[0].time_ms - 920.0).abs() < 2.0, "got {}", notes[0].time_ms);
    assert!((notes[1].time_ms - 980.0).abs() < 2.0, "got {}", notes[1].time_ms);
    assert!((notes[2].time_ms - 1050.0).abs() < 25.0, "got {}", notes[2].time_ms);
    assert!(notes[1].time_ms - notes[0].time_ms > 50.0, "burst timestamps must stay distinct");
}

#[test]
fn keyboard_taps_snap_deduplicate_and_commit_in_one_undo_step() {
    let mut composer = composer_with("256,192,1000,1,0,0:0:0:0:\n");
    composer.snap_enabled = true;
    composer.spacing = SnapSpacing::fraction(4).unwrap();

    let lane_a = composer.lanes[0].clone();
    let lane_b = composer.lanes[1].clone();
    let before = composer.hitsounds().moments().len();
    let taps = vec![
        RecordedTap { strike: None, time_ms: 1122.0, lane: lane_a.clone(), volume: 80 },
        // Duplicate within 2 ms of the snapped 1125 ms tap on the same lane -> deduplicated.
        RecordedTap { strike: None, time_ms: 1126.0, lane: lane_a.clone(), volume: 80 },
        RecordedTap { strike: None, time_ms: 1495.0, lane: lane_b.clone(), volume: 65 },
    ];
    let added = record_taps(&taps, &mut composer, None).unwrap();
    assert_eq!(added, 2);
    assert_eq!(composer.hitsounds().moments().len(), before + 2);
    let moments = composer.hitsounds().moments();
    let m1 = moments.iter().find(|m| (m.time().ms() - 1125.0).abs() < 1e-6).unwrap();
    assert!(m1.has_hit(&lane_a));
    assert_eq!(m1.hit_volume(&lane_a), 80);
    let m2 = moments.iter().find(|m| (m.time().ms() - 1500.0).abs() < 1e-6).unwrap();
    assert!(m2.has_hit(&lane_b));
    assert_eq!(m2.hit_volume(&lane_b), 65);

    // One Undo step removes every tapped hit together.
    composer.undo();
    assert_eq!(composer.hitsounds().moments().len(), before);
}

#[test]
fn unarmed_persistent_listener_feeds_retrospective_note_durations_and_recovers_on_unplug() {
    use dawsu_audio::{AudioClockDll, monotonic_rel_ns};
    use std::time::Duration;

    let (tx, rx) = mpsc::channel();
    let mut rec = MidiRecorder::new();
    rec.listener.attach_test_receiver(rx);
    rec.arm(None).unwrap();
    rec.disarm_with_snapshot(None, 0.0, false, 1.0);
    assert!(!rec.armed);
    assert!(rec.listener.is_connected());

    let mut dll = AudioClockDll::new(0.1);
    let base_now = Instant::now();
    let snap = dll.update(monotonic_rel_ns(base_now), 512, 48_000, 1000.0, 1.0, true);

    tx.send(TimestampedMidiEvent { received_at: base_now + Duration::from_millis(20), event: MidiInputEvent::NoteOn { channel: 0, pitch: 36, velocity: 110 } })
        .unwrap();
    tx.send(TimestampedMidiEvent { received_at: base_now + Duration::from_millis(160), event: MidiInputEvent::NoteOff { channel: 0, pitch: 36 } }).unwrap();

    let drained = rec.poll_with_snapshot(Some(snap), 1000.0, true, 1.0, base_now + Duration::from_millis(180));
    assert_eq!(drained.len(), 2);
    assert_eq!(rec.retrospective.midi.len(), 1);

    // Hot-unplug recovers cleanly without panicking.
    drop(tx);
    assert!(rec.poll_with_snapshot(Some(snap), 1200.0, true, 1.0, Instant::now()).is_empty());
    assert!(!rec.listener.is_connected());
    assert!(rec.listener.last_error.is_some());

    let (notes, taps) = rec.take_retrospective();
    assert_eq!(notes.len(), 1);
    assert!(taps.is_empty());
    assert!((notes[0].time_ms - 1020.0).abs() < 1.0);
    let dur = notes[0].duration_ms.expect("NoteOff duration recorded");
    assert!((dur - 140.0).abs() < 1.0, "got dur={dur}");

    // Commits into KeysoundProject preserving captured NoteOff duration.
    let mut ks = KeysoundProject::new("audio.mp3", "Keysounds");
    let tid = ks.document.add_track("Lead", 0, false);
    assert_eq!(commit_to_keysounds(&notes, &mut ks, tid, 200.0), 1);
    assert!((ks.document.tracks[0].notes[0].duration_ms() - 140.0).abs() < 1.0);
}

#[test]
fn commit_retrospective_merges_midi_and_keyboard_taps_in_one_undo_step() {
    let mut composer = composer_with("256,192,1000,1,0,0:0:0:0:\n");
    composer.snap_enabled = true;
    composer.spacing = SnapSpacing::fraction(4).unwrap();

    let before = composer.hitsounds().moments().len();
    let notes = vec![RecordedMidiNote { time_ms: 1122.0, pitch: 36, velocity: 100, channel: 9, duration_ms: Some(150.0) }];
    let taps = vec![RecordedTap { strike: None, time_ms: 1498.0, lane: composer.lanes[1].clone(), volume: 75 }];
    let committed = record_retrospective(&notes, &taps, &mut composer, None, None, None).unwrap();
    assert_eq!(committed, 2);
    assert_eq!(composer.hitsounds().moments().len(), before + 2);

    composer.undo();
    assert_eq!(composer.hitsounds().moments().len(), before);
}

#[test]
fn recording_in_snap_mode_objects_lands_on_the_closest_object() {
    // Snap mode Objects: recorded MIDI notes and taps land on a hit object, never on a grid line.
    let fresh = || {
        let mut composer = composer_with("256,192,1000,1,0,0:0:0:0:\n256,192,1270,1,0,0:0:0:0:\n");
        composer.snap_enabled = true;
        composer.spacing = SnapSpacing::fraction(4).unwrap();
        composer.snap_mode = dawsu_editor::tempo::SnapMode::Objects;
        composer
    };
    let times = |composer: &Composer| -> Vec<f64> { composer.hitsounds().moments().iter().map(|m| m.time().ms()).collect() };
    // 1180 ms: the closest grid line is 1125 ms, the closest object 1270 ms.
    let note = vec![RecordedMidiNote { time_ms: 1180.0, pitch: 36, velocity: 100, channel: 9, duration_ms: None }];

    let mut composer = fresh();
    assert_eq!(record_notes(&note, &mut composer, None, Some(4), None).unwrap(), 1);
    assert_eq!(times(&composer), [1000.0, 1270.0], "Record MIDI lands on the closest object, no new moment");

    let mut composer = fresh();
    let tap = vec![RecordedTap { strike: None, time_ms: 1180.0, lane: composer.lanes[1].clone(), volume: 75 }];
    assert_eq!(record_retrospective(&note, &tap, &mut composer, None, Some(4), None).unwrap(), 2);
    assert_eq!(times(&composer), [1000.0, 1270.0], "a captured note and tap land on the closest object, no new moment");
}

/// A recorder in a running recording with a key held since 1000 ms, and the moment it was pressed.
fn held_key() -> (MidiRecorder, mpsc::Sender<TimestampedMidiEvent>, Instant) {
    let (tx, rx) = mpsc::channel();
    let mut rec = MidiRecorder::new();
    rec.armed = true;
    rec.listener.attach_test_receiver(rx);
    let pressed = Instant::now();
    tx.send(TimestampedMidiEvent { received_at: pressed, event: MidiInputEvent::NoteOn { channel: 0, pitch: 60, velocity: 100 } }).unwrap();
    rec.poll_with_snapshot(None, 1000.0, true, 1.0, pressed);
    (rec, tx, pressed)
}

type Spans = Vec<(f64, f64)>;

/// Start and end of the notes once they are in a track.
fn in_track(notes: &[RecordedMidiNote]) -> Spans {
    let mut project = KeysoundProject::new("audio.mp3", "Keysounds");
    let track = project.document.add_track("Lead", 0, false);
    commit_to_keysounds(notes, &mut project, track, 200.0);
    project.document.tracks[0].notes.iter().map(|n| (n.start_ms, n.end_ms)).collect()
}

/// The key is held, playback stops and then stands at `stopped_at_ms`, the key comes up, the recording ends.
/// The recorded notes and the ones kept for Capture.
fn stop_before_the_key_comes_up(stopped_at_ms: f64) -> (Spans, Spans) {
    use std::time::Duration;

    let (mut rec, tx, pressed) = held_key();
    rec.poll_with_snapshot(None, 2990.0, true, 1.0, pressed + Duration::from_millis(1990));
    rec.poll_with_snapshot(None, stopped_at_ms, false, 1.0, pressed + Duration::from_millis(2000));
    let released = pressed + Duration::from_millis(2500);
    tx.send(TimestampedMidiEvent { received_at: released, event: MidiInputEvent::NoteOff { channel: 0, pitch: 60 } }).unwrap();
    rec.poll_with_snapshot(None, stopped_at_ms, false, 1.0, released);
    let recorded = rec.disarm_with_snapshot(None, stopped_at_ms, false, 1.0);
    (in_track(&recorded), in_track(&rec.take_retrospective().0))
}

#[test]
fn a_held_note_lasts_until_playback_stops() {
    assert_eq!(stop_before_the_key_comes_up(3000.0), (vec![(1000.0, 3000.0)], vec![(1000.0, 3000.0)]));
}

#[test]
fn a_held_note_lasts_until_a_stop_that_jumps_to_the_start() {
    assert_eq!(stop_before_the_key_comes_up(0.0), (vec![(1000.0, 2990.0)], vec![(1000.0, 2990.0)]));
}

#[test]
fn a_note_held_while_the_recording_ends_lasts_until_then() {
    let (mut rec, _tx, _) = held_key();
    assert_eq!(in_track(&rec.disarm_with_snapshot(None, 2500.0, true, 1.0)), [(1000.0, 2500.0)]);
}

#[test]
fn a_held_note_lasts_until_the_loop_jumps_back() {
    use std::time::Duration;

    let (mut rec, tx, pressed) = held_key();
    rec.poll_with_snapshot(None, 2990.0, true, 1.0, pressed + Duration::from_millis(1990));
    rec.poll_with_snapshot(None, 1010.0, true, 1.0, pressed + Duration::from_millis(2010));
    let released = pressed + Duration::from_millis(2200);
    tx.send(TimestampedMidiEvent { received_at: released, event: MidiInputEvent::NoteOff { channel: 0, pitch: 60 } }).unwrap();
    rec.poll_with_snapshot(None, 1200.0, true, 1.0, released);
    assert_eq!(in_track(&rec.disarm_with_snapshot(None, 1300.0, true, 1.0)), [(1000.0, 2990.0)]);
    assert_eq!(in_track(&rec.take_retrospective().0), [(1000.0, 2990.0)]);
}

#[test]
fn a_held_note_lasts_until_the_view_changes() {
    use std::time::Duration;

    let (mut rec, tx, pressed) = held_key();
    // Polled ahead of the real time, so that no time passes until the view changes.
    let changed = pressed + Duration::from_secs(60);
    rec.poll_with_snapshot(None, 2500.0, true, 1.0, changed);
    assert_eq!(in_track(&rec.take_so_far(true).0), [(1000.0, 2500.0)]);

    let released = changed + Duration::from_millis(200);
    tx.send(TimestampedMidiEvent { received_at: released, event: MidiInputEvent::NoteOff { channel: 0, pitch: 60 } }).unwrap();
    rec.poll_with_snapshot(None, 2700.0, true, 1.0, released);
    assert!(rec.disarm_with_snapshot(None, 2800.0, true, 1.0).is_empty(), "the release changes nothing");
    assert_eq!(in_track(&rec.take_retrospective().0), [(1000.0, 2500.0)]);
}

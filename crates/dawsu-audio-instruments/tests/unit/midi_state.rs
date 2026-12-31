use super::*;

#[test]
fn refcounted_notes_stay_active_until_matching_note_off() {
    let mut tracker = MidiStateTracker::new();
    tracker.track_event(0x90, 60, 100);
    tracker.track_event(0x90, 60, 110);
    assert!(tracker.is_note_active(0, 60));
    assert_eq!(tracker.active_note_count(), 1);

    // First Note Off decrements refcount from 2 to 1; pitch remains active.
    tracker.track_event(0x80, 60, 0);
    assert!(tracker.is_note_active(0, 60));

    // Second Note Off clears active note.
    tracker.track_event(0x90, 60, 0);
    assert!(!tracker.is_note_active(0, 60));
    assert_eq!(tracker.active_note_count(), 0);
}

#[test]
fn flush_emits_pedal_off_explicit_note_offs_and_cc120_123() {
    let mut tracker = MidiStateTracker::new();
    tracker.track_event(0xB0, 64, 127);
    tracker.track_event(0x90, 60, 90);
    tracker.track_event(0x90, 64, 95);
    tracker.track_event(0x90, 67, 100);
    assert!(tracker.is_sustain_held(0));
    assert_eq!(tracker.active_note_count(), 3);

    let mut out = Vec::new();
    tracker.flush_all_notes(0, &mut out, 64);

    assert!(!tracker.is_sustain_held(0));
    assert_eq!(tracker.active_note_count(), 0);
    assert_eq!(out[0].status, 0xB0);
    assert_eq!((out[0].data1, out[0].data2), (64, 0));
    let note_offs: Vec<u8> = out.iter().filter(|e| e.status == 0x80).map(|e| e.data1).collect();
    assert_eq!(note_offs, vec![60, 64, 67]);
    assert_eq!(out.iter().filter(|e| e.status == 0xB0 && e.data1 == 123).count(), 1);
    assert_eq!(out.iter().filter(|e| e.status == 0xB0 && e.data1 == 120).count(), 1);
}

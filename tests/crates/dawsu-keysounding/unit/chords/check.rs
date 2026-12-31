use super::*;
use crate::model::{KeysoundNote, KeysoundTrack};

fn map(objects: &[u32]) -> OsuFile {
    let mut text = String::from("osu file format v14\n[General]\nMode:0\n[HitObjects]\n");
    for t in objects {
        text.push_str(&format!("256,192,{t},1,0,0:0:0:0:\n"));
    }
    OsuFile::read(text.into_bytes()).file
}

fn doc_with(notes: &[(f64, u8)]) -> KeysoundDocument {
    let mut doc = KeysoundDocument::default();
    let mut track = KeysoundTrack::new(1, "Piano", 0, false);
    for &(start, pitch) in notes {
        track.notes.push(KeysoundNote::new(start, start + 200.0, pitch, 100));
    }
    doc.tracks.push(track);
    doc
}

#[test]
fn a_chord_note_1_ms_off_the_snap_is_listed_with_its_time() {
    let osu = map(&[1000, 2000]);
    let doc = doc_with(&[(1000.0, 60), (1001.0, 64), (1000.0, 67), (1998.0, 72)]);
    let checks = check_chords(&doc, &osu, 10.0);
    let off: Vec<&ChordCheck> = checks.iter().filter(|c| c.kind == ChordCheckKind::OffSnap).collect();
    assert_eq!(off.len(), 2, "{checks:?}");
    assert_eq!((off[0].time_ms, off[0].object_time_ms, off[0].offset_ms, off[0].pitch), (1001.0, 1000.0, 1, 64));
    assert_eq!(off[0].note_indices, vec![1]);
    assert_eq!((off[1].time_ms, off[1].offset_ms), (1998.0, -2));
    assert_eq!(off[1].pitch, 72);
}

#[test]
fn notes_on_the_object_or_far_from_it_are_not_off_snap() {
    let osu = map(&[1000, 2000]);
    // Exact, sub-ms float noise, a 5 ms strum voice and a note near no object.
    let doc = doc_with(&[(1000.0, 60), (1000.3, 64), (2005.0, 67), (3000.0, 60)]);
    assert!(check_chords(&doc, &osu, 10.0).is_empty());
}

#[test]
fn on_beat_notes_with_fractional_times_are_not_off_snap() {
    // 180 BPM beats at 666.667 and 1333.333 ms; osu! stores the objects truncated or rounded.
    let osu = map(&[666, 1333, 2000]);
    let doc = doc_with(&[(666.667, 60), (1333.333, 64), (1332.6, 67), (2000.999, 72)]);
    assert!(check_chords(&doc, &osu, 10.0).is_empty(), "{:?}", check_chords(&doc, &osu, 10.0));
    // A full 1.667 ms off is drift, reported as 2 ms.
    let drifted = doc_with(&[(667.667, 60)]);
    let checks = check_chords(&drifted, &osu, 10.0);
    assert_eq!((checks.len(), checks[0].offset_ms), (1, 2));
}

#[test]
fn the_same_sound_twice_in_one_chord_is_listed() {
    let osu = map(&[1000, 2000]);
    let doc = doc_with(&[(1000.0, 60), (1000.0, 64), (1000.0, 60), (2000.0, 60), (2000.0, 64)]);
    let checks = check_chords(&doc, &osu, 10.0);
    assert_eq!(checks.len(), 1, "{checks:?}");
    let doubled = &checks[0];
    assert_eq!(doubled.kind, ChordCheckKind::DoubledSound);
    assert_eq!((doubled.time_ms, doubled.pitch, doubled.track_id), (1000.0, 60, 1));
    assert_eq!(doubled.note_indices, vec![0, 2]);
}

#[test]
fn muted_notes_and_silent_tracks_are_skipped_and_nothing_is_changed() {
    let osu = map(&[1000]);
    let mut doc = doc_with(&[(1001.0, 60), (1000.0, 60)]);
    doc.tracks[0].notes[0].muted = true;
    let mut other = KeysoundTrack::new(2, "Muted", 1, false);
    other.muted = true;
    other.notes.push(KeysoundNote::new(1002.0, 1200.0, 62, 100));
    doc.tracks.push(other);
    let before = doc.clone();
    assert!(check_chords(&doc, &osu, 10.0).is_empty());
    assert_eq!(doc, before, "the check is report only");
}

#[test]
fn the_same_pitch_on_two_tracks_is_not_doubled() {
    let osu = map(&[1000]);
    let mut doc = doc_with(&[(1000.0, 60)]);
    let mut strings = KeysoundTrack::new(2, "Strings", 1, false);
    strings.notes.push(KeysoundNote::new(1000.0, 1200.0, 60, 100));
    doc.tracks.push(strings);
    assert!(check_chords(&doc, &osu, 10.0).is_empty());
}

use super::*;
use crate::model::{KeysoundNote, KeysoundTrack};

#[test]
fn detects_and_resolves_chords_without_storyboard() {
    let osu = OsuFile::read(b"osu file format v14\n[General]\nMode:0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n256,192,2000,1,0,0:0:0:0:\n".to_vec()).file;
    let mut doc = KeysoundDocument::default();
    let mut track = KeysoundTrack::new(1, "Piano", 0, false);
    track.notes.push(KeysoundNote::new(1000.0, 1200.0, 60, 100));
    track.notes.push(KeysoundNote::new(1000.0, 1200.0, 64, 100));
    track.notes.push(KeysoundNote::new(1000.0, 1200.0, 67, 100));
    track.notes.push(KeysoundNote::new(2000.0, 2200.0, 60, 100));
    track.notes.push(KeysoundNote::new(2000.0, 2200.0, 64, 100));
    track.notes.push(KeysoundNote::new(2000.0, 2200.0, 67, 100));
    doc.tracks.push(track);

    let conflicts = detect_chords(&doc, &osu, 10.0);
    assert_eq!(conflicts.len(), 2);
    assert_eq!(conflicts[0].suggested_name, "chord_c4_e4_g4");
    assert_eq!(conflicts[0].suggested_name, conflicts[1].suggested_name);

    let count = resolve_all_chords(&mut doc, &osu, 10.0, ChordResolution::FlattenPolyphonic);
    assert_eq!(count, 2);
    assert_eq!(detect_chords(&doc, &osu, 10.0).len(), 0);
    // Both chords share the same deduplicated split_group ID.
    assert_eq!(doc.tracks[0].notes[0].split_group, doc.tracks[0].notes[3].split_group);
}

#[test]
fn mania_simultaneous_columns_are_not_flagged_or_muted() {
    // 4K osu!mania beatmap with 3 simultaneous objects at 1000 ms and 2 at 2000 ms.
    let osu = OsuFile::read(
        b"osu file format v14\n[General]\nMode:3\n[Difficulty]\nCircleSize:4\n[HitObjects]\n\
              64,192,1000,1,0,0:0:0:0:\n\
              192,192,1000,1,0,0:0:0:0:\n\
              320,192,1000,1,0,0:0:0:0:\n\
              64,192,2000,1,0,0:0:0:0:\n\
              192,192,2000,1,0,0:0:0:0:\n"
            .to_vec(),
    )
    .file;
    let mut doc = KeysoundDocument::default();
    let mut track = KeysoundTrack::new(1, "Piano", 0, false);
    // 3 voices for 3 simultaneous mania columns -> 0 conflicts!
    track.notes.push(KeysoundNote::new(1000.0, 1200.0, 60, 100));
    track.notes.push(KeysoundNote::new(1000.0, 1200.0, 64, 100));
    track.notes.push(KeysoundNote::new(1000.0, 1200.0, 67, 100));
    // 4 voices for 2 simultaneous mania columns -> top voice keeps col 1, other 3 share col 2.
    track.notes.push(KeysoundNote::new(2000.0, 2200.0, 60, 100));
    track.notes.push(KeysoundNote::new(2000.0, 2200.0, 64, 100));
    track.notes.push(KeysoundNote::new(2000.0, 2200.0, 67, 100));
    track.notes.push(KeysoundNote::new(2000.0, 2200.0, 72, 100));
    doc.tracks.push(track);

    let conflicts = detect_chords(&doc, &osu, 10.0);
    assert_eq!(conflicts.len(), 1, "only the 2000 ms overflow should conflict");
    assert_eq!(conflicts[0].time_ms, 2000.0);
    assert!(!conflicts[0].pitches.contains(&72), "top playable mania voice stays independent");

    let resolved = resolve_all_chords(&mut doc, &osu, 10.0, ChordResolution::TopNoteOnly);
    assert_eq!(resolved, 1);
    // All 3 notes at 1000 ms remain unmuted; 2 playable voices remain unmuted at 2000 ms (72 and 67).
    let unmuted_at_1000: Vec<u8> = doc.tracks[0].notes.iter().filter(|n| n.start_ms == 1000.0 && !n.muted).map(|n| n.pitch).collect();
    let unmuted_at_2000: Vec<u8> = doc.tracks[0].notes.iter().filter(|n| n.start_ms == 2000.0 && !n.muted).map(|n| n.pitch).collect();
    assert_eq!(unmuted_at_1000, vec![60, 64, 67]);
    assert_eq!(unmuted_at_2000, vec![67, 72]);
}

#[test]
fn detect_chords_respects_track_solo() {
    let osu = OsuFile::read(b"osu file format v14\n[General]\nMode:0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n256,192,2000,1,0,0:0:0:0:\n".to_vec()).file;
    let mut doc = KeysoundDocument::default();
    let mut soloed = KeysoundTrack::new(1, "Soloed", 0, false);
    soloed.solo = true;
    soloed.notes.push(KeysoundNote::new(1000.0, 1200.0, 60, 100));
    soloed.notes.push(KeysoundNote::new(1000.0, 1200.0, 64, 100));

    let mut other = KeysoundTrack::new(2, "Other", 1, false);
    other.notes.push(KeysoundNote::new(2000.0, 2200.0, 62, 100));
    other.notes.push(KeysoundNote::new(2000.0, 2200.0, 65, 100));

    doc.tracks.push(soloed);
    doc.tracks.push(other);

    let conflicts = detect_chords(&doc, &osu, 10.0);
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].track_id, 1);
    assert_eq!(conflicts[0].time_ms, 1000.0);
}

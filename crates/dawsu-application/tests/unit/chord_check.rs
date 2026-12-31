use super::*;
use dawsu_keysounding::{KeysoundNote, KeysoundTrack};

#[test]
fn rows_name_the_track_and_keep_the_time_to_jump_to() {
    let osu = OsuFile::read(b"osu file format v14\n[General]\nMode:0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n".to_vec()).file;
    let mut doc = KeysoundDocument::default();
    let mut track = KeysoundTrack::new(1, "Piano", 0, false);
    track.notes.push(KeysoundNote::new(1001.0, 1200.0, 64, 100));
    track.notes.push(KeysoundNote::new(1000.0, 1200.0, 64, 100));
    doc.tracks.push(track);
    let rows = chord_check_rows(&doc, &osu);
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert_eq!(rows[0], ChordCheckRow { time_ms: 1000.0, track: "Piano".into(), pitch: 64, offset_ms: 0, count: 2, doubled: true });
    assert_eq!(rows[1], ChordCheckRow { time_ms: 1001.0, track: "Piano".into(), pitch: 64, offset_ms: 1, count: 1, doubled: false });
}

#[test]
fn no_map_means_no_rows() {
    assert!(Application::default().keysound_chord_checks().is_empty());
}

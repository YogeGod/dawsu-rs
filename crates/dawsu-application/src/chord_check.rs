//! Keysounds chord check for the chord resolver: notes 1-2 ms off the object they sync to and
//! the same sound twice in one chord. Report only: nothing here moves notes or hit objects.

use crate::Application;
use dawsu_keysounding::chords::{check_chords, ChordCheckKind};
use dawsu_keysounding::KeysoundDocument;
use dawsu_osu_format::OsuFile;

/// The sync window the Keysounds summary uses for chords (`detect_chords(.., 10.0)`).
const CHORD_TOLERANCE_MS: f64 = 10.0;

/// One line in the chord resolver's check list.
#[derive(Debug, Clone, PartialEq)]
pub struct ChordCheckRow {
    /// Where the jump button seeks to.
    pub time_ms: f64,
    /// The track's name.
    pub track: String,
    /// What is wrong, without the time (e.g. "e4 is 1 ms after its object").
    pub text: String,
    /// The same sound twice (else a note off the snap).
    pub doubled: bool,
}

/// The check rows for `doc` against the map `osu`, sorted by time.
pub fn chord_check_rows(doc: &KeysoundDocument, osu: &OsuFile) -> Vec<ChordCheckRow> {
    check_chords(doc, osu, CHORD_TOLERANCE_MS)
        .into_iter()
        .map(|check| ChordCheckRow {
            time_ms: check.time_ms,
            track: doc.tracks.iter().find(|t| t.id == check.track_id).map(|t| t.name.clone()).unwrap_or_default(),
            text: check.describe(),
            doubled: check.kind == ChordCheckKind::DoubledSound,
        })
        .collect()
}

impl Application {
    /// The chord check of the Keysounds document against the open map (empty with no map).
    pub fn keysound_chord_checks(&self) -> Vec<ChordCheckRow> {
        self.document
            .as_ref()
            .map(|d| chord_check_rows(&self.keysounds.document, &d.file))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_keysounding::{KeysoundNote, KeysoundTrack};

    #[test]
    fn rows_name_the_track_and_keep_the_time_to_jump_to() {
        let osu = OsuFile::read(
            b"osu file format v14\n[General]\nMode:0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n".to_vec(),
        )
        .file;
        let mut doc = KeysoundDocument::default();
        let mut track = KeysoundTrack::new(1, "Piano", 0, false);
        track.notes.push(KeysoundNote::new(1001.0, 1200.0, 64, 100));
        track.notes.push(KeysoundNote::new(1000.0, 1200.0, 64, 100));
        doc.tracks.push(track);
        let rows = chord_check_rows(&doc, &osu);
        assert_eq!(rows.len(), 2, "{rows:?}");
        assert_eq!(rows[0], ChordCheckRow { time_ms: 1000.0, track: "Piano".into(), text: "e4 plays 2 times on one object".into(), doubled: true });
        assert_eq!(rows[1], ChordCheckRow { time_ms: 1001.0, track: "Piano".into(), text: "e4 is 1 ms after its object".into(), doubled: false });
    }

    #[test]
    fn no_map_means_no_rows() {
        assert!(Application::default().keysound_chord_checks().is_empty());
    }
}

//! Keysounds chord check for the chord resolver: notes 1-2 ms off the object they sync to and
//! the same sound twice in one chord. Report only: nothing here moves notes or hit objects.

use crate::Application;
use dawsu_keysounding::KeysoundDocument;
use dawsu_keysounding::chords::{ChordCheckKind, check_chords};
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
    /// The note's MIDI pitch (the UI names it as the chord title does).
    pub pitch: u8,
    /// Note time minus object time in whole ms (`0` for a doubled sound).
    pub offset_ms: i64,
    /// How many notes play the sound on one object (`1` for a note off the snap).
    pub count: usize,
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
            pitch: check.pitch,
            offset_ms: check.offset_ms,
            count: check.note_indices.len(),
            doubled: check.kind == ChordCheckKind::DoubledSound,
        })
        .collect()
}

impl Application {
    /// The chord check of the Keysounds document against the open map (empty with no map).
    pub fn keysound_chord_checks(&self) -> Vec<ChordCheckRow> {
        self.doc_session.document.as_ref().map(|d| chord_check_rows(&self.keysound.keysounds.document, &d.file)).unwrap_or_default()
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/chord_check.rs"]
mod tests;

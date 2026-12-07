//! Chord check (Hitsound Detective style, report only): lists keysound notes that land 1-2 ms
//! off the hit object they sync to, and the same sound played twice on one object.
//!
//! Never moves, mutes or edits notes or hit objects: it only reads the document and the map.

use super::pitch_name;
use crate::model::KeysoundDocument;
use dawsu_osu_format::OsuFile;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// What a [`ChordCheck`] found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChordCheckKind {
    /// A note sounds 1 or 2 ms before or after the object it syncs to.
    OffSnap,
    /// One track plays the same pitch two or more times on one object time.
    DoubledSound,
}

/// One finding of [`check_chords`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChordCheck {
    pub kind: ChordCheckKind,
    pub track_id: u64,
    /// Where to look: the note's own time (off snap) or the object's time (doubled sound).
    pub time_ms: f64,
    /// The time of the hit object the note syncs to.
    pub object_time_ms: f64,
    /// Note time minus object time, rounded to whole ms (`0` for a doubled sound).
    pub offset_ms: i64,
    pub pitch: u8,
    /// The notes in the finding (indices into the track's notes).
    pub note_indices: Vec<usize>,
}

impl ChordCheck {
    /// One plain line for the chord resolver, without the time (the list shows it).
    pub fn describe(&self) -> String {
        let name = pitch_name(self.pitch);
        match self.kind {
            ChordCheckKind::OffSnap => {
                let side = if self.offset_ms > 0 { "after" } else { "before" };
                format!("{name} is {} ms {side} its object", self.offset_ms.unsigned_abs())
            }
            ChordCheckKind::DoubledSound => {
                format!("{name} plays {} times on one object", self.note_indices.len())
            }
        }
    }
}

/// The largest whole-ms offset from the object that counts as "off the snap". Notes further away
/// are taken as on purpose (strum, humanise). A note less than a full 1 ms off is on the object:
/// osu! stores whole ms, so an on-beat note at 666.667 against an object at 666 is not flagged.
pub const OFF_SNAP_MAX_MS: i64 = 2;

/// Checks every unmuted note of every audible track against the hit object it syncs to (the
/// nearest object within `tolerance_ms`, as [`super::detect_chords`] does), sorted by time.
pub fn check_chords(doc: &KeysoundDocument, osu: &OsuFile, tolerance_ms: f64) -> Vec<ChordCheck> {
    let tol = if tolerance_ms.is_finite() { tolerance_ms.max(0.0) } else { 0.0 };
    let mut slot_times: Vec<f64> = crate::generate::extract_map_slots(osu)
        .iter()
        .map(|slot| slot.time_ms)
        .filter(|t| t.is_finite())
        .collect();
    slot_times.sort_by(f64::total_cmp);
    slot_times.dedup();
    if slot_times.is_empty() {
        return Vec::new();
    }

    let any_solo = doc.tracks.iter().any(|t| t.solo);
    let mut checks = Vec::new();
    for track in &doc.tracks {
        if track.muted || (any_solo && !track.solo) {
            continue;
        }
        // (object time bits, pitch) -> notes on it, to find doubled sounds.
        let mut on_object: BTreeMap<(u64, u8), Vec<usize>> = BTreeMap::new();
        for (index, note) in track.notes.iter().enumerate() {
            if note.muted || !note.start_ms.is_finite() {
                continue;
            }
            let Some(object_ms) = nearest_within(&slot_times, note.start_ms, tol) else { continue };
            let drift = note.start_ms - object_ms;
            let offset = drift.round() as i64;
            if drift.abs() >= 1.0 && offset.abs() <= OFF_SNAP_MAX_MS {
                checks.push(ChordCheck {
                    kind: ChordCheckKind::OffSnap,
                    track_id: track.id,
                    time_ms: note.start_ms,
                    object_time_ms: object_ms,
                    offset_ms: offset,
                    pitch: note.pitch,
                    note_indices: vec![index],
                });
            }
            on_object.entry((object_ms.to_bits(), note.pitch)).or_default().push(index);
        }
        for ((object_bits, pitch), note_indices) in on_object {
            if note_indices.len() >= 2 {
                let object_ms = f64::from_bits(object_bits);
                checks.push(ChordCheck {
                    kind: ChordCheckKind::DoubledSound,
                    track_id: track.id,
                    time_ms: object_ms,
                    object_time_ms: object_ms,
                    offset_ms: 0,
                    pitch,
                    note_indices,
                });
            }
        }
    }
    checks.sort_by(|a, b| {
        a.time_ms
            .total_cmp(&b.time_ms)
            .then_with(|| a.track_id.cmp(&b.track_id))
            .then_with(|| a.pitch.cmp(&b.pitch))
    });
    checks
}

/// The object time in sorted `times` nearest to `ms`, if it is within `tol`.
fn nearest_within(times: &[f64], ms: f64, tol: f64) -> Option<f64> {
    let at = times.partition_point(|&t| t < ms);
    let before = at.checked_sub(1).map(|i| times[i]);
    let after = times.get(at).copied();
    let best = match (before, after) {
        (Some(b), Some(a)) => Some(if (ms - b).abs() <= (a - ms).abs() { b } else { a }),
        (b, a) => b.or(a),
    }?;
    ((best - ms).abs() <= tol).then_some(best)
}

#[cfg(test)]
mod tests {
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
        assert_eq!(off[0].describe(), "e4 is 1 ms after its object");
        assert_eq!((off[1].time_ms, off[1].offset_ms), (1998.0, -2));
        assert_eq!(off[1].describe(), "c5 is 2 ms before its object");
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
        assert_eq!(doubled.describe(), "c4 plays 2 times on one object");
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
}

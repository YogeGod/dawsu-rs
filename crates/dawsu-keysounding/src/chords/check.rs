//! Chord check (Hitsound Detective style, report only): lists keysound notes that land 1-2 ms
//! off the hit object they sync to, and the same sound played twice on one object.
//!
//! Never moves, mutes or edits notes or hit objects: it only reads the document and the map.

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

/// The largest whole-ms offset from the object that counts as "off the snap". Notes further away
/// are taken as on purpose (strum, humanise). A note less than a full 1 ms off is on the object:
/// osu! stores whole ms, so an on-beat note at 666.667 against an object at 666 is not flagged.
pub const OFF_SNAP_MAX_MS: i64 = 2;

/// Checks every unmuted note of every audible track against the hit object it syncs to (the
/// nearest object within `tolerance_ms`, as [`super::detect_chords`] does), sorted by time.
pub fn check_chords(doc: &KeysoundDocument, osu: &OsuFile, tolerance_ms: f64) -> Vec<ChordCheck> {
    let tol = if tolerance_ms.is_finite() { tolerance_ms.max(0.0) } else { 0.0 };
    let mut slot_times: Vec<f64> = crate::generate::extract_map_slots(osu).iter().map(|slot| slot.time_ms).filter(|t| t.is_finite()).collect();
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
    checks.sort_by(|a, b| a.time_ms.total_cmp(&b.time_ms).then_with(|| a.track_id.cmp(&b.track_id)).then_with(|| a.pitch.cmp(&b.pitch)));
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
#[path = "../../../../tests/crates/dawsu-keysounding/unit/chords/check.rs"]
mod tests;

//! Keysound compilation and `[Keysounds]` difficulty planning (TDD Responsibilities 8, 9, 11;
//! Invariants 3, 4, 5).
//!
//! Assigns each synced note a deterministic, bucketed custom sample filename, places it on the
//! matching osu!lazer-compatible hit object field (never using storyboard samples or custom
//! sample indices), and produces a deduplicated sample manifest for the instrument renderer.

use crate::chords::chord_voicing_key;
use crate::model::{ExportSettings, InstrumentSettings, KeysoundDocument, KeysoundNote, KeysoundTrack};
use dawsu_hitsounding::generate::file_name_for;
use dawsu_osu_format::{HitObject, HitSample, LineId, ObjectKind, OsuFile};
use std::collections::{BTreeMap, HashSet};

/// Default difficulty version name for generated keysound maps (TDD Responsibility 9).
pub const KEYSOUNDS_VERSION: &str = "Keysounds";

/// Where a keysound custom filename is placed in the `[Keysounds]` difficulty.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SyncTarget {
    Circle {
        line: LineId,
    },
    /// A slider node (0 = head, 1.. = repeats and tail); custom filename goes in the longer
    /// `edgeSets` node entry (TDD Responsibility 9).
    SliderNode {
        line: LineId,
        node: usize,
    },
    SpinnerEnd {
        line: LineId,
    },
    /// An osu!mania hold note; keysound plays only at the head (TDD Responsibility 11).
    HoldHead {
        line: LineId,
        end_time_ms: i64,
    },
}

/// A candidate gameplay object position extracted from the reference beatmap.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct MapSlot {
    pub(crate) time_ms: f64,
    pub(crate) target: SyncTarget,
}

/// A single keysound note matched to a reference beatmap object.
#[derive(Debug, Clone, PartialEq)]
pub struct SyncedNote {
    pub track_id: u64,
    pub note_index: usize,
    pub note_start_ms: f64,
    pub target_time_ms: f64,
    pub delta_ms: f64,
    pub target: SyncTarget,
    pub pitch: u8,
    pub velocity: u8,
    pub duration_ms: f64,
    pub filename: String,
}

/// A keysound note that could not be matched to any available reference beatmap object.
#[derive(Debug, Clone, PartialEq)]
pub struct UnsyncedNote {
    pub track_id: u64,
    pub note_index: usize,
    pub start_ms: f64,
    pub pitch: u8,
    pub velocity: u8,
    pub duration_ms: f64,
}

/// Preview of gameplay sync before writing the `[Keysounds]` difficulty (TDD Responsibility 8).
#[derive(Debug, Clone, PartialEq)]
pub struct SyncPreview {
    pub synced: Vec<SyncedNote>,
    pub unsynced: Vec<UnsyncedNote>,
}

/// One unique sample to be rendered by `dawsu-audio-instruments`.
#[derive(Debug, Clone, PartialEq)]
pub struct SampleManifestEntry {
    pub voices: Vec<crate::performance::Voice>,
    pub filename: String,
    pub track_id: u64,
    pub instrument: InstrumentSettings,
    pub pitch: u8,
    /// All pitches rendered together for this sample (1 pitch for single notes, 2+ for flattened chords).
    pub chord_pitches: Vec<u8>,
    /// Representative quantized MIDI velocity (`1..=127`).
    pub velocity: u8,
    /// Representative quantized note duration in milliseconds.
    pub duration_ms: f64,
    /// How many synced notes reference this sample file.
    pub usage_count: usize,
}

/// The complete output of planning Generate keysounds.
#[derive(Debug, Clone)]
pub struct GeneratePlan {
    /// The new playable `[Keysounds]` difficulty (cloned and patched from the reference map;
    /// the reference map itself is never modified).
    pub file: OsuFile,
    /// Suggested `.osu` filename in the mapset folder.
    pub file_name: String,
    /// Sync details (one synced entry per placed note, plus any notes that had no free object).
    pub sync: SyncPreview,
    /// Deduplicated manifest of unique sample files to render.
    pub manifest: Vec<SampleManifestEntry>,
}

/// Quantizes a MIDI velocity (`1..=127`) into `buckets` evenly spaced representative velocities.
pub fn quantize_velocity(velocity: u8, buckets: u8) -> u8 {
    let v = velocity.clamp(1, 127) as u32;
    let b = buckets.clamp(1, 127) as u32;
    if b >= 127 {
        return v as u8;
    }
    let bucket_idx = ((v - 1) * b) / 127;
    let rep = ((bucket_idx + 1) * 127).div_ceil(b);
    rep.clamp(1, 127) as u8
}

/// Quantizes a note duration in milliseconds to the nearest bucket multiple (minimum one step).
pub fn quantize_duration_ms(duration_ms: f64, step_ms: f64) -> u32 {
    let step = if step_ms.is_finite() && step_ms >= 1.0 { step_ms } else { 1.0 };
    let dur = if duration_ms.is_finite() && duration_ms > 0.0 { duration_ms } else { step };
    let steps = (dur / step).round().max(1.0);
    (steps * step).round().clamp(1.0, 99_999.0) as u32
}

/// Builds a deterministic, filesystem-safe custom sample filename for a flattened polyphonic chord.
pub fn chord_sample_filename(track_id: u64, pitches: &[u8], velocity: u8, duration_ms: f64, settings: &ExportSettings) -> (String, u8, u32) {
    let q_vel = quantize_velocity(velocity, settings.velocity_buckets);
    let q_dur = quantize_duration_ms(duration_ms, settings.duration_bucket_ms);
    let prefix = sanitize_token(&settings.sample_prefix, "ks");
    let ext = sanitize_token(&settings.sample_extension, "wav");
    let voicing = chord_voicing_key(pitches);
    let name = format!("{prefix}_t{track_id}_{voicing}_v{q_vel:03}_d{q_dur:05}.{ext}");
    (name, q_vel, q_dur)
}

/// Collects all pitches belonging to a flattened chord (`split_group`) on `track` near `note.start_ms`.
fn flattened_chord_pitches(track: &KeysoundTrack, note: &KeysoundNote, tolerance_ms: f64, flatten_chords: bool) -> Vec<u8> {
    if !flatten_chords {
        return vec![note.pitch];
    }
    let Some(gid) = note.split_group else {
        return vec![note.pitch];
    };
    let tol = tolerance_ms.max(0.0);
    let mut pitches: Vec<u8> = track
        .notes
        .iter()
        .filter(|n| n.voice_id.is_none() && n.split_group == Some(gid) && (n.start_ms - note.start_ms).abs() <= tol)
        .map(|n| n.pitch)
        .collect();
    pitches.sort_unstable();
    pitches.dedup();
    if pitches.is_empty() { vec![note.pitch] } else { pitches }
}

/// Builds a deterministic, filesystem-safe custom sample filename for a note's bucketed identity.
pub fn sample_filename(track_id: u64, pitch: u8, velocity: u8, duration_ms: f64, settings: &ExportSettings) -> (String, u8, u32) {
    let q_vel = quantize_velocity(velocity, settings.velocity_buckets);
    let q_dur = quantize_duration_ms(duration_ms, settings.duration_bucket_ms);
    let prefix = sanitize_token(&settings.sample_prefix, "ks");
    let ext = sanitize_token(&settings.sample_extension, "wav");
    let name = format!("{prefix}_t{track_id}_p{:03}_v{q_vel:03}_d{q_dur:05}.{ext}", pitch.min(127));
    (name, q_vel, q_dur)
}

fn sanitize_token(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw.trim().chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').map(|c| c.to_ascii_lowercase()).collect();
    if cleaned.is_empty() { fallback.to_string() } else { cleaned }
}

/// One audible note and the object slot it was matched to, if any.
type NoteMatch<'a> = (&'a KeysoundTrack, usize, &'a KeysoundNote, Option<usize>);

/// Matches every unmuted note of an audible track to the nearest free slot within `tolerance`
/// ms, earliest note first; among equally near slots the first in `slots` order wins. When
/// `flatten_chords` is true and no free slot remains within `tolerance`, simultaneous voices on
/// the same track attach to that track's nearest claimed slot (preferring the last claimed slot
/// on ties so earlier osu!mania columns stay independent). Also returns how many slots were
/// looked at, which a test bounds.
#[cfg(test)]
fn match_notes<'a>(doc: &'a KeysoundDocument, slots: &[MapSlot], tolerance: f64, flatten_chords: bool) -> (Vec<NoteMatch<'a>>, usize) {
    match_reserved(doc, slots, tolerance, flatten_chords, Ok(BTreeMap::new()))
}
fn match_reserved<'a>(
    doc: &'a KeysoundDocument,
    slots: &[MapSlot],
    tolerance: f64,
    flatten_chords: bool,
    reserved: Result<BTreeMap<(u64, usize), usize>, String>,
) -> (Vec<NoteMatch<'a>>, usize) {
    // Collect all unmuted notes from unmuted tracks in deterministic time order.
    let mut candidates: Vec<(&KeysoundTrack, usize, &KeysoundNote)> = Vec::new();
    let any_solo = doc.tracks.iter().any(|t| t.solo);
    for track in &doc.tracks {
        if track.muted || (any_solo && !track.solo) {
            continue;
        }
        for (note_index, note) in track.notes.iter().enumerate() {
            if !note.muted {
                candidates.push((track, note_index, note));
            }
        }
    }
    candidates.sort_by(|a, b| a.2.start_ms.total_cmp(&b.2.start_ms).then_with(|| a.0.id.cmp(&b.0.id)).then_with(|| a.2.pitch.cmp(&b.2.pitch)));

    // Slots in time order, so each note looks only at the slots near it. The window is 1 ms
    // wider than the tolerance on each side; the exact test below decides.
    let mut by_time: Vec<usize> = (0..slots.len()).collect();
    by_time.sort_by(|a, b| slots[*a].time_ms.total_cmp(&slots[*b].time_ms));
    let mut used_slots = vec![false; slots.len()];
    if let Ok(r) = &reserved {
        for &i in r.values() {
            used_slots[i] = true;
        }
    }
    let mut slot_owner: Vec<Option<u64>> = vec![None; slots.len()];
    let mut comparisons = 0;

    let matches = candidates
        .into_iter()
        .map(|(track, note_index, note)| {
            let Ok(r) = &reserved else { return (track, note_index, note, None) };
            if let Some(&slot) = r.get(&(track.id, note_index)) {
                return (track, note_index, note, Some(slot));
            }
            let first = by_time.partition_point(|i| slots[*i].time_ms < note.start_ms - tolerance - 1.0);
            let mut best_free: Option<(usize, f64)> = None;
            let mut best_owned: Option<(usize, f64)> = None;
            for &slot_idx in &by_time[first..] {
                if slots[slot_idx].time_ms > note.start_ms + tolerance + 1.0 {
                    break;
                }
                comparisons += 1;
                let diff = (slots[slot_idx].time_ms - note.start_ms).abs();
                if diff > tolerance {
                    continue;
                }
                if !used_slots[slot_idx] {
                    let nearer = best_free.is_none_or(|(best_idx, best_diff)| diff < best_diff || (diff == best_diff && slot_idx < best_idx));
                    if nearer {
                        best_free = Some((slot_idx, diff));
                    }
                } else if flatten_chords && slot_owner[slot_idx] == Some(track.id) {
                    let nearer = best_owned.is_none_or(|(best_idx, best_diff)| diff < best_diff || (diff == best_diff && slot_idx > best_idx));
                    if nearer {
                        best_owned = Some((slot_idx, diff));
                    }
                }
            }
            let chosen = if let Some((slot_idx, _)) = best_free {
                used_slots[slot_idx] = true;
                slot_owner[slot_idx] = Some(track.id);
                Some(slot_idx)
            } else if flatten_chords {
                best_owned.map(|(slot_idx, _)| slot_idx)
            } else {
                None
            };
            (track, note_index, note, chosen)
        })
        .collect();
    (matches, comparisons)
}

/// Whether Generate would place each note on an object: `true` or `false` for every unmuted
/// note of an audible track, keyed by `(track id, note index)`. Muted notes and notes of muted
/// or non-soloed tracks are left out, because Generate never considers them.
pub fn sync_flags(doc: &KeysoundDocument, reference_map: &OsuFile, settings: &ExportSettings) -> BTreeMap<(u64, usize), bool> {
    let slots = extract_map_slots(reference_map);
    let (matches, _) = match_reserved(doc, &slots, settings.sync_tolerance_ms.max(0.0), settings.flatten_chords, doc.reservations(reference_map, &slots));
    matches.into_iter().map(|(track, note_index, _, slot)| ((track.id, note_index), slot.is_some())).collect()
}

/// Coalesced voicing metadata for all matched notes sharing `(track_id, slot_idx)`.
struct SlotChordGroup {
    voices: Vec<crate::performance::Voice>,
    pitches: Vec<u8>,
    velocity: u8,
    duration_ms: f64,
    filename: String,
    q_vel: u8,
    q_dur: u32,
}

/// Output of [`plan_export_singular_hitsounds`]: deduplicated single-note samples plus placements
/// destined directly for open Hitsounds lanes without coalescing chords.
#[derive(Debug, Clone, PartialEq)]
pub struct SingularExportPlan {
    pub manifest: Vec<SampleManifestEntry>,
    pub placements: Vec<SingularPlacement>,
}

/// One individual piano-roll note scheduled for placement inside the active Hitsounds tab.
#[derive(Debug, Clone, PartialEq)]
pub struct SingularPlacement {
    pub track_id: u64,
    pub note_index: usize,
    pub time_ms: f64,
    pub pitch: u8,
    pub velocity: u8,
    pub duration_ms: f64,
    pub filename: String,
}

impl SingularExportPlan {
    /// Updates manifest and placement filenames after collision resolution against mapset files.
    pub fn remap_sample_filenames(&mut self, renames: &BTreeMap<String, String>) {
        if renames.is_empty() {
            return;
        }
        for entry in &mut self.manifest {
            if let Some(new_name) = renames.get(&entry.filename) {
                entry.filename = new_name.clone();
            }
        }
        for placement in &mut self.placements {
            if let Some(new_name) = renames.get(&placement.filename) {
                placement.filename = new_name.clone();
            }
        }
    }
}

/// Plans exporting every audible piano-roll note as a singular audio sample + placement for the
/// currently open Hitsounds tab (including unsynced notes and keeping chord notes separate).
pub fn plan_export_singular_hitsounds(doc: &KeysoundDocument, settings: &ExportSettings) -> SingularExportPlan {
    let any_solo = doc.tracks.iter().any(|t| t.solo);
    let mut raw: Vec<(&KeysoundTrack, usize, &KeysoundNote, f64)> = Vec::new();
    for track in &doc.tracks {
        if track.muted || (any_solo && !track.solo) {
            continue;
        }
        let sounding_ends = track.sounding_ends_ms();
        for (note_index, note) in track.notes.iter().enumerate() {
            if note.muted || !note.start_ms.is_finite() || !note.end_ms.is_finite() {
                continue;
            }
            let sounding_ms = sounding_ends.get(note_index).map_or_else(|| note.duration_ms(), |&end| (end - note.start_ms).max(0.0)).max(20.0);
            raw.push((track, note_index, note, sounding_ms));
        }
    }
    raw.sort_by(|a, b| a.2.start_ms.total_cmp(&b.2.start_ms).then_with(|| a.0.id.cmp(&b.0.id)).then_with(|| a.2.pitch.cmp(&b.2.pitch)));

    let mut manifest_map: BTreeMap<String, SampleManifestEntry> = BTreeMap::new();
    let mut placements = Vec::with_capacity(raw.len());
    for (track, note_index, note, duration_ms) in raw {
        let pitch = note.pitch.min(127);
        let velocity = note.velocity.clamp(1, 127);
        let (filename, q_vel, q_dur) = sample_filename(track.id, pitch, velocity, duration_ms, settings);
        if let Some(entry) = manifest_map.get_mut(&filename) {
            entry.usage_count += 1;
        } else {
            manifest_map.insert(
                filename.clone(),
                SampleManifestEntry {
                    voices: Vec::new(),
                    filename: filename.clone(),
                    track_id: track.id,
                    instrument: track.instrument.clone(),
                    pitch,
                    chord_pitches: vec![pitch],
                    velocity: q_vel,
                    duration_ms: f64::from(q_dur),
                    usage_count: 1,
                },
            );
        }
        placements.push(SingularPlacement { track_id: track.id, note_index, time_ms: note.start_ms.max(0.0), pitch, velocity, duration_ms, filename });
    }

    SingularExportPlan { manifest: manifest_map.into_values().collect(), placements }
}

fn build_sync_and_groups(doc: &KeysoundDocument, reference_map: &OsuFile, settings: &ExportSettings) -> (SyncPreview, BTreeMap<String, SlotChordGroup>) {
    let slots = extract_map_slots(reference_map);
    let (matches, _) = match_reserved(doc, &slots, settings.sync_tolerance_ms.max(0.0), settings.flatten_chords, doc.reservations(reference_map, &slots));
    // A note held by the sustain pedal is bounced until it stops sounding (sound only).
    let sounding_ends: BTreeMap<u64, Vec<f64>> = doc.tracks.iter().map(|t| (t.id, t.sounding_ends_ms())).collect();

    // First pass: collect coalesced pitches, max velocity, and max sounding duration per `(track_id, slot_idx)`.
    let assigned =
        doc.assignments.iter().flat_map(|a| a.voices.iter().enumerate().map(move |(pos, &id)| ((a.track_id, id), (pos, a)))).collect::<BTreeMap<_, _>>();
    let mut played = BTreeMap::<(u64, usize), Vec<(usize, crate::performance::Voice)>>::new();
    let mut slot_groups: BTreeMap<(u64, usize), (Vec<u8>, u8, f64)> = BTreeMap::new();
    for &(track, note_index, note, best) in &matches {
        let Some(slot_idx) = best else { continue };
        let sounding_ms =
            sounding_ends.get(&track.id).and_then(|ends| ends.get(note_index)).map_or_else(|| note.duration_ms(), |&end| (end - note.start_ms).max(0.0));
        let entry = slot_groups.entry((track.id, slot_idx)).or_insert_with(|| (Vec::new(), 0, 0.0));
        let styled = crate::performance::supported(track) && doc.styles.iter().any(|s| s.track_id == track.id);
        if note.voice_id.is_some() || styled {
            let assignment = note.voice_id.and_then(|id| assigned.get(&(track.id, id)).copied());
            let (order, offset_ms) = assignment.map_or((note_index, 0.), |(pos, a)| (pos, if a.keep_timing { note.start_ms - a.anchor_ms } else { 0. }));
            played.entry((track.id, slot_idx)).or_default().push((
                order,
                crate::performance::Voice {
                    pitch: note.pitch,
                    velocity: note.velocity,
                    offset_ms,
                    duration_ms: sounding_ms,
                    pizzicato: styled && doc.pizzicato(track.id, note.start_ms),
                },
            ));
        }
        let legacy_pitches = flattened_chord_pitches(track, note, settings.sync_tolerance_ms, settings.flatten_chords);
        entry.0.extend(legacy_pitches);
        entry.1 = entry.1.max(note.velocity);
        entry.2 = entry.2.max(sounding_ms);
    }

    let mut resolved_groups: BTreeMap<(u64, usize), SlotChordGroup> = BTreeMap::new();
    for ((track_id, slot_idx), (mut pitches, velocity, duration_ms)) in slot_groups {
        pitches.sort_unstable();
        pitches.dedup();
        let mut events = played.remove(&(track_id, slot_idx)).unwrap_or_default();
        events.sort_by_key(|e| e.0);
        let voices: Vec<_> = events.into_iter().map(|(_, v)| v).collect();
        let (filename, q_vel, q_dur) = if !voices.is_empty() {
            pitches = voices.iter().map(|v| v.pitch).collect();
            let end = voices.iter().map(|v| v.offset_ms + v.duration_ms).fold(0., f64::max);
            let hash = dawsu_foundation::digest::sha256_hex(&serde_json::to_vec(&voices).expect("voice data"));
            (
                format!("{}_t{track_id}_play_{hash}.{}", sanitize_token(&settings.sample_prefix, "ks"), sanitize_token(&settings.sample_extension, "wav")),
                velocity,
                end.ceil() as u32,
            )
        } else if pitches.len() > 1 {
            chord_sample_filename(track_id, &pitches, velocity, duration_ms, settings)
        } else {
            sample_filename(track_id, pitches.first().copied().unwrap_or(60), velocity, duration_ms, settings)
        };
        resolved_groups.insert((track_id, slot_idx), SlotChordGroup { voices, pitches, velocity, duration_ms, filename, q_vel, q_dur });
    }

    let mut synced = Vec::new();
    let mut unsynced = Vec::new();
    let mut by_filename: BTreeMap<String, SlotChordGroup> = BTreeMap::new();

    for (track, note_index, note, best) in matches {
        let sounding_ms =
            sounding_ends.get(&track.id).and_then(|ends| ends.get(note_index)).map_or_else(|| note.duration_ms(), |&end| (end - note.start_ms).max(0.0));
        match best {
            Some(slot_idx) => {
                let slot = slots[slot_idx];
                let group = &resolved_groups[&(track.id, slot_idx)];
                by_filename.entry(group.filename.clone()).or_insert_with(|| SlotChordGroup {
                    voices: group.voices.clone(),
                    pitches: group.pitches.clone(),
                    velocity: group.velocity,
                    duration_ms: group.duration_ms,
                    filename: group.filename.clone(),
                    q_vel: group.q_vel,
                    q_dur: group.q_dur,
                });
                synced.push(SyncedNote {
                    track_id: track.id,
                    note_index,
                    note_start_ms: note.start_ms,
                    target_time_ms: slot.time_ms,
                    delta_ms: slot.time_ms - note.start_ms,
                    target: slot.target,
                    pitch: note.pitch,
                    velocity: note.velocity,
                    duration_ms: sounding_ms,
                    filename: group.filename.clone(),
                });
            }
            None => {
                unsynced.push(UnsyncedNote {
                    track_id: track.id,
                    note_index,
                    start_ms: note.start_ms,
                    pitch: note.pitch,
                    velocity: note.velocity,
                    duration_ms: sounding_ms,
                });
            }
        }
    }

    (SyncPreview { synced, unsynced }, by_filename)
}

/// Computes gameplay sync between unmuted notes in `doc` and hit objects in `reference_map`,
/// returning a [`SyncPreview`] without modifying any beatmap.
pub fn preview_sync(doc: &KeysoundDocument, reference_map: &OsuFile, settings: &ExportSettings) -> SyncPreview {
    build_sync_and_groups(doc, reference_map, settings).0
}

/// Plans Generate keysounds: clones `reference_map` into a new `[Keysounds]` difficulty,
/// places custom sample filenames on synced hit objects (never using storyboard samples or
/// custom indices), and builds the deduplicated [`SampleManifestEntry`] list.
///
/// The `reference_map` is never mutated (TDD Invariant 5), and editor bookmarks in `doc`
/// are never written into the generated map (TDD Invariant 3).
pub fn plan_generate_keysounds(doc: &KeysoundDocument, reference_map: &OsuFile, reference_file_name: &str, settings: &ExportSettings) -> GeneratePlan {
    let (sync, groups_by_filename) = build_sync_and_groups(doc, reference_map, settings);

    let version = if settings.target_version.trim().is_empty() { KEYSOUNDS_VERSION } else { settings.target_version.trim() };

    let mut file = reference_map.clone();
    let _ = file.set_value("Metadata", "Version", version);
    let _ = file.set_value("Metadata", "BeatmapID", "0");
    let file_name = file_name_for(reference_map, reference_file_name, version);

    apply_sync_filenames(&mut file, &sync.synced);

    // Build deduplicated sample manifest keyed by filename, counting unique hit-object placements.
    let tracks_by_id: BTreeMap<u64, &KeysoundTrack> = doc.tracks.iter().map(|t| (t.id, t)).collect();
    let mut manifest_map: BTreeMap<String, SampleManifestEntry> = BTreeMap::new();
    let mut counted_placements: HashSet<(String, SyncTarget)> = HashSet::new();

    for placed in &sync.synced {
        if !counted_placements.insert((placed.filename.clone(), placed.target)) {
            continue;
        }
        if let Some(entry) = manifest_map.get_mut(&placed.filename) {
            entry.usage_count += 1;
            continue;
        }
        let track_ref = tracks_by_id.get(&placed.track_id).copied();
        let (chord_pitches, q_vel, q_dur) = match groups_by_filename.get(&placed.filename) {
            Some(group) => (group.pitches.clone(), group.q_vel, group.q_dur),
            None => {
                let (_, q_vel, q_dur) = sample_filename(placed.track_id, placed.pitch, placed.velocity, placed.duration_ms, settings);
                (vec![placed.pitch], q_vel, q_dur)
            }
        };
        let instrument = track_ref.map(|t| t.instrument.clone()).unwrap_or_default();
        manifest_map.insert(
            placed.filename.clone(),
            SampleManifestEntry {
                voices: groups_by_filename.get(&placed.filename).map(|g| g.voices.clone()).unwrap_or_default(),
                filename: placed.filename.clone(),
                track_id: placed.track_id,
                instrument,
                pitch: *chord_pitches.first().unwrap_or(&placed.pitch),
                chord_pitches,
                velocity: q_vel,
                duration_ms: f64::from(q_dur),
                usage_count: 1,
            },
        );
    }

    let manifest = manifest_map.into_values().collect();
    GeneratePlan { file, file_name, sync, manifest }
}

impl GeneratePlan {
    /// Updates generated hit object, sync, and manifest references after resolving filename
    /// collisions in the mapset folder.
    pub fn remap_sample_filenames(&mut self, renames: &BTreeMap<String, String>) {
        if renames.is_empty() {
            return;
        }
        for placed in &mut self.sync.synced {
            if let Some(updated) = renames.get(&placed.filename) {
                placed.filename = updated.clone();
            }
        }
        for entry in &mut self.manifest {
            if let Some(updated) = renames.get(&entry.filename) {
                entry.filename = updated.clone();
            }
        }
        apply_sync_filenames(&mut self.file, &self.sync.synced);
    }
}

fn apply_sync_filenames(file: &mut OsuFile, synced: &[SyncedNote]) {
    let objects_by_line: BTreeMap<LineId, HitObject> = file.hit_objects().into_iter().map(|o| (o.line(), o)).collect();

    // Collect slider node updates grouped by slider LineId so multi-node sliders are written in one pass.
    let mut slider_node_filenames: BTreeMap<LineId, BTreeMap<usize, String>> = BTreeMap::new();

    for placed in synced {
        match placed.target {
            SyncTarget::Circle { line } => {
                if let Some(obj) = objects_by_line.get(&line) {
                    let sample_field = format_hit_sample(obj.hit_sample(), &placed.filename);
                    let _ = file.set_field(line, 5, &sample_field);
                }
            }
            SyncTarget::SliderNode { line, node } => {
                slider_node_filenames.entry(line).or_default().insert(node, placed.filename.clone());
            }
            SyncTarget::SpinnerEnd { line } => {
                if let Some(obj) = objects_by_line.get(&line) {
                    let sample_field = format_hit_sample(obj.hit_sample(), &placed.filename);
                    let _ = file.set_field(line, 6, &sample_field);
                }
            }
            SyncTarget::HoldHead { line, end_time_ms } => {
                if let Some(obj) = objects_by_line.get(&line) {
                    let sample_field = format_hit_sample(obj.hit_sample(), &placed.filename);
                    let hold_field = format!("{end_time_ms}:{sample_field}");
                    let _ = file.set_field(line, 5, &hold_field);
                }
            }
        }
    }

    for (line, node_map) in slider_node_filenames {
        if let Some(obj) = objects_by_line.get(&line)
            && let Some(slider) = obj.slider()
        {
            let node_count = slider.slides.saturating_sub(1).max(0) as usize + 2;
            let mut entries: Vec<String> = Vec::with_capacity(node_count);
            for node_idx in 0..node_count {
                let existing = slider.edge_sets.as_ref().and_then(|sets| sets.get(node_idx)).and_then(|opt| opt.as_ref());
                if let Some(filename) = node_map.get(&node_idx) {
                    entries.push(format_hit_sample(existing, filename));
                } else if let Some(s) = existing {
                    entries.push(format_existing_sample(s));
                } else {
                    entries.push(String::new());
                }
            }
            let _ = file.set_field(line, 9, &entries.join("|"));
        }
    }
}

/// Formats `normalSet:additionSet:0:volume:filename`, keeping existing sets/volume while forcing
/// custom sample index to 0 (TDD Responsibility 9).
fn format_hit_sample(existing: Option<&HitSample>, filename: &str) -> String {
    match existing {
        Some(s) => format!("{}:{}:0:{}:{filename}", s.normal_set, s.addition_set, s.volume),
        None => format!("0:0:0:0:{filename}"),
    }
}

fn format_existing_sample(s: &HitSample) -> String {
    match &s.filename {
        Some(f) if !f.is_empty() => {
            format!("{}:{}:{}:{}:{f}", s.normal_set, s.addition_set, s.index, s.volume)
        }
        _ if s.index != 0 || s.volume != 0 => {
            format!("{}:{}:{}:{}:", s.normal_set, s.addition_set, s.index, s.volume)
        }
        _ => format!("{}:{}", s.normal_set, s.addition_set),
    }
}

/// Extracts syncable object times from `file` (circles, slider head/repeats/tail, spinner ends,
/// and mania hold note heads).
pub(crate) fn extract_map_slots(file: &OsuFile) -> Vec<MapSlot> {
    let slider_multiplier =
        file.value("Difficulty", "SliderMultiplier").and_then(|s| s.trim().parse::<f64>().ok()).filter(|v| v.is_finite() && *v > 0.0).unwrap_or(1.4);
    let timing_points = file.timing_points();

    let mut slots = Vec::new();
    for obj in file.hit_objects() {
        match obj.kind() {
            ObjectKind::Circle => {
                slots.push(MapSlot { time_ms: obj.time(), target: SyncTarget::Circle { line: obj.line() } });
            }
            ObjectKind::Slider(slider) => {
                let node_count = slider.slides.saturating_sub(1).max(0) as usize + 2;
                let span_ms = slider_span_duration_ms(obj.time(), slider.length, slider_multiplier, &timing_points);
                for node in 0..node_count {
                    slots.push(MapSlot { time_ms: obj.time() + (node as f64) * span_ms, target: SyncTarget::SliderNode { line: obj.line(), node } });
                }
            }
            ObjectKind::Spinner { end } => {
                slots.push(MapSlot { time_ms: *end, target: SyncTarget::SpinnerEnd { line: obj.line() } });
            }
            ObjectKind::Hold { end } => {
                // TDD Responsibility 11: mania hold note keysound plays only at the head.
                slots.push(MapSlot { time_ms: obj.time(), target: SyncTarget::HoldHead { line: obj.line(), end_time_ms: end.round() as i64 } });
            }
        }
    }
    slots
}

fn slider_span_duration_ms(start_ms: f64, length: Option<f64>, slider_multiplier: f64, timing_points: &[dawsu_osu_format::TimingPoint]) -> f64 {
    let Some(length) = length else {
        return 0.0;
    };
    let slider_multiplier = slider_multiplier.clamp(0.4, 3.6);
    let mut sorted: Vec<_> = timing_points.iter().collect();
    // Match osu!lazer (LegacyBeatmapDecoder.cs:581-598): sort by time, red before green on ties.
    sorted.sort_by(|a, b| a.time().total_cmp(&b.time()).then_with(|| b.uninherited().cmp(&a.uninherited())));
    // Match osu!lazer (ControlPointInfo.cs:75): before first red line use first red line, else 1000 ms.
    let mut beat_length =
        sorted.iter().find(|tp| tp.uninherited() && tp.beat_length() > 0.0 && tp.beat_length().is_finite()).map(|tp| tp.beat_length()).unwrap_or(1000.0);
    let mut sv_multiplier = 1.0_f64;

    for tp in sorted {
        if tp.time() > start_ms {
            break;
        }
        if tp.uninherited() {
            if tp.beat_length() > 0.0 && tp.beat_length().is_finite() {
                beat_length = tp.beat_length();
            }
            sv_multiplier = 1.0;
        } else if tp.beat_length() < 0.0 && tp.beat_length().is_finite() {
            sv_multiplier = (-100.0 / tp.beat_length()).clamp(0.1, 10.0);
        }
    }

    let velocity = slider_multiplier * 100.0 * sv_multiplier;
    if velocity <= 0.0 { 0.0 } else { (length / velocity) * beat_length }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-keysounding/unit/generate.rs"]
mod tests;

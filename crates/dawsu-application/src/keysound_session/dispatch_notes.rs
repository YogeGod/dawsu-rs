//! Piano Roll note, chord, snap, transform, and object-sync action handlers.

use super::dispatch_export::export_settings_from_payload;
use crate::Application;
use dawsu_editor::tempo::Snap;
use dawsu_foundation::SongTime;
use dawsu_hitsounding::Place;
use dawsu_keysounding::chords::{ChordResolution, detect_chords, resolve_all_chords, resolve_chord};
use dawsu_keysounding::generate::preview_sync;
use dawsu_keysounding::{KeysoundNote, StrumDirection, editing};
use serde_json::{Value, json};
use std::collections::BTreeSet;

/// Handles note-editing and chord/sync actions. Returns `Ok(Some(opt_sync_result))` if handled,
/// or `Ok(None)` if `kind` belongs to another dispatcher.
pub(super) fn handle_note_action(app: &mut Application, kind: &str, track_id: Option<u64>, payload: &Value) -> Result<Option<Option<Value>>, String> {
    let mut sync_result_json: Option<Value> = None;
    match kind {
        "resolve_chord" => {
            let policy = match payload.get("policy").and_then(|v| v.as_str()).unwrap_or("flatten_polyphonic") {
                "top_note_only" | "top_only" => ChordResolution::TopNoteOnly,
                _ => ChordResolution::FlattenPolyphonic,
            };
            let target_time = payload.get("timeMs").and_then(|v| v.as_f64());
            let target_track = track_id;
            if let Some(doc) = app.doc_session.document.as_ref() {
                let conflicts = detect_chords(&app.keysound.keysounds.document, &doc.file, 10.0);
                if let Some(conflict) =
                    conflicts.iter().find(|c| target_time.is_none_or(|t| (c.time_ms - t).abs() <= 2.0) && target_track.is_none_or(|tid| c.track_id == tid))
                    && resolve_chord(&mut app.keysound.keysounds.document, conflict, policy)
                {
                    app.shell.status = format!("Resolved chord {}.", conflict.suggested_name);
                }
            }
        }
        "resolve_all_chords" => {
            let policy = match payload.get("policy").and_then(|v| v.as_str()).unwrap_or("flatten_polyphonic") {
                "top_note_only" | "top_only" => ChordResolution::TopNoteOnly,
                _ => ChordResolution::FlattenPolyphonic,
            };
            if let Some(doc) = app.doc_session.document.as_ref() {
                let count = resolve_all_chords(&mut app.keysound.keysounds.document, &doc.file, 10.0, policy);
                if count > 0 {
                    app.shell.status = format!("Resolved {count} chord conflict(s).");
                }
            }
        }
        "snap_notes_to_grid" => {
            let id = track_id.ok_or("Missing trackId")?;
            let composer = &app.doc_session.document.as_ref().ok_or("Open a difficulty first")?.composer;
            if !composer.snap_enabled {
                return Err("Snap is off".to_string());
            }
            let snap = Snap { on: true, mode: composer.snap_mode, spacing: composer.spacing };
            let mut objects: Vec<SongTime> =
                composer.hitsounds().moments().iter().filter(|moment| moment.place() != Place::NoObject).map(|moment| moment.time()).collect();
            objects.sort_by(|a, b| a.ms().total_cmp(&b.ms()));
            let tempo = composer.tempo.clone();
            let track = app.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == id).ok_or("Keysound track not found")?;
            for note in &mut track.notes {
                let length = note.duration_ms();
                // Whole milliseconds, as the roll's own drag results are.
                note.start_ms = snap.time(&tempo, &objects, SongTime::from_ms(note.start_ms)).ms().round();
                note.end_ms = note.start_ms + length;
            }
            track.sort_notes();
        }
        "add_note" => {
            let id = track_id.ok_or("Missing trackId")?;
            let start_ms = payload.get("startMs").and_then(|v| v.as_f64()).unwrap_or(0.0).max(0.0);
            let end_ms = payload.get("endMs").and_then(|v| v.as_f64()).unwrap_or(start_ms + 200.0).max(start_ms + 20.0);
            let pitch = payload.get("pitch").and_then(|v| v.as_u64()).unwrap_or(60).min(127) as u8;
            let velocity = payload.get("velocity").and_then(|v| v.as_u64()).unwrap_or(100).clamp(1, 127) as u8;
            let track = app.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == id).ok_or("Keysound track not found")?;
            track.notes.push(KeysoundNote::new(start_ms, end_ms, pitch, velocity));
            track.sort_notes();
        }
        "add_notes" => crate::keysound_ops::add_notes(app, track_id, payload)?,
        "split_notes" | "nudge_notes" | "nudge_note_edges" | "adjust_velocities" => {
            crate::keysound_edit::handle_edit_action(app, kind, track_id, payload)?;
        }
        "move_note" => {
            let id = track_id.ok_or("Missing trackId")?;
            let index = payload.get("noteIndex").and_then(|v| v.as_u64()).ok_or("Missing noteIndex")? as usize;
            let track = app.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == id).ok_or("Keysound track not found")?;
            let note = track.notes.get_mut(index).ok_or("Note index out of range")?;
            let dur = note.duration_ms().max(20.0);
            if let Some(start_ms) = payload.get("startMs").and_then(|v| v.as_f64()) {
                note.start_ms = start_ms.max(0.0);
                note.end_ms = note.start_ms + dur;
            }
            if let Some(pitch) = payload.get("pitch").and_then(|v| v.as_u64()) {
                note.pitch = pitch.min(127) as u8;
            }
            track.sort_notes();
        }
        "move_notes" => crate::keysound_ops::move_notes(app, track_id, payload)?,
        "resize_note" => {
            let id = track_id.ok_or("Missing trackId")?;
            let index = payload.get("noteIndex").and_then(|v| v.as_u64()).ok_or("Missing noteIndex")? as usize;
            let end_ms = payload.get("endMs").and_then(|v| v.as_f64()).ok_or("Missing endMs")?;
            let track = app.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == id).ok_or("Keysound track not found")?;
            let note = track.notes.get_mut(index).ok_or("Note index out of range")?;
            note.end_ms = end_ms.max(note.start_ms + 20.0);
        }
        "delete_note" => {
            let id = track_id.ok_or("Missing trackId")?;
            let index = payload.get("noteIndex").and_then(|v| v.as_u64()).ok_or("Missing noteIndex")? as usize;
            let track = app.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == id).ok_or("Keysound track not found")?;
            if index < track.notes.len() {
                track.notes.remove(index);
            }
        }
        // The roll's Erase drag: every note it crossed, as one undo step.
        "delete_notes" => {
            let id = track_id.ok_or("Missing trackId")?;
            let mut indices: Vec<usize> = payload
                .get("noteIndices")
                .and_then(|v| v.as_array())
                .ok_or("Missing noteIndices")?
                .iter()
                .filter_map(|v| v.as_u64().map(|i| i as usize))
                .collect();
            indices.sort_unstable_by(|a, b| b.cmp(a));
            indices.dedup();
            let track = app.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == id).ok_or("Keysound track not found")?;
            for index in indices {
                if index < track.notes.len() {
                    track.notes.remove(index);
                }
            }
        }
        "set_velocity" => {
            let id = track_id.ok_or("Missing trackId")?;
            let index = payload.get("noteIndex").and_then(|v| v.as_u64()).ok_or("Missing noteIndex")? as usize;
            let velocity = payload.get("velocity").and_then(|v| v.as_u64()).unwrap_or(100).clamp(1, 127) as u8;
            let track = app.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == id).ok_or("Keysound track not found")?;
            track.notes = editing::set_velocity(&track.notes, Some(&[index]), velocity);
        }
        "set_velocities" => {
            let id = track_id.ok_or("Missing trackId")?;
            let pairs = payload.get("updates").and_then(|v| v.as_array()).ok_or("Missing updates")?;
            let updates: Vec<(usize, u8)> = pairs
                .iter()
                .filter_map(|p| {
                    let a = p.as_array()?;
                    Some((a.first()?.as_u64()? as usize, a.get(1)?.as_u64()?.clamp(1, 127) as u8))
                })
                .collect();
            let track = app.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == id).ok_or("Keysound track not found")?;
            track.notes = editing::set_velocities(&track.notes, &updates);
        }
        "quantize_notes" => {
            let id = track_id.ok_or("Missing trackId")?;
            let step_ms = payload.get("stepMs").and_then(|v| v.as_f64()).unwrap_or(125.0).max(5.0);
            let track = app.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == id).ok_or("Keysound track not found")?;
            track.notes = editing::quantize_notes(&track.notes, None, step_ms, 0.0, 1.0);
            track.sort_notes();
        }
        "transpose_notes" => {
            let id = track_id.ok_or("Missing trackId")?;
            let semitones = payload.get("semitones").and_then(|v| v.as_i64()).unwrap_or(0).clamp(-127, 127) as i8;
            let track = app.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == id).ok_or("Keysound track not found")?;
            track.notes = editing::transpose_notes(&track.notes, None, semitones);
        }
        "trim_overlaps" => {
            let id = track_id.ok_or("Missing trackId")?;
            let track = app.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == id).ok_or("Keysound track not found")?;
            track.notes = editing::trim_overlaps(&track.notes);
            track.sort_notes();
        }
        "strum_notes" => {
            let id = track_id.ok_or("Missing trackId")?;
            let spread_ms = payload.get("spreadMs").and_then(|v| v.as_f64()).unwrap_or(20.0).clamp(1.0, 250.0);
            let direction = payload.get("direction").and_then(|v| v.as_str()).map(StrumDirection::from_id).unwrap_or_default();
            let tolerance_ms = payload.get("chordToleranceMs").and_then(|v| v.as_f64()).unwrap_or(15.0).clamp(0.0, 100.0);
            let indices: Option<Vec<usize>> =
                payload.get("noteIndices").and_then(|v| v.as_array()).map(|arr| arr.iter().filter_map(|n| n.as_u64().map(|i| i as usize)).collect());
            let track = app.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == id).ok_or("Keysound track not found")?;
            track.notes = editing::strum_notes(&track.notes, indices.as_deref(), spread_ms, direction, tolerance_ms);
            track.sort_notes();
        }
        "humanise_notes" => {
            let id = track_id.ok_or("Missing trackId")?;
            let timing_ms = payload.get("timingMs").and_then(|v| v.as_f64()).unwrap_or(10.0).clamp(0.0, 100.0);
            let velocity_range = payload.get("velocityRange").and_then(|v| v.as_u64()).unwrap_or(12).min(64) as u8;
            let seed = payload.get("seed").and_then(|v| v.as_u64()).unwrap_or_else(|| app.keysound.keysound_history.revision.wrapping_add(1));
            let indices: Option<Vec<usize>> =
                payload.get("noteIndices").and_then(|v| v.as_array()).map(|arr| arr.iter().filter_map(|n| n.as_u64().map(|i| i as usize)).collect());
            let track = app.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == id).ok_or("Keysound track not found")?;
            track.notes = editing::humanise_notes(&track.notes, indices.as_deref(), timing_ms, velocity_range, seed);
            track.sort_notes();
        }
        "velocity_ramp" => {
            let id = track_id.ok_or("Missing trackId")?;
            let start_ms = payload.get("startMs").and_then(|v| v.as_f64()).ok_or("Missing startMs")?;
            let end_ms = payload.get("endMs").and_then(|v| v.as_f64()).ok_or("Missing endMs")?;
            let start_vel = payload.get("startVelocity").and_then(|v| v.as_u64()).unwrap_or(64).clamp(1, 127) as u8;
            let end_vel = payload.get("endVelocity").and_then(|v| v.as_u64()).unwrap_or(110).clamp(1, 127) as u8;
            let curve = payload.get("curve").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let track = app.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == id).ok_or("Keysound track not found")?;
            track.notes = editing::apply_velocity_ramp(&track.notes, start_ms, end_ms, start_vel, end_vel, curve);
        }
        "sync_to_objects" => {
            let document = app.doc_session.document.as_ref().ok_or("Open a difficulty first.")?;
            let mut settings = export_settings_from_payload(payload);
            if let Some(max_shift) = payload.get("maxShiftMs").and_then(|v| v.as_f64())
                && max_shift.is_finite()
                && max_shift >= 0.0
            {
                settings.sync_tolerance_ms = max_shift;
            }
            let sync = if let Some(id) = track_id {
                let mut track = app.keysound.keysounds.document.tracks.iter().find(|t| t.id == id).cloned().ok_or("Keysound track not found")?;
                track.muted = false;
                track.solo = false;
                let mut scoped = app.keysound.keysounds.document.clone();
                scoped.tracks = vec![track];
                preview_sync(&scoped, &document.file, &settings)
            } else {
                preview_sync(&app.keysound.keysounds.document, &document.file, &settings)
            };
            let mut touched_tracks = BTreeSet::new();
            for placed in &sync.synced {
                if let Some(track) = app.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == placed.track_id)
                    && let Some(note) = track.notes.get_mut(placed.note_index)
                {
                    let dur = note.duration_ms();
                    let new_start = placed.target_time_ms.max(0.0);
                    note.start_ms = new_start;
                    note.end_ms = new_start + dur;
                    touched_tracks.insert(placed.track_id);
                }
            }
            for tid in touched_tracks {
                if let Some(track) = app.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == tid) {
                    track.sort_notes();
                }
            }
            sync_result_json = Some(json!({
                "syncedCount": sync.synced.len(),
                "unsyncedCount": sync.unsynced.len(),
            }));
        }
        _ => return Ok(None),
    }
    Ok(Some(sync_result_json))
}

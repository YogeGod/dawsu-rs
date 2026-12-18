//! Focused Keysounds note-editing handlers for Cubase Key Editor shortcuts and Scissor split,
//! extracted from `keysound_session.rs` to stay cleanly under the workspace LOC cap.

use crate::Application;
use dawsu_keysounding::editing;
use serde_json::Value;

const MIN_NOTE_MS: f64 = 20.0;

pub(crate) fn is_edit_action(kind: &str) -> bool {
    matches!(kind, "split_notes" | "nudge_notes" | "nudge_note_edges" | "adjust_velocities")
}

fn parse_indices(payload: &Value) -> Result<Vec<usize>, String> {
    let arr = payload.get("noteIndices").and_then(|v| v.as_array()).ok_or("Missing noteIndices")?;
    Ok(arr.iter().filter_map(|v| v.as_u64().map(|i| i as usize)).collect())
}

fn next_split_group(doc: &dawsu_keysounding::KeysoundDocument) -> u64 {
    doc.tracks.iter().flat_map(|t| t.notes.iter()).filter_map(|n| n.split_group).max().unwrap_or(0).saturating_add(1)
}

pub(crate) fn handle_edit_action(app: &mut Application, kind: &str, track_id: Option<u64>, payload: &Value) -> Result<(), String> {
    let id = track_id.ok_or("Missing trackId")?;
    match kind {
        "split_notes" => {
            let indices = parse_indices(payload)?;
            if indices.is_empty() {
                return Ok(());
            }
            let next_group = next_split_group(&app.keysound.keysounds.document);
            let repeated_step_ms = payload.get("repeatedStepMs").and_then(|v| v.as_f64());
            let track = app.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == id).ok_or("Keysound track not found")?;
            if let Some(step_ms) = repeated_step_ms {
                track.notes = editing::split_notes_repeated(&track.notes, &indices, step_ms, next_group, MIN_NOTE_MS);
            } else {
                let split_ms = payload.get("splitMs").and_then(|v| v.as_f64()).ok_or("Missing splitMs")?;
                track.notes = editing::split_notes_at(&track.notes, &indices, split_ms, next_group, MIN_NOTE_MS);
            }
        }
        "nudge_notes" => {
            let indices = parse_indices(payload)?;
            let delta_ms = payload.get("deltaMs").and_then(|v| v.as_f64()).ok_or("Missing deltaMs")?;
            if !delta_ms.is_finite() || indices.is_empty() {
                return Ok(());
            }
            let track = app.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == id).ok_or("Keysound track not found")?;
            for idx in indices {
                if let Some(note) = track.notes.get_mut(idx) {
                    let dur = note.duration_ms().max(MIN_NOTE_MS);
                    note.start_ms = (note.start_ms + delta_ms).max(0.0);
                    note.end_ms = note.start_ms + dur;
                }
            }
            track.sort_notes();
        }
        "nudge_note_edges" => {
            let indices = parse_indices(payload)?;
            if indices.is_empty() {
                return Ok(());
            }
            let delta_start = payload.get("deltaStartMs").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let delta_end = payload.get("deltaEndMs").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let track = app.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == id).ok_or("Keysound track not found")?;
            track.notes = editing::nudge_note_edges(&track.notes, &indices, delta_start, delta_end, MIN_NOTE_MS);
        }
        "adjust_velocities" => {
            let indices =
                payload.get("noteIndices").and_then(|v| v.as_array()).map(|arr| arr.iter().filter_map(|v| v.as_u64().map(|i| i as usize)).collect::<Vec<_>>());
            let delta = payload.get("delta").and_then(|v| v.as_i64()).ok_or("Missing delta")?.clamp(-127, 127) as i16;
            let track = app.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == id).ok_or("Keysound track not found")?;
            track.notes = editing::adjust_velocities(&track.notes, indices.as_deref(), delta);
        }
        _ => return Err(format!("Unknown keysound edit action: {kind}")),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use dawsu_test_support::Scratch;
    use serde_json::json;

    #[test]
    fn split_nudge_and_velocity_adjust_actions_record_single_undo_steps() {
        let scratch = Scratch::new("ks-edit-actions");
        let mut app = crate::Application::headless_with_projects(scratch.path("data"));
        let tid = app.keysounds_add_track("Lead", None);
        app.keysounds_action(&json!({ "kind": "add_note", "trackId": tid, "startMs": 100.0, "endMs": 500.0, "pitch": 60, "velocity": 80 })).unwrap();
        app.keysounds_action(&json!({ "kind": "add_note", "trackId": tid, "startMs": 150.0, "endMs": 550.0, "pitch": 64, "velocity": 90 })).unwrap();

        app.keysounds_action(&json!({ "kind": "split_notes", "trackId": tid, "noteIndices": [0, 1], "splitMs": 300.0 })).unwrap();
        assert_eq!(app.keysound.keysounds.document.tracks[0].notes.len(), 4);

        app.keysounds_action(&json!({ "kind": "undo" })).unwrap();
        assert_eq!(app.keysound.keysounds.document.tracks[0].notes.len(), 2);

        app.keysounds_action(&json!({ "kind": "nudge_notes", "trackId": tid, "noteIndices": [0, 1], "deltaMs": 50.0 })).unwrap();
        assert_eq!(app.keysound.keysounds.document.tracks[0].notes[0].start_ms, 150.0);
        assert_eq!(app.keysound.keysounds.document.tracks[0].notes[1].start_ms, 200.0);

        app.keysounds_action(&json!({ "kind": "nudge_note_edges", "trackId": tid, "noteIndices": [0], "deltaStartMs": 0.0, "deltaEndMs": 100.0 })).unwrap();
        assert_eq!(app.keysound.keysounds.document.tracks[0].notes[0].end_ms, 650.0);

        app.keysounds_action(&json!({ "kind": "adjust_velocities", "trackId": tid, "noteIndices": [0, 1], "delta": -10 })).unwrap();
        assert_eq!(app.keysound.keysounds.document.tracks[0].notes[0].velocity, 70);
        assert_eq!(app.keysound.keysounds.document.tracks[0].notes[1].velocity, 80);
    }
}

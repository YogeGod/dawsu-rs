//! Validated track and note color mutation handlers for `keysound_session::handle`.

use crate::Application;
use dawsu_hitsounding::colors::normalize_hex_color;
use serde_json::Value;

fn parse_optional_hex(payload: &Value) -> Result<Option<String>, String> {
    match payload.get("color") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => {
            if s.trim().is_empty() {
                Ok(None)
            } else {
                normalize_hex_color(s)
                    .map(Some)
                    .ok_or_else(|| format!("Invalid hex color {s:?}; expected #rrggbb."))
            }
        }
        Some(_) => Err("Color must be a #rrggbb string or null.".into()),
    }
}

pub(crate) fn set_track_color(
    app: &mut Application,
    track_id: Option<u64>,
    payload: &Value,
) -> Result<(), String> {
    let id = track_id.ok_or("Missing trackId")?;
    let color = parse_optional_hex(payload)?;
    let track = app
        .keysounds
        .document
        .tracks
        .iter_mut()
        .find(|t| t.id == id)
        .ok_or("Keysound track not found")?;
    track.color = color;
    Ok(())
}

pub(crate) fn set_note_colors(
    app: &mut Application,
    track_id: Option<u64>,
    payload: &Value,
) -> Result<(), String> {
    let id = track_id.ok_or("Missing trackId")?;
    let color = parse_optional_hex(payload)?;
    let indices: Vec<usize> = payload
        .get("noteIndices")
        .and_then(Value::as_array)
        .ok_or("Missing noteIndices")?
        .iter()
        .filter_map(|v| v.as_u64().map(|i| i as usize))
        .collect();
    let track = app
        .keysounds
        .document
        .tracks
        .iter_mut()
        .find(|t| t.id == id)
        .ok_or("Keysound track not found")?;
    for idx in indices {
        if let Some(note) = track.notes.get_mut(idx) {
            note.color = color.clone();
        }
    }
    Ok(())
}

pub(crate) fn toggle_track_flag(
    app: &mut Application,
    track_id: Option<u64>,
    solo: bool,
) -> Result<(), String> {
    let id = track_id.ok_or("Missing trackId")?;
    let track = app
        .keysounds
        .document
        .tracks
        .iter_mut()
        .find(|t| t.id == id)
        .ok_or("Keysound track not found")?;
    if solo {
        track.solo = !track.solo;
    } else {
        track.muted = !track.muted;
    }
    Ok(())
}

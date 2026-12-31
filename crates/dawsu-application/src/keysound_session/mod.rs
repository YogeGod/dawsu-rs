//! Keysounding Piano Roll editing, live note preview, VST3 instrument loading, and
//! `[Keysounds]` difficulty generation.

mod dispatch_export;
mod dispatch_notes;
mod dispatch_tracks;
#[cfg(test)]
#[path = "../../../../tests/crates/dawsu-application/unit/keysound_session/generation_tests.rs"]
mod generation_tests;
mod guard;
mod history;
pub(crate) mod performance;
#[cfg(test)]
#[path = "../../../../tests/crates/dawsu-application/unit/keysound_session/performance_listen.rs"]
mod performance_listen;
#[cfg(test)]
#[path = "../../../../tests/crates/dawsu-application/unit/keysound_session/performance_tests.rs"]
mod performance_tests;
mod persistence;
#[cfg(test)]
#[path = "../../../../tests/crates/dawsu-application/unit/keysound_session/plug_in_tests.rs"]
mod plug_in_tests;
#[cfg(test)]
#[path = "../../../../tests/crates/dawsu-application/unit/keysound_session/recording_tests.rs"]
mod recording_tests;
pub(crate) mod reference;
mod render;
mod replace;
#[cfg(test)]
#[path = "../../../../tests/crates/dawsu-application/unit/keysound_session/replace_tests.rs"]
mod replace_tests;
#[cfg(test)]
#[path = "../../../../tests/crates/dawsu-application/unit/keysound_session/review406_tests.rs"]
mod review406_tests;
#[cfg(test)]
#[path = "../../../../tests/crates/dawsu-application/unit/keysound_session/soundfont_tests.rs"]
mod soundfont_tests;
mod staged;
#[cfg(test)]
#[path = "../../../../tests/crates/dawsu-application/unit/keysound_session/version_tests.rs"]
mod version_tests;

use crate::Application;
use crate::pending::{Ledger, PendingSample};
use dawsu_audio_instruments::SampleInstrument;
use dawsu_foundation::digest::sha256_hex;
use dawsu_foundation::safe_write::{self, BackupPolicy, WriteOutcome, replace};
use dawsu_keysounding::chords::detect_chords;
use dawsu_keysounding::generate::{GeneratePlan, sync_flags};
use dawsu_keysounding::model::{ExportSettings, KeysoundDocument};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub(crate) use dispatch_export::{
    candidate_stem_taken_elsewhere, encode_clip_wav, export_settings_from_payload, numbered_sample_name, prepare_and_write_wavs, resolve_apply_batch_norm,
};
pub use history::KeysoundUndoHistory;
pub(crate) use persistence::{
    DecodedSamples, audition_soundfont_note, default_dawsuks_path_for, inspect_soundfont, load_dawsuks_from, render_soundfont_chord, reset_for_map,
    save_dawsuks_copy, save_dawsuks_to, warn_about_missing_samples,
};
pub(crate) use render::{PreparedKeysoundRenderJob, prepare_keysound_render_job, render_manifest_clips_standalone, synth_note_clip};
pub(crate) use replace::restore_unsaved_keysounds;
pub(crate) use staged::{StagedKeysoundGenerate, commit_staged_keysounds, write_staged};

pub(crate) const KEYSOUND_RENDER_RATE: u32 = 48_000;

fn is_track_audible(doc: &KeysoundDocument, track_id: u64) -> bool {
    let Some(track) = doc.tracks.iter().find(|t| t.id == track_id) else {
        return false;
    };
    if track.muted {
        return false;
    }
    let any_solo = doc.tracks.iter().any(|t| t.solo);
    !any_solo || track.solo
}

pub(crate) fn summary(app: &mut Application) -> Value {
    let loaded = app.plugins.vst3.list_loaded();
    let active_id = app
        .keysound
        .keysound_history
        .active_track_id
        .filter(|id| app.keysound.keysounds.document.tracks.iter().any(|t| t.id == *id))
        .or_else(|| app.keysound.keysounds.document.tracks.first().map(|t| t.id));
    app.keysound.keysound_history.active_track_id = active_id;
    // Which notes Generate would place on an object, so the roll can show the rest as left out.
    let synced = reference::file(app).map(|file| sync_flags(&app.keysound.keysounds.document, file, &ExportSettings::default())).unwrap_or_default();
    let chord_conflicts = reference::file(app).map(|file| detect_chords(&app.keysound.keysounds.document, file, 10.0)).unwrap_or_default();
    json!({
        "performance": performance::summary(app,active_id),
        "targetDifficulty": app.keysound.keysounds.target_difficulty,
        "sidecarAvailable": app.plugins.vst3.is_sidecar_available(),
        "revision": app.keysound.keysound_history.revision,
        "canUndo": app.keysound.keysound_history.can_undo(),
        "canRedo": app.keysound.keysound_history.can_redo(),
        "dirty": app.keysound.keysound_history.dirty,
        "activeTrackId": active_id,
        "chordConflicts": chord_conflicts,
        "tracks": app.keysound.keysounds.document.tracks.iter().map(|t| {
            let is_active = Some(t.id) == active_id;
            let is_audible = is_track_audible(&app.keysound.keysounds.document, t.id);
            let sf_presets: Vec<String> = t
                .instrument
                .soundfont_path
                .as_deref()
                .filter(|p| SampleInstrument::is_soundfont_path(Path::new(p)))
                .and_then(|p| app.keysound.keysound_history.soundfont_cache.get(Path::new(p)))
                .map(|inst| inst.summary().presets)
                .unwrap_or_default();
            let is_soundfont = t
                .instrument
                .soundfont_path
                .as_deref()
                .is_some_and(|p| SampleInstrument::is_soundfont_path(Path::new(p)));
            json!({
                "id": t.id,
                "name": t.name,
                "channel": t.channel,
                "isDrum": t.is_drum,
                "isDrumSync": t.is_drum_sync,
                "muted": t.muted,
                "solo": t.solo,
                "color": t.color,
                "noteCount": t.notes.len(),
                "instrument": t.instrument.name,
                "vst3Path": t.instrument.soundfont_path,
                "vst3Uid": t.instrument.vst3_plugin_uid,
                // A loaded VST3 instance: the Inspector's Edit instrument icon opens its window.
                "hasVst3": app.keysound.keysound_history.track_instances.contains_key(&t.id),
                "isSoundfont": is_soundfont,
                "soundfontPreset": t.instrument.program.unwrap_or(0),
                "soundfontPresets": sf_presets,
                "sustainSpans": if is_active { json!(t.sustain_spans) } else { json!([]) },
                "notes": if is_active || is_audible {
                    t.notes.iter().enumerate().map(|(index, n)| json!({
                        "index": index,
                        "startMs": n.start_ms,
                        "endMs": n.end_ms,
                        "pitch": n.pitch,
                        "velocity": n.velocity,
                        "muted": n.muted,
                        "color": n.color,
                        // true or false; null when Generate never considers the note.
                        "synced": synced.get(&(t.id, index)),
                    })).collect::<Vec<_>>()
                } else {
                    Vec::new()
                },
            })
        }).collect::<Vec<_>>(),
        "vst3Plugins": app.plugins.vst3.scanned_plugins().iter().map(|p| json!({
            "id": p.uid,
            "name": p.name,
            "vendor": p.vendor,
            "path": p.path.to_string_lossy(),
            "isInstrument": p.is_instrument,
        })).collect::<Vec<_>>(),
        "loadedPlugins": loaded,
    })
}

pub(crate) fn handle(app: &mut Application, payload: &Value) -> Result<Value, String> {
    let kind = payload.get("kind").and_then(|v| v.as_str()).unwrap_or("view");
    let track_id = payload.get("trackId").and_then(|v| v.as_u64());

    let mutating = crate::keysound_edit::is_edit_action(kind)
        || matches!(kind, "performance" | "clear_reference")
        || matches!(
            kind,
            "add_track"
                | "import_midi"
                | "delete_track"
                | "rename_track"
                | "snap_notes_to_grid"
                | "add_note"
                | "add_notes"
                | "move_note"
                | "move_notes"
                | "resize_note"
                | "delete_notes"
                | "set_velocity"
                | "set_velocities"
                | "quantize_notes"
                | "transpose_notes"
                | "strum_notes"
                | "humanise_notes"
                | "velocity_ramp"
                | "trim_overlaps"
                | "sync_to_objects"
                | "toggle_mute"
                | "toggle_solo"
                | "set_track_color"
                | "set_note_colors"
                | "load_soundfont"
                | "set_soundfont_preset"
                | "clear_instrument"
        );
    if (mutating || matches!(kind, "undo" | "redo" | "load_dawsuks")) && app.jobs.async_jobs.keysound_write.is_some() {
        return Err("Finish writing Keysounds before editing.".into());
    }
    let stops_a_plug_in = matches!(kind, "load_soundfont" | "clear_instrument" | "delete_track")
        && track_id.is_some_and(|id| app.keysound.keysound_history.track_instances.contains_key(&id));
    if stops_a_plug_in {
        // Undo starts it again with the sound it has now.
        app.remember_vst3_instruments();
    }
    let snapshot_before = mutating.then(|| app.keysound.keysounds.document.clone());
    let mut sync_result_json: Option<Value> = None;

    match kind {
        "view" => {}
        "list_references" => return reference::list(app, payload["cancel"] == true),
        "poll_key_waveform" => return performance::poll_waveform(app),
        "choose_reference" => reference::request(app, payload["name"].as_str().ok_or("Choose a sibling.")?, None)?,
        "clear_reference" => {
            app.keysound.keysounds.document.reference = None;
            app.keysound.reference = Default::default();
        }
        "performance" | "hear_performance" => performance::handle(app, payload, track_id.ok_or("Select a track.")?)?,
        "live_note_on" | "live_note_off" | "live_all_notes_off" => {
            app.handle_live_action(kind, payload)?;
            return Ok(json!({ "ok": true }));
        }
        "cancel_bounce" => {
            app.keysound.bounce_cancel.cancel();
            return Ok(json!({ "cancelled": true }));
        }
        "select_track" => {
            if app.keysound.keysound_history.active_track_id != track_id {
                app.jobs.async_jobs.keysounds_preview_rx = None;
                app.keysound.assigned_preview = None;
                if let Some(audio) = app.playback.audio.as_ref() {
                    audio.stop_auditions();
                }
                app.keysound.keysound_history.active_track_id = track_id;
                app.keysound.keysound_history.revision = app.keysound.keysound_history.revision.saturating_add(1);
                app.bump_view_revision();
            }
        }
        "undo" | "redo" => {
            if replace::step(app, kind == "undo") {
                crate::keysound_ops::on_document_changed(app, true);
                app.bump_view_revision();
            }
        }
        "save_dawsuks" => {
            let explicit_path = payload.get("path").and_then(|v| v.as_str()).map(PathBuf::from);
            let allow_overwrite = payload.get("overwrite").and_then(|v| v.as_bool()).unwrap_or(false);
            let saved = save_dawsuks_to(app, explicit_path, allow_overwrite)?;
            app.record_output_save(format!("Saved Keysound project ({}).", dawsu_foundation::display_path(&saved)));
        }
        "save_dawsuks_copy" => {
            let path = payload.get("path").and_then(|v| v.as_str()).map(PathBuf::from).ok_or("Missing .dawsuks path")?;
            let message = save_dawsuks_copy(app, path)?;
            app.record_output_save(message);
        }
        "load_dawsuks" => {
            let path = payload.get("path").and_then(|v| v.as_str()).map(PathBuf::from).ok_or("Missing .dawsuks path")?;
            app.shell.status = load_dawsuks_from(app, path)?;
            app.keysound.keysound_history.revision = app.keysound.keysound_history.revision.saturating_add(1);
            crate::keysound_ops::on_document_changed(app, true);
            app.bump_view_revision();
        }
        other => {
            if let Some(sync_res) = dispatch_notes::handle_note_action(app, other, track_id, payload)? {
                sync_result_json = sync_res;
            } else {
                match dispatch_tracks::handle_track_action(app, other, track_id, payload)? {
                    dispatch_tracks::TrackDispatch::Continue => {}
                    dispatch_tracks::TrackDispatch::Immediate(val) => return Ok(val),
                    dispatch_tracks::TrackDispatch::Unhandled => return Err(format!("Unknown keysounds action: {other}")),
                }
            }
        }
    }

    if let Some(before) = snapshot_before
        && app.keysound.keysounds.document != before
    {
        app.jobs.async_jobs.keysounds_preview_rx = None;
        app.keysound.keysound_history.record(before);
        crate::keysound_ops::on_document_changed(app, matches!(kind, "performance" | "toggle_mute" | "toggle_solo" | "delete_track" | "clear_instrument"));
        app.bump_view_revision();
    } else if matches!(kind, "load_soundfont" | "set_soundfont_preset" | "clear_instrument" | "sync_to_objects") {
        app.bump_view_revision();
    }

    let mut out = summary(app);
    if let Some(sync_result) = sync_result_json {
        out["syncResult"] = sync_result;
    }
    Ok(out)
}

#[cfg(test)]
#[path = "../../../../tests/crates/dawsu-application/unit/keysound_session/mod.rs"]
mod tests;

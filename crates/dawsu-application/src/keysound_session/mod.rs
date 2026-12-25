//! Keysounding Piano Roll editing, live note preview, VST3 instrument loading, and
//! `[Keysounds]` difficulty generation.

mod dispatch_export;
mod dispatch_notes;
mod dispatch_tracks;
#[cfg(test)]
mod generation_tests;
mod history;
mod persistence;
#[cfg(test)]
mod plug_in_tests;
#[cfg(test)]
mod recording_tests;
mod render;
mod replace;
#[cfg(test)]
mod replace_tests;
mod staged;

use crate::Application;
use crate::pending::{Ledger, PendingSample};
use dawsu_audio_instruments::SampleInstrument;
use dawsu_foundation::digest::sha256_hex;
use dawsu_foundation::safe_write::{self, BackupPolicy, WriteOutcome, replace};
use dawsu_keysounding::chords::detect_chords;
use dawsu_keysounding::generate::{GeneratePlan, plan_generate_keysounds, sync_flags};
use dawsu_keysounding::model::{ExportSettings, KeysoundDocument};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub(crate) use dispatch_export::{
    candidate_stem_taken_elsewhere, encode_clip_wav, export_settings_from_payload_pub, mapset_disk_bytes_pub, numbered_sample_name, prepare_and_write_wavs_pub,
    resolve_apply_batch_norm_pub,
};
use dispatch_export::{export_settings_from_payload, prepare_and_write_wavs, resolve_apply_batch_norm};
pub use history::KeysoundUndoHistory;
use persistence::load_cached_soundfont;
pub(crate) use persistence::{
    DecodedSamples, audition_soundfont_note, default_dawsuks_path_for, inspect_soundfont, load_dawsuks_from, render_soundfont_chord, reset_for_map,
    save_dawsuks_copy, save_dawsuks_to,
};
pub(crate) use render::{PreparedKeysoundRenderJob, prepare_keysound_render_job, render_manifest_clips, render_manifest_clips_standalone, synth_note_clip};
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
    let synced =
        app.doc_session.document.as_ref().map(|d| sync_flags(&app.keysound.keysounds.document, &d.file, &ExportSettings::default())).unwrap_or_default();
    let chord_conflicts = app.doc_session.document.as_ref().map(|d| detect_chords(&app.keysound.keysounds.document, &d.file, 10.0)).unwrap_or_default();
    json!({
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
    match kind {
        "preview_bounce" | "preview_singular_bounce" => app.check_keysound_bounce(true)?,
        "generate_keysounds" | "export_keysounds_to_hitsounds" => app.check_keysound_bounce(false)?,
        _ => {}
    }
    let track_id = payload.get("trackId").and_then(|v| v.as_u64());

    let mutating = crate::keysound_edit::is_edit_action(kind)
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
                | "delete_note"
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
                | "resolve_chord"
                | "resolve_all_chords"
                | "load_vst3"
                | "load_soundfont"
                | "set_soundfont_preset"
                | "clear_instrument"
        );
    let stops_a_plug_in = matches!(kind, "load_vst3" | "load_soundfont" | "clear_instrument" | "delete_track")
        && track_id.is_some_and(|id| app.keysound.keysound_history.track_instances.contains_key(&id));
    if stops_a_plug_in {
        // Undo starts it again with the sound it has now.
        app.remember_vst3_instruments();
    }
    let snapshot_before = mutating.then(|| app.keysound.keysounds.document.clone());
    let mut sync_result_json: Option<Value> = None;

    match kind {
        "view" => {}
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
        "preview_bounce" => return dispatch_export::preview_bounce(app, payload),
        "generate_keysounds" => return staged::generate(app, payload),
        "preview_singular_bounce" | "export_keysounds_to_hitsounds" => {
            return crate::keysound_export::handle_export_action(app, kind, payload);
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
        app.keysound.keysound_history.record(before);
        crate::keysound_ops::on_document_changed(app, matches!(kind, "toggle_mute" | "toggle_solo" | "delete_track" | "clear_instrument"));
        app.bump_view_revision();
    } else if matches!(
        kind,
        "load_vst3"
            | "load_soundfont"
            | "set_soundfont_preset"
            | "clear_instrument"
            | "sync_to_objects"
            | "resolve_chord"
            | "resolve_all_chords"
            | "preview_bounce"
    ) {
        app.bump_view_revision();
    }

    let mut out = summary(app);
    if let Some(sync_result) = sync_result_json {
        out["syncResult"] = sync_result;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_osu_format::OsuFile;
    use dawsu_test_support::Scratch;
    use std::fs;

    pub(super) fn poll_until_idle(app: &mut Application) {
        while app.jobs.busy {
            app.poll();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    fn setup_mapset(name: &str, hit_objects: &str) -> (Scratch, PathBuf, Application) {
        setup_mapset_with_timing(name, "0,500,4,1,0,100,1,0", hit_objects)
    }

    fn setup_mapset_with_timing(name: &str, timing: &str, hit_objects: &str) -> (Scratch, PathBuf, Application) {
        setup_fixture(name, timing, hit_objects, Application::with_data_root)
    }

    pub(super) fn setup_fixture(name: &str, timing: &str, hit_objects: &str, create: fn(PathBuf) -> Application) -> (Scratch, PathBuf, Application) {
        let scratch = Scratch::new(name);
        let map_dir = scratch.path("mapset");
        fs::create_dir_all(&map_dir).unwrap();
        let map_path = map_dir.join("Artist - Song (Mapper) [Hard].osu");
        let osu = format!(
            "osu file format v14\r\n[General]\r\nMode:0\r\n[Metadata]\r\nArtist:Artist\r\nTitle:Song\r\nCreator:Mapper\r\nVersion:Hard\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n[TimingPoints]\r\n{timing}\r\n[HitObjects]\r\n{hit_objects}"
        );
        fs::write(&map_path, osu.as_bytes()).unwrap();

        let mut app = create(scratch.path("data"));
        app.shell.error = None;
        app.request_open(map_path);
        poll_until_idle(&mut app);
        // Open launches a separate capture. Synchronous generation now refuses a contended lock.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while !app.has_original_snapshot() {
            assert!(std::time::Instant::now() < deadline, "opening snapshot did not finish");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        (scratch, map_dir, app)
    }

    #[test]
    fn keysound_wavs_wait_for_the_snapshot_and_failed_capture_writes_nothing() {
        let (scratch, folder, mut app) = setup_mapset("keysound-capture", "256,192,1000,1,0,0:0:0:0:\r\n");
        let tid = app.keysounds_add_track("Piano", None);
        handle(&mut app, &json!({"kind":"add_note","trackId":tid,"startMs":1000.0,"endMs":1200.0,"pitch":60,"velocity":100})).unwrap();
        let names = || fs::read_dir(&folder).unwrap().map(|e| e.unwrap().file_name()).collect::<BTreeSet<_>>();
        let before = names();
        app.shell.data_root = scratch.path("failed-root");
        let reservation = crate::original_snapshot::lock(&app.shell.data_root, &folder).unwrap();
        fs::write(app.shell.data_root.join("original-snapshots"), b"blocked").unwrap();
        app.spawn_keysounds_bounce(json!({}), false).unwrap();
        for _ in 0..5 {
            app.poll();
            assert!(app.take_keysounds_bounce_result().is_none());
        }
        assert_eq!(names(), before);
        drop(reservation);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        loop {
            app.poll();
            if let Some(result) = app.take_keysounds_bounce_result() {
                assert!(result.is_err());
                break;
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(names(), before);
        assert!(app.document().unwrap().pending.ledger().unwrap().entries().unwrap().is_empty());
    }
    #[test]
    fn piano_roll_crud_preview_and_generate_keysounds_difficulty() {
        let (_scratch, _map_dir, mut app) = setup_mapset("keysound-session", "256,192,1000,1,0,0:0:0:0:\r\n");

        let res = handle(&mut app, &json!({ "kind": "add_track", "name": "Piano" })).unwrap();
        let tid = res["tracks"][0]["id"].as_u64().unwrap();

        handle(&mut app, &json!({ "kind": "add_note", "trackId": tid, "startMs": 1005.0, "endMs": 1205.0, "pitch": 60, "velocity": 100 })).unwrap();
        handle(&mut app, &json!({ "kind": "quantize_notes", "trackId": tid, "stepMs": 125.0 })).unwrap();
        handle(&mut app, &json!({ "kind": "transpose_notes", "trackId": tid, "semitones": 2 })).unwrap();
        let res = handle(&mut app, &json!({ "kind": "preview_note", "trackId": tid, "pitch": 62, "velocity": 100 })).unwrap();
        // An audition answers with a small acknowledgement, not the whole summary.
        assert_eq!(res, json!({ "previewed": true }));
        let res = handle(&mut app, &json!({ "kind": "view" })).unwrap();
        assert_eq!(res["tracks"][0]["notes"][0]["pitch"], 62);
        assert_eq!(res["tracks"][0]["notes"][0]["startMs"], 1000.0);

        let result = handle(&mut app, &json!({ "kind": "generate_keysounds" })).unwrap();
        poll_until_idle(&mut app);
        let out_path = PathBuf::from(result["generated"]["path"].as_str().unwrap());
        assert!(out_path.is_file());
        assert_eq!(result["generated"]["syncedCount"], 1);
    }

    #[test]
    fn generate_keysounds_avoids_overwriting_existing_sample_with_different_bytes() {
        let (_scratch, map_dir, mut app) = setup_mapset("keysound-collision", "256,192,1000,1,0,0:0:0:0:\r\n");

        let res = handle(&mut app, &json!({ "kind": "add_track", "name": "Piano" })).unwrap();
        let tid = res["tracks"][0]["id"].as_u64().unwrap();
        handle(&mut app, &json!({ "kind": "add_note", "trackId": tid, "startMs": 1000.0, "endMs": 1150.0, "pitch": 60, "velocity": 100 })).unwrap();

        let doc = app.doc_session.document.as_ref().unwrap();
        let expected_plan =
            plan_generate_keysounds(&app.keysound.keysounds.document, &doc.file, "Artist - Song (Mapper) [Hard].osu", &ExportSettings::default());
        assert_eq!(expected_plan.manifest.len(), 1);
        let expected_first_name = expected_plan.manifest[0].filename.clone();
        let preexisting_bytes = b"RIFFuser-preexisting-sample";
        let preexisting_path = map_dir.join(&expected_first_name);
        fs::write(&preexisting_path, preexisting_bytes).unwrap();

        let result = handle(&mut app, &json!({ "kind": "generate_keysounds" })).unwrap();
        poll_until_idle(&mut app);

        assert_eq!(fs::read(&preexisting_path).unwrap(), preexisting_bytes);
        let expected_fallback = numbered_sample_name(&expected_first_name, 2);
        let fallback_path = map_dir.join(&expected_fallback);
        assert!(fallback_path.is_file(), "expected fallback WAV {expected_fallback}");

        let out_path = PathBuf::from(result["generated"]["path"].as_str().unwrap());
        let generated_osu = OsuFile::read(fs::read(&out_path).unwrap()).file;
        let objects = generated_osu.hit_objects();
        let hit_sample_name = objects[0].hit_sample().and_then(|s| s.filename.as_deref());
        assert_eq!(hit_sample_name, Some(expected_fallback.as_str()));

        let ledger_names: Vec<String> =
            app.doc_session.document.as_ref().unwrap().pending.ledger().unwrap().entries().unwrap().into_iter().map(|entry| entry.name).collect();
        assert_eq!(ledger_names, vec![expected_fallback.clone()]);

        // Regenerating with the same note reuses the identical fallback file without creating _3.wav.
        let fallback_bytes = fs::read(&fallback_path).unwrap();
        handle(&mut app, &json!({ "kind": "generate_keysounds" })).unwrap();
        poll_until_idle(&mut app);
        assert_eq!(fs::read(&fallback_path).unwrap(), fallback_bytes);
        assert!(!map_dir.join(numbered_sample_name(&expected_first_name, 3)).exists());
    }

    #[test]
    fn regenerate_with_fewer_notes_records_and_sweeps_unused_keysound_wav() {
        let (scratch, map_dir, mut app) = setup_mapset("keysound-sweep", "256,192,1000,1,0,0:0:0:0:\r\n256,192,1500,1,0,0:0:0:0:\r\n");

        let res = handle(&mut app, &json!({ "kind": "add_track", "name": "Piano" })).unwrap();
        let tid = res["tracks"][0]["id"].as_u64().unwrap();
        handle(&mut app, &json!({ "kind": "add_note", "trackId": tid, "startMs": 1000.0, "endMs": 1150.0, "pitch": 60, "velocity": 100 })).unwrap();
        handle(&mut app, &json!({ "kind": "add_note", "trackId": tid, "startMs": 1500.0, "endMs": 1650.0, "pitch": 64, "velocity": 100 })).unwrap();

        let first = handle(&mut app, &json!({ "kind": "generate_keysounds" })).unwrap();
        poll_until_idle(&mut app);
        assert_eq!(first["generated"]["manifestCount"], 2);

        let ledger = app.doc_session.document.as_ref().unwrap().pending.ledger().unwrap();
        let initial_entries = ledger.entries().unwrap();
        assert_eq!(initial_entries.len(), 2);
        let kept_entry = initial_entries.iter().find(|e| e.name.contains("_p060_")).unwrap().clone();
        let dropped_entry = initial_entries.iter().find(|e| e.name.contains("_p064_")).unwrap().clone();
        assert!(map_dir.join(&kept_entry.name).is_file());
        assert!(map_dir.join(&dropped_entry.name).is_file());

        // Remove the second note (pitch 64) and regenerate with fewer notes.
        handle(&mut app, &json!({ "kind": "delete_note", "trackId": tid, "noteIndex": 1 })).unwrap();
        let second = handle(&mut app, &json!({ "kind": "generate_keysounds" })).unwrap();
        poll_until_idle(&mut app);
        assert_eq!(second["generated"]["manifestCount"], 1);

        assert!(map_dir.join(&kept_entry.name).is_file());
        assert!(!map_dir.join(&dropped_entry.name).exists(), "unused keysound WAV {} should have been swept from mapset", dropped_entry.name);
        assert!(
            scratch.path("data").join("removed-samples").join(format!("{}.wav", dropped_entry.sha256)).is_file(),
            "swept keysound WAV should be preserved in removed-samples"
        );
        assert!(app.shell.status.contains("Removed 1 unused sample file"), "{}", app.shell.status);

        let remaining_names: Vec<String> = ledger.entries().unwrap().into_iter().map(|e| e.name).collect();
        assert_eq!(remaining_names, vec![kept_entry.name]);
    }

    #[test]
    fn save_dawsuks_detects_external_disk_change_and_keeps_dirty() {
        let (scratch, _map_dir, mut app) = setup_mapset("keysound-save-race", "256,192,1000,1,0,0:0:0:0:\r\n");
        let proj_path = scratch.path("my.dawsuks");
        handle(&mut app, &json!({ "kind": "add_track", "name": "Piano" })).unwrap();
        assert!(app.is_dirty(), "keysound-only edit must mark app dirty");

        handle(&mut app, &json!({ "kind": "save_dawsuks", "path": proj_path.to_string_lossy() })).unwrap();
        assert!(!app.is_dirty());

        // External process modifies the .dawsuks file on disk.
        let external = b"{\"version\":1,\"external\":true}";
        fs::write(&proj_path, external).unwrap();

        handle(&mut app, &json!({ "kind": "add_track", "name": "Bass" })).unwrap();
        assert!(app.is_dirty());

        let err = handle(&mut app, &json!({ "kind": "save_dawsuks" })).unwrap_err();
        assert!(err.contains("changed on disk"), "unexpected err: {err}");
        assert!(app.is_dirty(), "failed save must keep dirty flag true");
        assert_eq!(fs::read(&proj_path).unwrap(), external, "external bytes must stay intact");
    }

    #[test]
    fn switching_maps_resets_keysounds_and_auto_restores_bound_project() {
        let (scratch, map_dir, mut app) = setup_mapset("keysound-map-switch", "256,192,1000,1,0,0:0:0:0:\r\n");
        let map_a = app.doc_session.document.as_ref().unwrap().path.clone();
        let map_b = map_dir.join("Artist - Song (Mapper) [Normal].osu");
        fs::write(
            &map_b,
            b"osu file format v14\r\n[General]\r\nMode:0\r\n[Metadata]\r\nArtist:Artist\r\nTitle:Song\r\nCreator:Mapper\r\nVersion:Normal\r\n[TimingPoints]\r\n0,500,4,1,0,100,1,0\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n",
        )
        .unwrap();

        // Add & save keysounds on map A via app.save() (keysound-only dirty save!).
        handle(&mut app, &json!({ "kind": "add_track", "name": "Map A Lead" })).unwrap();
        assert!(app.is_dirty());
        app.save();
        poll_until_idle(&mut app);
        assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
        assert!(!app.is_dirty(), "app.save() should save dirty keysounds and clear dirty");

        // Switch to map B -> map A's tracks and project_path must NOT leak into map B!
        app.request_open(map_b.clone());
        poll_until_idle(&mut app);
        assert!(app.keysound.keysounds.document.tracks.is_empty());
        assert!(app.keysound.keysound_history.project_path.is_none());

        // Switch back to map A -> bound .dawsuks auto-restores cleanly!
        app.request_open(map_a);
        poll_until_idle(&mut app);
        assert_eq!(app.keysound.keysounds.document.tracks.len(), 1);
        assert_eq!(app.keysound.keysounds.document.tracks[0].name, "Map A Lead");
        assert!(!app.is_dirty());
        let _ = scratch;
    }

    #[test]
    fn wav_preview_bounce_and_generate_keysounds_match_normalization_and_duration() {
        let (_scratch, map_dir, mut app) = setup_mapset("keysound-wav-norm-parity", "256,192,1000,1,0,0:0:0:0:\r\n");
        let res = handle(&mut app, &json!({ "kind": "add_track", "name": "Lead" })).unwrap();
        let tid = res["tracks"][0]["id"].as_u64().unwrap();
        // 1200 ms sustained note (> old 500 ms cap!).
        handle(&mut app, &json!({ "kind": "add_note", "trackId": tid, "startMs": 1000.0, "endMs": 2200.0, "pitch": 60, "velocity": 64 })).unwrap();

        let preview = handle(&mut app, &json!({ "kind": "preview_bounce", "format": "wav16" })).unwrap();
        let preview_sample = &preview["bouncePreview"]["samples"][0];
        let preview_peak = preview_sample["peakDbfs"].as_f64().unwrap();
        let preview_dur = preview_sample["durationMs"].as_u64().unwrap();
        assert!(preview_dur >= 1000, "sustained note must not be capped at 500 ms, got {preview_dur} ms");

        let generated = handle(&mut app, &json!({ "kind": "generate_keysounds", "format": "wav16" })).unwrap();
        poll_until_idle(&mut app);
        let filename = preview_sample["filename"].as_str().unwrap();
        let wav_path = map_dir.join(filename);
        let decoded = dawsu_audio::decode(&wav_path).unwrap();
        let actual_peak = decoded.samples.iter().fold(0.0f32, |a, &b| a.max(b.abs()));
        let actual_peak_dbfs = 20.0 * f64::from(actual_peak).log10();
        assert!(
            (actual_peak_dbfs - preview_peak).abs() < 0.2,
            "WAV preview ({preview_peak:.2} dBFS) and committed WAV ({actual_peak_dbfs:.2} dBFS) must match"
        );
        let _ = generated;
    }

    // Keysounds › Import .mid… makes one track per MIDI track and channel (TDD Keysounding 7),
    // with the notes at their song times; one undo takes the import back.
    #[test]
    fn import_midi_adds_one_keysound_track_per_midi_channel_with_undo() {
        let (scratch, _map_dir, mut app) = setup_mapset("keysound-midi-import", "256,192,1000,1,0,0:0:0:0:\r\n");
        // 120 BPM, 480 ticks a quarter: channel 0 plays C4 at 0 ms, channel 1 plays E4 at 500 ms.
        let track: Vec<u8> = [
            &[0x00, 0xFF, 0x51, 0x03, 0x07, 0xA1, 0x20][..],
            &[0x00, 0x90, 60, 100, 0x83, 0x60, 0x80, 60, 0][..],
            &[0x00, 0x91, 64, 90, 0x83, 0x60, 0x81, 64, 0, 0x00, 0xFF, 0x2F, 0x00][..],
        ]
        .concat();
        let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\x01\xE0MTrk".to_vec();
        bytes.extend_from_slice(&(track.len() as u32).to_be_bytes());
        bytes.extend_from_slice(&track);
        let mid = scratch.path("melody.mid");
        fs::write(&mid, bytes).unwrap();

        let view = handle(&mut app, &json!({ "kind": "import_midi", "path": mid.to_string_lossy() })).unwrap();
        let tracks = view["tracks"].as_array().unwrap();
        assert_eq!(tracks.len(), 2, "one track per channel");
        let starts: Vec<(f64, u64)> =
            tracks.iter().flat_map(|t| t["notes"].as_array().unwrap().iter().map(|n| (n["startMs"].as_f64().unwrap(), n["pitch"].as_u64().unwrap()))).collect();
        assert_eq!(starts, [(0.0, 60), (500.0, 64)]);
        assert_eq!(view["activeTrackId"], tracks[0]["id"]);

        handle(&mut app, &json!({ "kind": "undo" })).unwrap();
        assert!(app.keysound.keysounds.document.tracks.is_empty(), "one undo removes the import");
    }

    #[test]
    fn midi_record_commits_to_active_keysound_track_with_undo() {
        let (_scratch, _map_dir, mut app) = setup_mapset("keysound-midi-active", "256,192,1000,1,0,0:0:0:0:\r\n");
        let r1 = handle(&mut app, &json!({ "kind": "add_track", "name": "Track 1" })).unwrap();
        let t1 = r1["tracks"][0]["id"].as_u64().unwrap();
        let r2 = handle(&mut app, &json!({ "kind": "add_track", "name": "Track 2" })).unwrap();
        let t2 = r2["tracks"][1]["id"].as_u64().unwrap();
        handle(&mut app, &json!({ "kind": "select_track", "trackId": t2 })).unwrap();

        // Arm in Keysounds, inject one note, disarm via toggle_midi_recording.
        app.set_keysounds_playback(true);
        app.toggle_midi_recording(None, None, None).unwrap();
        app.keysound.midi_recorder.record_event(1000.0, dawsu_audio_instruments::MidiInputEvent::NoteOn { channel: 0, pitch: 64, velocity: 100 });
        app.toggle_midi_recording(None, None, None).unwrap();

        assert_eq!(app.keysound.keysounds.document.tracks.iter().find(|t| t.id == t1).unwrap().notes.len(), 0);
        assert_eq!(app.keysound.keysounds.document.tracks.iter().find(|t| t.id == t2).unwrap().notes.len(), 1);
        assert!(app.keysound.keysound_history.can_undo());

        handle(&mut app, &json!({ "kind": "undo" })).unwrap();
        assert_eq!(app.keysound.keysounds.document.tracks.iter().find(|t| t.id == t2).unwrap().notes.len(), 0);
    }

    #[test]
    fn notes_of_one_job_read_a_shared_sfz_sample_once() {
        let scratch = Scratch::new("keysound-sfz-read-once");
        let (wav, sfz) = (scratch.path("tone.wav"), scratch.path("lead.sfz"));
        let tone: Vec<f32> = (0..9600).map(|i| (i as f32 * 0.03).sin() * 0.7).collect();
        dawsu_audio_instruments::write_wav_i16(&wav, &tone, 48_000, None).unwrap();
        fs::write(&sfz, "<region> lokey=36 hikey=84 pitch_keycenter=69 sample=tone.wav\n").unwrap();
        let instrument = dawsu_audio_instruments::SampleInstrument::load(&sfz).unwrap();
        let render = |pitch, decoded: &mut DecodedSamples| render_soundfont_chord(&instrument, 0, &[pitch], 100, 60.0, 48_000, decoded).unwrap();

        let mut job = DecodedSamples::default();
        let first = render(69, &mut job);
        assert!(first.iter().any(|s| s.abs() > 0.05));
        // Without the file, only a job that already read it still plays the sample.
        fs::remove_file(&wav).unwrap();
        assert_eq!(render(69, &mut job), first);
        assert!(!render(72, &mut job).is_empty(), "another pitch uses the same sample");
        assert!(render(69, &mut DecodedSamples::default()).is_empty(), "the next job reads the file again");
    }

    #[test]
    fn sfz_soundfont_loads_previews_and_bounces_keysounds_without_vst3_sidecar() {
        let (scratch, map_dir, mut app) = setup_mapset("keysound-sfz-bounce", "256,192,1000,1,0,0:0:0:0:\r\n");
        let sfz_dir = scratch.dir().join("sfz-bank");
        fs::create_dir_all(&sfz_dir).unwrap();
        let wav_path = sfz_dir.join("tone.wav");
        let mut stereo = Vec::with_capacity(4800 * 2);
        for i in 0..4800 {
            let v = (2.0 * std::f32::consts::PI * 440.0 * i as f32 / 48_000.0).sin() * 0.7;
            stereo.push(v);
            stereo.push(v);
        }
        dawsu_audio_instruments::write_wav_i16(&wav_path, &stereo, 48_000, None).unwrap();
        let sfz_path = sfz_dir.join("lead.sfz");
        fs::write(&sfz_path, "<region> lokey=36 hikey=84 pitch_keycenter=69 sample=tone.wav\n").unwrap();

        let summary_inspected = app.inspect_soundfont_file(&sfz_path).unwrap();
        assert_eq!(summary_inspected.format, "sfz");
        assert_eq!(summary_inspected.region_count, 1);

        let r = handle(&mut app, &json!({ "kind": "add_track", "name": "SFZ Lead" })).unwrap();
        let tid = r["tracks"][0]["id"].as_u64().unwrap();
        let loaded = handle(
            &mut app,
            &json!({
                "kind": "load_soundfont",
                "trackId": tid,
                "path": sfz_path.to_string_lossy(),
                "presetIndex": 0
            }),
        )
        .unwrap();
        assert_eq!(loaded["tracks"][0]["isSoundfont"], json!(true));

        handle(&mut app, &json!({ "kind": "add_note", "trackId": tid, "startMs": 1000.0, "endMs": 1150.0, "pitch": 69, "velocity": 110 })).unwrap();
        // Preview works cleanly without a VST3 sidecar.
        handle(&mut app, &json!({ "kind": "preview_note", "trackId": tid, "pitch": 69, "velocity": 100 })).unwrap();

        let preview = handle(&mut app, &json!({ "kind": "preview_bounce", "format": "wav16" })).unwrap();
        let filename = preview["bouncePreview"]["samples"][0]["filename"].as_str().unwrap().to_string();
        handle(&mut app, &json!({ "kind": "generate_keysounds", "format": "wav16" })).unwrap();
        poll_until_idle(&mut app);

        let bounced = dawsu_audio::decode(&map_dir.join(&filename)).unwrap();
        let peak = bounced.samples.iter().fold(0.0_f32, |m, &s| m.max(s.abs()));
        assert!(peak > 0.05, "SFZ bounced WAV must contain non-zero rendered audio, got peak {peak}");
    }

    #[test]
    fn live_tap_lane_and_toggle_tap_recording_commit_in_one_undo_step() {
        let (_scratch, _map_dir, mut app) = setup_mapset("live-tap-record", "256,192,1000,1,0,0:0:0:0:\r\n");
        app.reset_fresh_open_for_tests();
        let before = app.document().unwrap().composer.hitsounds().moments().len();

        // Tapping while unarmed auditions only and does not buffer or edit the map.
        app.seek(1122.0);
        assert!(app.tap_lane(0));
        assert_eq!(app.tap_recorded_count(), 0);
        assert_eq!(app.document().unwrap().composer.hitsounds().moments().len(), before);

        // Arm, tap two lanes at different playhead times, then disarm -> commits as one Undo step.
        let armed = app.toggle_tap_recording().unwrap();
        assert!(armed.armed);
        assert!(app.tap_recording_armed());

        app.seek(1122.0);
        assert!(app.tap_lane(0));
        app.seek(1495.0);
        assert!(app.tap_lane(1));
        assert_eq!(app.tap_recorded_count(), 2);

        let done = app.toggle_tap_recording().unwrap();
        assert!(!done.armed);
        assert_eq!(done.committed_taps, 2);
        assert_eq!(app.tap_recorded_count(), 0);
        assert_eq!(app.document().unwrap().composer.hitsounds().moments().len(), before + 2);

        app.command("undo");
        assert_eq!(app.document().unwrap().composer.hitsounds().moments().len(), before);
    }

    #[test]
    fn record_button_stops_tap_recording_armed_from_the_playback_menu() {
        let (_scratch, _map_dir, mut app) = setup_mapset("record-stops-tap", "256,192,1000,1,0,0:0:0:0:\r\n");
        app.reset_fresh_open_for_tests();
        let before = app.document().unwrap().composer.hitsounds().moments().len();

        // Playback › Tap record arms; the transport's Record button must stop and commit.
        assert!(app.toggle_tap_recording().unwrap().armed);
        app.seek(1122.0);
        assert!(app.tap_lane(0));
        let done = app.toggle_midi_recording(None, None, None).unwrap();
        assert!(!done.armed);
        assert_eq!(done.committed_notes, 1);
        assert!(!app.tap_recording_armed());
        assert_eq!(app.document().unwrap().composer.hitsounds().moments().len(), before + 1);
    }

    #[test]
    fn a_tap_take_lands_when_its_pass_ends_and_recording_stays_armed_for_the_next() {
        let (_scratch, _map_dir, mut app) = setup_mapset("tap-take-per-pass", "256,192,1000,1,0,0:0:0:0:\r\n");
        app.reset_fresh_open_for_tests();
        let before = app.document().unwrap().composer.hitsounds().moments().len();
        app.toggle_tap_recording().unwrap();
        app.seek(1122.0);
        assert!(app.tap_lane(0));
        app.seek(1495.0);
        assert!(app.tap_lane(1));
        // Stopping playback ends the pass: the taps show on the timeline at once, as one Undo step.
        app.commit_tap_take();
        assert_eq!(app.tap_recorded_count(), 0);
        assert!(app.tap_recording_armed(), "still armed for the next pass");
        assert_eq!(app.document().unwrap().composer.hitsounds().moments().len(), before + 2);
        assert!(app.shell.status.starts_with("Recorded 2 taps."), "{}", app.shell.status);
        // A second pass is its own Undo step.
        app.seek(1700.0);
        assert!(app.tap_lane(0));
        app.commit_tap_take();
        assert_eq!(app.document().unwrap().composer.hitsounds().moments().len(), before + 3);
        app.command("undo");
        assert_eq!(app.document().unwrap().composer.hitsounds().moments().len(), before + 2);
        // Disarming with nothing buffered commits nothing more.
        let done = app.toggle_tap_recording().unwrap();
        assert_eq!(done.committed_taps, 0);
        // An empty pass changes nothing.
        let status = app.shell.status.clone();
        app.commit_tap_take();
        assert_eq!(app.shell.status, status);
    }

    #[test]
    fn toggle_tap_disarm_commits_armed_midi_and_unarmed_taps_capture_retrospectively() {
        let (_scratch, _map_dir, mut app) = setup_mapset("retro-and-disarm", "256,192,1000,1,0,0:0:0:0:\r\n");
        app.reset_fresh_open_for_tests();
        let before = app.document().unwrap().composer.hitsounds().moments().len();

        // 1. Disarming via toggle_tap_recording when midi_recorder is armed commits armed MIDI notes.
        app.toggle_midi_recording(None, None, None).unwrap();
        app.keysound.midi_recorder.record_event(1122.0, dawsu_audio_instruments::MidiInputEvent::NoteOn { channel: 9, pitch: 36, velocity: 100 });
        let done = app.toggle_tap_recording().unwrap();
        assert!(!done.armed);
        assert_eq!(done.committed_taps, 1);
        assert_eq!(app.document().unwrap().composer.hitsounds().moments().len(), before + 1);
        app.command("undo");
        assert_eq!(app.document().unwrap().composer.hitsounds().moments().len(), before);

        // Drain anything already in retrospective from step 1, then test unarmed capture.
        let _ = app.keysound.midi_recorder.take_retrospective();
        app.seek(1495.0);
        assert!(app.tap_lane(1));
        app.keysound.midi_recorder.record_retrospective_event(1998.0, dawsu_audio_instruments::MidiInputEvent::NoteOn { channel: 9, pitch: 36, velocity: 110 });
        let captured = app.capture_retrospective(None, None).unwrap();
        assert_eq!(captured.committed_hits, 2);
        assert_eq!(app.document().unwrap().composer.hitsounds().moments().len(), before + 2);

        // Single Undo removes both the retrospective tap and MIDI hit together.
        app.command("undo");
        assert_eq!(app.document().unwrap().composer.hitsounds().moments().len(), before);
    }

    #[test]
    fn toggle_mute_and_toggle_solo_control_audibility_and_undo() {
        let (_scratch, _map_dir, mut app) = setup_mapset("keysound-mute-solo", "256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:\r\n");

        let r1 = handle(&mut app, &json!({ "kind": "add_track", "name": "Lead" })).unwrap();
        let t1 = r1["tracks"][0]["id"].as_u64().unwrap();
        let r2 = handle(&mut app, &json!({ "kind": "add_track", "name": "Pad" })).unwrap();
        let t2 = r2["tracks"][1]["id"].as_u64().unwrap();

        assert_eq!(r2["tracks"][0]["muted"], json!(false));
        assert_eq!(r2["tracks"][0]["solo"], json!(false));
        assert_eq!(r2["tracks"][1]["muted"], json!(false));
        assert_eq!(r2["tracks"][1]["solo"], json!(false));

        handle(&mut app, &json!({ "kind": "add_note", "trackId": t1, "startMs": 1000.0, "endMs": 1200.0, "pitch": 60, "velocity": 100 })).unwrap();
        handle(&mut app, &json!({ "kind": "add_note", "trackId": t2, "startMs": 2000.0, "endMs": 2200.0, "pitch": 64, "velocity": 100 })).unwrap();

        // Mute track 1 -> only track 2 is audible in preview_bounce.
        let muted = handle(&mut app, &json!({ "kind": "toggle_mute", "trackId": t1 })).unwrap();
        assert_eq!(muted["tracks"][0]["muted"], json!(true));
        assert_eq!(muted["tracks"][0]["solo"], json!(false));
        assert!(!is_track_audible(&app.keysound.keysounds.document, t1));
        assert!(is_track_audible(&app.keysound.keysounds.document, t2));
        let preview = handle(&mut app, &json!({ "kind": "preview_bounce", "format": "wav16" })).unwrap();
        assert_eq!(preview["bouncePreview"]["sourceNotes"], json!(1));

        // Undo unmutes track 1.
        let unmuted = handle(&mut app, &json!({ "kind": "undo" })).unwrap();
        assert_eq!(unmuted["tracks"][0]["muted"], json!(false));
        assert!(is_track_audible(&app.keysound.keysounds.document, t1));

        // Solo track 1 -> only track 1 is audible.
        let soloed = handle(&mut app, &json!({ "kind": "toggle_solo", "trackId": t1 })).unwrap();
        assert_eq!(soloed["tracks"][0]["solo"], json!(true));
        assert_eq!(soloed["tracks"][1]["solo"], json!(false));
        assert!(is_track_audible(&app.keysound.keysounds.document, t1));
        assert!(!is_track_audible(&app.keysound.keysounds.document, t2));
        let preview = handle(&mut app, &json!({ "kind": "preview_bounce", "format": "wav16" })).unwrap();
        assert_eq!(preview["bouncePreview"]["sourceNotes"], json!(1));

        // Muting the only soloed track silences everything (soloed && !muted).
        handle(&mut app, &json!({ "kind": "toggle_mute", "trackId": t1 })).unwrap();
        assert!(!is_track_audible(&app.keysound.keysounds.document, t1));
        assert!(!is_track_audible(&app.keysound.keysounds.document, t2));
        let preview = handle(&mut app, &json!({ "kind": "preview_bounce", "format": "wav16" })).unwrap();
        assert_eq!(preview["bouncePreview"]["sourceNotes"], json!(0));

        // Two undos restore both mute and solo.
        let after_undo1 = handle(&mut app, &json!({ "kind": "undo" })).unwrap();
        assert_eq!(after_undo1["tracks"][0]["muted"], json!(false));
        assert_eq!(after_undo1["tracks"][0]["solo"], json!(true));
        let after_undo2 = handle(&mut app, &json!({ "kind": "undo" })).unwrap();
        assert_eq!(after_undo2["tracks"][0]["solo"], json!(false));
        assert!(is_track_audible(&app.keysound.keysounds.document, t1));
        assert!(is_track_audible(&app.keysound.keysounds.document, t2));
    }

    #[test]
    fn sync_to_objects_moves_notes_preserving_duration_and_supports_undo() {
        let (_scratch, _map_dir, mut app) = setup_mapset("keysound-sync-to-objects", "256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:\r\n");

        let r = handle(&mut app, &json!({ "kind": "add_track", "name": "Piano" })).unwrap();
        let tid = r["tracks"][0]["id"].as_u64().unwrap();

        handle(&mut app, &json!({ "kind": "add_note", "trackId": tid, "startMs": 1015.0, "endMs": 1265.0, "pitch": 60, "velocity": 100 })).unwrap();
        handle(&mut app, &json!({ "kind": "add_note", "trackId": tid, "startMs": 1980.0, "endMs": 2130.0, "pitch": 64, "velocity": 100 })).unwrap();
        handle(&mut app, &json!({ "kind": "add_note", "trackId": tid, "startMs": 3500.0, "endMs": 3700.0, "pitch": 67, "velocity": 100 })).unwrap();

        let synced = handle(&mut app, &json!({ "kind": "sync_to_objects", "trackId": tid, "maxShiftMs": 30.0 })).unwrap();
        assert_eq!(synced["syncResult"]["syncedCount"], json!(2));
        assert_eq!(synced["syncResult"]["unsyncedCount"], json!(1));
        assert_eq!(synced["dirty"], json!(true));
        assert_eq!(synced["canUndo"], json!(true));

        let notes = synced["tracks"][0]["notes"].as_array().unwrap();
        assert_eq!(notes[0]["startMs"], json!(1000.0));
        assert_eq!(notes[0]["endMs"], json!(1250.0));
        assert_eq!(notes[1]["startMs"], json!(2000.0));
        assert_eq!(notes[1]["endMs"], json!(2150.0));
        assert_eq!(notes[2]["startMs"], json!(3500.0));
        assert_eq!(notes[2]["endMs"], json!(3700.0));

        // Undo reverts all synced note positions in one step.
        let undone = handle(&mut app, &json!({ "kind": "undo" })).unwrap();
        let undone_notes = undone["tracks"][0]["notes"].as_array().unwrap();
        assert_eq!(undone_notes[0]["startMs"], json!(1015.0));
        assert_eq!(undone_notes[0]["endMs"], json!(1265.0));
        assert_eq!(undone_notes[1]["startMs"], json!(1980.0));
        assert_eq!(undone_notes[1]["endMs"], json!(2130.0));
    }

    #[test]
    fn trim_overlaps_shortens_overlapping_same_pitch_notes_and_supports_undo() {
        let (_scratch, _map_dir, mut app) = setup_mapset("keysound-trim-overlaps", "256,192,1000,1,0,0:0:0:0:\r\n");

        let r = handle(&mut app, &json!({ "kind": "add_track", "name": "Synth" })).unwrap();
        let tid = r["tracks"][0]["id"].as_u64().unwrap();

        handle(&mut app, &json!({ "kind": "add_note", "trackId": tid, "startMs": 1000.0, "endMs": 1500.0, "pitch": 60, "velocity": 100 })).unwrap();
        handle(&mut app, &json!({ "kind": "add_note", "trackId": tid, "startMs": 1100.0, "endMs": 1400.0, "pitch": 64, "velocity": 100 })).unwrap();
        handle(&mut app, &json!({ "kind": "add_note", "trackId": tid, "startMs": 1250.0, "endMs": 1600.0, "pitch": 60, "velocity": 100 })).unwrap();

        let trimmed = handle(&mut app, &json!({ "kind": "trim_overlaps", "trackId": tid })).unwrap();
        assert_eq!(trimmed["dirty"], json!(true));
        assert_eq!(trimmed["canUndo"], json!(true));
        let notes = trimmed["tracks"][0]["notes"].as_array().unwrap();
        assert_eq!(notes[0]["startMs"], json!(1000.0));
        assert_eq!(notes[0]["endMs"], json!(1250.0));
        assert_eq!(notes[1]["startMs"], json!(1100.0));
        assert_eq!(notes[1]["endMs"], json!(1400.0));
        assert_eq!(notes[2]["startMs"], json!(1250.0));
        assert_eq!(notes[2]["endMs"], json!(1600.0));

        let undone = handle(&mut app, &json!({ "kind": "undo" })).unwrap();
        let undone_notes = undone["tracks"][0]["notes"].as_array().unwrap();
        assert_eq!(undone_notes[0]["startMs"], json!(1000.0));
        assert_eq!(undone_notes[0]["endMs"], json!(1500.0));
    }

    #[test]
    fn summary_emits_audible_sibling_track_notes_for_ghosts() {
        let (_scratch, _map_dir, mut app) = setup_mapset("keysound-ghost-notes", "256,192,1000,1,0,0:0:0:0:\r\n");

        let r1 = handle(&mut app, &json!({ "kind": "add_track", "name": "Lead" })).unwrap();
        let t1 = r1["tracks"][0]["id"].as_u64().unwrap();
        handle(&mut app, &json!({ "kind": "add_note", "trackId": t1, "startMs": 500.0, "endMs": 750.0, "pitch": 60, "velocity": 100 })).unwrap();

        let r2 = handle(&mut app, &json!({ "kind": "add_track", "name": "Pad" })).unwrap();
        let t2 = r2["tracks"][1]["id"].as_u64().unwrap();
        handle(&mut app, &json!({ "kind": "add_note", "trackId": t2, "startMs": 1000.0, "endMs": 1500.0, "pitch": 64, "velocity": 90 })).unwrap();

        // Active track is t2, but t1 is audible so summary includes t1's notes too.
        let view = handle(&mut app, &json!({ "kind": "view" })).unwrap();
        assert_eq!(view["activeTrackId"], json!(t2));
        assert_eq!(view["tracks"][0]["notes"].as_array().unwrap().len(), 1);
        assert_eq!(view["tracks"][1]["notes"].as_array().unwrap().len(), 1);

        // Muting t1 suppresses its notes in summary.
        let muted = handle(&mut app, &json!({ "kind": "toggle_mute", "trackId": t1 })).unwrap();
        assert!(muted["tracks"][0]["notes"].as_array().unwrap().is_empty());
        assert_eq!(muted["tracks"][1]["notes"].as_array().unwrap().len(), 1);

        // Unmute t1, then solo t2 (active): sibling t1 is excluded by solo while active t2 stays visible.
        handle(&mut app, &json!({ "kind": "toggle_mute", "trackId": t1 })).unwrap();
        let solo = handle(&mut app, &json!({ "kind": "toggle_solo", "trackId": t2 })).unwrap();
        assert!(solo["tracks"][0]["notes"].as_array().unwrap().is_empty());
        assert_eq!(solo["tracks"][1]["notes"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn strum_humanise_and_velocity_ramp_mutate_with_single_undo_steps() {
        let (_scratch, _map_dir, mut app) = setup_mapset("keysound-strum-humanise-ramp", "256,192,1000,1,0,0:0:0:0:\r\n");

        let r = handle(&mut app, &json!({ "kind": "add_track", "name": "Keys" })).unwrap();
        let tid = r["tracks"][0]["id"].as_u64().unwrap();

        for pitch in [60u8, 64, 67] {
            handle(&mut app, &json!({ "kind": "add_note", "trackId": tid, "startMs": 1000.0, "endMs": 1250.0, "pitch": pitch, "velocity": 80 })).unwrap();
        }

        // 1. Strum
        let strummed = handle(&mut app, &json!({ "kind": "strum_notes", "trackId": tid, "spreadMs": 20.0, "direction": "up" })).unwrap();
        let notes = strummed["tracks"][0]["notes"].as_array().unwrap();
        assert_eq!(notes[0]["startMs"], json!(1000.0));
        assert_eq!(notes[1]["startMs"], json!(1020.0));
        assert_eq!(notes[2]["startMs"], json!(1040.0));

        // 2. Velocity ramp across [1000, 1040]
        let ramped = handle(
            &mut app,
            &json!({
                "kind": "velocity_ramp",
                "trackId": tid,
                "startMs": 1000.0,
                "endMs": 1040.0,
                "startVelocity": 40,
                "endVelocity": 120,
                "curve": 0.0
            }),
        )
        .unwrap();
        let rnotes = ramped["tracks"][0]["notes"].as_array().unwrap();
        assert_eq!(rnotes[0]["velocity"], json!(40));
        assert_eq!(rnotes[1]["velocity"], json!(80));
        assert_eq!(rnotes[2]["velocity"], json!(120));

        // Undo velocity ramp cleanly in one step.
        let undone_ramp = handle(&mut app, &json!({ "kind": "undo" })).unwrap();
        assert_eq!(undone_ramp["tracks"][0]["notes"][0]["velocity"], json!(80));
        assert_eq!(undone_ramp["tracks"][0]["notes"][2]["velocity"], json!(80));

        // 3. Humanise with fixed seed & undo in one step.
        let humanised = handle(&mut app, &json!({ "kind": "humanise_notes", "trackId": tid, "timingMs": 5.0, "velocityRange": 10, "seed": 77 })).unwrap();
        let hnotes = humanised["tracks"][0]["notes"].as_array().unwrap();
        assert_ne!(hnotes, undone_ramp["tracks"][0]["notes"].as_array().unwrap());

        let undone_humanise = handle(&mut app, &json!({ "kind": "undo" })).unwrap();
        assert_eq!(undone_humanise["tracks"][0]["notes"][1]["startMs"], json!(1020.0));
        let undone_strum = handle(&mut app, &json!({ "kind": "undo" })).unwrap();
        assert_eq!(undone_strum["tracks"][0]["notes"][2]["startMs"], json!(1000.0));
    }

    fn add_test_note(app: &mut Application, tid: u64, start_ms: f64, end_ms: f64) -> Value {
        handle(app, &json!({ "kind": "add_note", "trackId": tid, "startMs": start_ms, "endMs": end_ms, "pitch": 60, "velocity": 100 })).unwrap()
    }

    #[test]
    fn summary_marks_each_note_synced_unsynced_or_not_considered() {
        let (_scratch, _map_dir, mut app) = setup_mapset("keysound-synced-flag", "256,192,1000,1,0,0:0:0:0:\r\n");
        let res = handle(&mut app, &json!({ "kind": "add_track", "name": "Lead" })).unwrap();
        let tid = res["tracks"][0]["id"].as_u64().unwrap();
        add_test_note(&mut app, tid, 1000.0, 1100.0);
        let res = add_test_note(&mut app, tid, 1500.0, 1600.0);
        assert_eq!(res["tracks"][0]["notes"][0]["synced"], json!(true), "a note on an object");
        assert_eq!(res["tracks"][0]["notes"][1]["synced"], json!(false), "a note 500 ms from any object");

        // The flags are what Generate then does.
        let result = handle(&mut app, &json!({ "kind": "generate_keysounds" })).unwrap();
        poll_until_idle(&mut app);
        assert_eq!(result["generated"]["syncedCount"], 1);
        assert_eq!(result["generated"]["unsyncedCount"], 1);

        // Generate never considers a muted track, so its notes are neither synced nor unsynced.
        let res = handle(&mut app, &json!({ "kind": "toggle_mute", "trackId": tid })).unwrap();
        assert_eq!(res["tracks"][0]["notes"][0]["synced"], Value::Null);
        assert_eq!(res["tracks"][0]["notes"][1]["synced"], Value::Null);
    }

    #[test]
    fn rename_track_changes_the_name_rejects_an_empty_one_and_undoes() {
        let (_scratch, _map_dir, mut app) = setup_mapset("keysound-rename-track", "256,192,1000,1,0,0:0:0:0:\r\n");
        let res = handle(&mut app, &json!({ "kind": "add_track", "name": "Lead" })).unwrap();
        let tid = res["tracks"][0]["id"].as_u64().unwrap();

        let res = handle(&mut app, &json!({ "kind": "rename_track", "trackId": tid, "name": "  Bass  " })).unwrap();
        assert_eq!(res["tracks"][0]["name"], "Bass");

        let err = handle(&mut app, &json!({ "kind": "rename_track", "trackId": tid, "name": "   " })).unwrap_err();
        assert_eq!(err, "Track name is empty");
        let err = handle(&mut app, &json!({ "kind": "rename_track", "trackId": tid + 99, "name": "X" })).unwrap_err();
        assert_eq!(err, "Keysound track not found");

        let res = handle(&mut app, &json!({ "kind": "undo" })).unwrap();
        assert_eq!(res["tracks"][0]["name"], "Lead");
    }

    #[test]
    fn delete_notes_removes_several_in_one_undo_step() {
        let (_scratch, _map_dir, mut app) = setup_mapset_with_timing(
            "keysound-delete-notes",
            "0,500,4,1,0,100,1,0",
            "256,192,1000,1,0,0:0:0:0:
",
        );
        let res = handle(&mut app, &json!({ "kind": "add_track", "name": "Lead" })).unwrap();
        let tid = res["tracks"][0]["id"].as_u64().unwrap();
        for start in [0.0, 250.0, 500.0, 750.0] {
            add_test_note(&mut app, tid, start, start + 200.0);
        }
        // Out of order, repeated and out of range: each listed note goes once, the rest stay.
        let res = handle(&mut app, &json!({ "kind": "delete_notes", "trackId": tid, "noteIndices": [3, 1, 3, 9] })).unwrap();
        let starts: Vec<f64> = res["tracks"][0]["notes"].as_array().unwrap().iter().map(|n| n["startMs"].as_f64().unwrap()).collect();
        assert_eq!(starts, vec![0.0, 500.0]);
        let res = handle(&mut app, &json!({ "kind": "undo" })).unwrap();
        assert_eq!(res["tracks"][0]["notes"].as_array().unwrap().len(), 4, "one Undo brings both back");
        assert!(handle(&mut app, &json!({ "kind": "delete_notes", "trackId": tid })).is_err(), "noteIndices is required");
    }

    #[test]
    fn snap_notes_to_grid_follows_each_tempo_section_and_keeps_lengths() {
        // Second red line at 2150 ms with a 400 ms beat: its 1/4 grid is 2150, 2250, 2350, ...
        let (_scratch, _map_dir, mut app) = setup_mapset_with_timing(
            "keysound-snap-grid",
            "0,500,4,1,0,100,1,0\r\n2150,400,4,1,0,100,1,0",
            "256,192,1000,1,0,0:0:0:0:\r\n256,192,2150,1,0,0:0:0:0:\r\n",
        );
        let res = handle(&mut app, &json!({ "kind": "add_track", "name": "Lead" })).unwrap();
        let tid = res["tracks"][0]["id"].as_u64().unwrap();
        add_test_note(&mut app, tid, 1040.0, 1240.0);
        add_test_note(&mut app, tid, 2330.0, 2500.5);

        app.set_snap_options(true, 1, 4, dawsu_editor::tempo::SnapMode::Grid);
        let res = handle(&mut app, &json!({ "kind": "snap_notes_to_grid", "trackId": tid })).unwrap();
        let notes = &res["tracks"][0]["notes"];
        assert_eq!(notes[0]["startMs"], json!(1000.0), "first section: 125 ms grid from 0");
        assert_eq!(notes[0]["endMs"], json!(1200.0));
        assert_eq!(notes[1]["startMs"], json!(2350.0), "second section: 100 ms grid from 2150");
        assert_eq!(notes[1]["endMs"], json!(2520.5), "the length is kept");

        // One Undo puts both notes back.
        let res = handle(&mut app, &json!({ "kind": "undo" })).unwrap();
        assert_eq!(res["tracks"][0]["notes"][0]["startMs"], json!(1040.0));
        assert_eq!(res["tracks"][0]["notes"][1]["startMs"], json!(2330.0));

        // Objects mode snaps to the nearest object.
        app.set_snap_options(true, 1, 4, dawsu_editor::tempo::SnapMode::Objects);
        let res = handle(&mut app, &json!({ "kind": "snap_notes_to_grid", "trackId": tid })).unwrap();
        assert_eq!(res["tracks"][0]["notes"][0]["startMs"], json!(1000.0));
        assert_eq!(res["tracks"][0]["notes"][1]["startMs"], json!(2150.0));

        // With Snap off there is nothing to snap to.
        app.set_snap_options(false, 1, 4, dawsu_editor::tempo::SnapMode::Grid);
        let err = handle(&mut app, &json!({ "kind": "snap_notes_to_grid", "trackId": tid })).unwrap_err();
        assert_eq!(err, "Snap is off");
    }

    #[test]
    fn transpose_and_quantize_change_only_the_listed_notes_on_the_maps_own_grid() {
        // The first red line sits at 123 ms, so the 1/4 lines are 1123, 1248, ...
        let (_scratch, _map_dir, mut app) = setup_mapset_with_timing("keysound-listed-notes", "123,500,4,1,0,100,1,0", "256,192,1123,1,0,0:0:0:0:\r\n");
        let res = handle(&mut app, &json!({ "kind": "add_track", "name": "Lead" })).unwrap();
        let tid = res["tracks"][0]["id"].as_u64().unwrap();
        add_test_note(&mut app, tid, 1130.0, 1330.0);
        add_test_note(&mut app, tid, 1260.0, 1460.0);
        app.set_snap_options(false, 1, 4, dawsu_editor::tempo::SnapMode::Grid);
        let mut send = |payload: Value| -> Vec<(f64, f64, u64)> {
            let res = handle(&mut app, &payload).unwrap();
            let notes = res["tracks"][0]["notes"].as_array().unwrap();
            notes.iter().map(|n| (n["startMs"].as_f64().unwrap(), n["endMs"].as_f64().unwrap(), n["pitch"].as_u64().unwrap())).collect()
        };

        let notes = send(json!({ "kind": "transpose_notes", "trackId": tid, "noteIndices": [0], "semitones": 2 }));
        assert_eq!(notes, [(1130.0, 1330.0, 62), (1260.0, 1460.0, 60)]);
        let notes = send(json!({ "kind": "quantize_notes", "trackId": tid, "noteIndices": [0] }));
        assert_eq!(notes, [(1123.0, 1323.0, 62), (1260.0, 1460.0, 60)], "also with Snap off");
        let notes = send(json!({ "kind": "quantize_notes", "trackId": tid }));
        assert_eq!(notes, [(1123.0, 1323.0, 62), (1248.0, 1448.0, 60)], "no noteIndices is the whole track");

        send(json!({ "kind": "add_note", "trackId": tid, "startMs": 1123.0, "endMs": 1323.0, "pitch": 64, "velocity": 100 }));
        let notes = send(json!({ "kind": "transpose_notes", "trackId": tid, "noteIndices": [0], "semitones": 5 }));
        assert_eq!(notes, [(1123.0, 1323.0, 64), (1123.0, 1323.0, 67), (1248.0, 1448.0, 60)], "a chord note that passes its neighbour is sorted again");
        let notes = send(json!({ "kind": "transpose_notes", "trackId": tid, "semitones": 1 }));
        assert_eq!(notes.iter().map(|n| n.2).collect::<Vec<_>>(), [65, 68, 61]);
    }

    // The Inspector's Edit instrument icon: a track says whether it has a VST3 window to open, and
    // open_editor opens that track's own plug-in, never another track's.
    #[test]
    fn a_track_with_a_vst3_can_open_its_window_and_one_without_cannot() {
        let (_scratch, _map_dir, mut app) = setup_mapset("keysound-open-editor", "256,192,1000,1,0,0:0:0:0:\r\n");
        let res = handle(&mut app, &json!({ "kind": "add_track", "name": "Lead" })).unwrap();
        let tid = res["tracks"][0]["id"].as_u64().unwrap();
        assert_eq!(res["tracks"][0]["hasVst3"], json!(false));
        let err = handle(&mut app, &json!({ "kind": "open_editor", "trackId": tid })).unwrap_err();
        assert_eq!(err, "Load a VST3 instrument on this track first.");

        app.keysound.keysound_history.track_instances.insert(tid, "inst-lead".into());
        app.keysound.keysounds.document.tracks[0].instrument.vst3_plugin_uid = Some("UID-LEAD".into());
        let res = handle(&mut app, &json!({ "kind": "view" })).unwrap();
        assert_eq!(res["tracks"][0]["hasVst3"], json!(true));
        assert_eq!(res["tracks"][0]["vst3Uid"], json!("UID-LEAD"));
        // No sidecar host runs in tests: the request reaches the host and fails there, not before.
        let err = handle(&mut app, &json!({ "kind": "open_editor", "trackId": tid })).unwrap_err();
        assert_ne!(err, "Load a VST3 instrument on this track first.");
        assert!(handle(&mut app, &json!({ "kind": "open_editor" })).is_err(), "trackId is required");
    }

    #[test]
    fn set_velocities_updates_multiple_notes_in_one_undo_step() {
        let (_scratch, _map_dir, mut app) = setup_mapset("keysound-set-velocities", "256,192,1000,1,0,0:0:0:0:\r\n");
        let res = handle(&mut app, &json!({ "kind": "add_track", "name": "Piano" })).unwrap();
        let tid = res["tracks"][0]["id"].as_u64().unwrap();
        add_test_note(&mut app, tid, 1000.0, 1200.0);
        add_test_note(&mut app, tid, 1500.0, 1700.0);
        add_test_note(&mut app, tid, 2000.0, 2200.0);

        let res = handle(
            &mut app,
            &json!({
                "kind": "set_velocities",
                "trackId": tid,
                "updates": [[0, 42], [2, 127]]
            }),
        )
        .unwrap();
        let notes = &res["tracks"][0]["notes"];
        assert_eq!(notes[0]["velocity"], json!(42));
        assert_eq!(notes[1]["velocity"], json!(100));
        assert_eq!(notes[2]["velocity"], json!(127));

        let undone = handle(&mut app, &json!({ "kind": "undo" })).unwrap();
        let undone_notes = &undone["tracks"][0]["notes"];
        assert_eq!(undone_notes[0]["velocity"], json!(100));
        assert_eq!(undone_notes[1]["velocity"], json!(100));
        assert_eq!(undone_notes[2]["velocity"], json!(100));

        let redone = handle(&mut app, &json!({ "kind": "redo" })).unwrap();
        let redone_notes = &redone["tracks"][0]["notes"];
        assert_eq!(redone_notes[0]["velocity"], json!(42));
        assert_eq!(redone_notes[2]["velocity"], json!(127));
    }
}

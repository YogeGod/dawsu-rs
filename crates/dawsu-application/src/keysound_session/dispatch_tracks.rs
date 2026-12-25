//! Track management, MIDI import, instrument loading, and note preview action handlers.

use super::persistence::{load_cached_soundfont, render_soundfont_chord};
use super::render::{chord_midi_events, synth_note_clip};
use super::{KEYSOUND_RENDER_RATE, is_track_audible};
use crate::async_jobs::vst3_remember::is_vst3_path;
use crate::{Application, MidiPreviewNote};
use dawsu_audio::AudioClip;
use dawsu_audio_instruments::SampleInstrument;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub(super) enum TrackDispatch {
    Continue,
    Immediate(Value),
    Unhandled,
}

pub(super) fn handle_track_action(app: &mut Application, kind: &str, track_id: Option<u64>, payload: &Value) -> Result<TrackDispatch, String> {
    match kind {
        "add_track" => {
            let name = payload.get("name").and_then(|v| v.as_str()).unwrap_or("Keysound Track");
            let plugin = payload.get("vst3Plugin").and_then(|v| v.as_str());
            let new_id = app.keysounds_add_track(name, plugin);
            app.keysound.keysound_history.active_track_id = Some(new_id);
        }
        // One track per MIDI track and channel (TDD Keysounding 7); the first becomes active.
        "import_midi" => {
            let path = payload.get("path").and_then(|v| v.as_str()).ok_or("Missing MIDI path")?;
            let bytes = crate::midi_import::read_midi_bytes(Path::new(path))?;
            let timed = dawsu_foundation::TimedMidi::parse(&bytes).map_err(|e| format!("Could not read MIDI file: {e}"))?;
            let mut first = None;
            for mut track in dawsu_keysounding::import_midi_tracks(&timed) {
                if track.notes.is_empty() {
                    continue;
                }
                track.id = app.keysound.keysounds.document.add_track(track.name.clone(), track.channel, track.is_drum);
                if let Some(slot) = app.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == track.id) {
                    first.get_or_insert(track.id);
                    *slot = track;
                }
            }
            let Some(first) = first else {
                return Err("This MIDI file has no notes.".into());
            };
            app.keysound.keysound_history.active_track_id = Some(first);
        }
        "delete_track" => {
            if let Some(id) = track_id {
                app.detach_keysound_vst_track(id);
                if let Some(inst_id) = app.keysound.keysound_history.track_instances.remove(&id) {
                    let _ = app.plugins.vst3.unload_plugin(&inst_id);
                }
                app.keysound.keysounds.document.delete_track(id);
            }
        }
        "rename_track" => {
            let id = track_id.ok_or("Missing trackId")?;
            let name = payload.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
            if name.is_empty() {
                return Err("Track name is empty".to_string());
            }
            let track = app.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == id).ok_or("Keysound track not found")?;
            track.name = name.to_string();
        }
        "toggle_mute" => crate::keysound_color::toggle_track_flag(app, track_id, false)?,
        "toggle_solo" => crate::keysound_color::toggle_track_flag(app, track_id, true)?,
        "set_track_color" => crate::keysound_color::set_track_color(app, track_id, payload)?,
        "set_note_colors" => crate::keysound_color::set_note_colors(app, track_id, payload)?,
        "scan_vst3" => {
            app.scan_vst3_plugins(&[])?;
        }
        "open_editor" => {
            let id = track_id.ok_or("Missing trackId")?;
            let instance = app.keysound.keysound_history.track_instances.get(&id).cloned().ok_or("Load a VST3 instrument on this track first.")?;
            app.plugins.vst3.open_editor(&instance).map_err(|e| e.to_string())?;
        }
        "load_vst3" => {
            let id = track_id.ok_or("Missing trackId")?;
            let plugin_path = payload.get("pluginPath").and_then(|v| v.as_str()).ok_or("Missing pluginPath")?;
            let plugin_uid = payload.get("pluginUid").and_then(|v| v.as_str()).map(|s| s.to_string());
            let plugin_name = payload.get("pluginName").and_then(|v| v.as_str()).unwrap_or("VST3 Instrument");
            let sr = app.live_sample_rate();
            let loaded = app.plugins.vst3.load_instrument_at_rate(PathBuf::from(plugin_path), plugin_uid.clone(), sr).map_err(|e| e.to_string())?;
            if let Some(prev_inst) = app.keysound.keysound_history.track_instances.insert(id, loaded.id.clone()) {
                app.detach_keysound_vst_track(id);
                let _ = app.plugins.vst3.unload_plugin(&prev_inst);
            }
            app.attach_keysound_vst3_slot(id, &loaded.id);
            let state = app.plugins.vst3.get_plugin_state(&loaded.id).ok();
            if let Some(track) = app.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == id) {
                track.instrument.name = format!("{plugin_name} ({})", loaded.id);
                track.instrument.soundfont_path = Some(plugin_path.to_string());
                track.instrument.vst3_plugin_uid = plugin_uid;
                track.instrument.vst3_state_b64 = state;
            }
            app.keysound.keysound_history.active_track_id = Some(id);
        }
        "load_soundfont" => {
            let id = track_id.ok_or("Missing trackId")?;
            let path_str = payload.get("path").and_then(|v| v.as_str()).ok_or("Missing SoundFont path")?;
            let preset_index = payload.get("presetIndex").and_then(|v| v.as_u64()).unwrap_or(0).min(255) as u8;
            let inst = load_cached_soundfont(app, Path::new(path_str))?;
            let info = inst.summary();
            app.detach_keysound_vst_track(id);
            if let Some(prev_inst) = app.keysound.keysound_history.track_instances.remove(&id) {
                let _ = app.plugins.vst3.unload_plugin(&prev_inst);
            }
            if let Some(track) = app.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == id) {
                track.instrument.name = format!("{} ({})", info.name, info.format.to_uppercase());
                track.instrument.soundfont_path = Some(path_str.to_string());
                track.instrument.program = Some(preset_index);
                track.instrument.vst3_plugin_uid = None;
                track.instrument.vst3_state_b64 = None;
            }
            app.keysound.keysound_history.active_track_id = Some(id);
            app.shell.status = format!("Loaded SoundFont {} ({} regions).", info.name, info.region_count);
        }
        "set_soundfont_preset" => {
            let id = track_id.ok_or("Missing trackId")?;
            let preset_index = payload.get("presetIndex").and_then(|v| v.as_u64()).unwrap_or(0).min(255) as u8;
            if let Some(track) = app.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == id) {
                track.instrument.program = Some(preset_index);
            }
        }
        "clear_instrument" => crate::keysound_ops::clear_instrument(app, track_id)?,
        "preview_note" => return Ok(TrackDispatch::Immediate(preview_note(app, track_id, payload))),
        _ => return Ok(TrackDispatch::Unhandled),
    }
    Ok(TrackDispatch::Continue)
}

fn preview_note(app: &mut Application, track_id: Option<u64>, payload: &Value) -> Value {
    let pitch = payload.get("pitch").and_then(|v| v.as_u64()).unwrap_or(60).min(127) as u8;
    let velocity = payload.get("velocity").and_then(|v| v.as_u64()).unwrap_or(100).clamp(1, 127) as u8;
    let duration_ms = payload.get("durationMs").and_then(|v| v.as_f64()).unwrap_or(140.0);
    let target_track_id = track_id.or(app.keysound.keysound_history.active_track_id);
    if let Some(tid) = target_track_id
        && !is_track_audible(&app.keysound.keysounds.document, tid)
    {
        return json!({ "previewed": true });
    }
    let live_id = target_track_id.and_then(|tid| app.keysound.keysound_history.track_instances.get(&tid).cloned());
    let track_meta = target_track_id.and_then(|tid| {
        app.keysound.keysounds.document.tracks.iter().find(|t| t.id == tid).map(|t| {
            (
                t.channel,
                t.instrument.soundfont_path.clone(),
                t.instrument.vst3_plugin_uid.clone(),
                t.instrument.vst3_state_b64.clone(),
                t.instrument.program.unwrap_or(0) as usize,
            )
        })
    });
    // SoundFont / SFZ direct preview (cross-platform, zero sidecar needed).
    if let Some(sf_path_str) = track_meta.as_ref().and_then(|m| m.1.as_deref())
        && SampleInstrument::is_soundfont_path(Path::new(sf_path_str))
        && Path::new(sf_path_str).is_file()
    {
        let preset_index = track_meta.as_ref().map_or(0, |m| m.4);
        if let Ok(inst) = load_cached_soundfont(app, Path::new(sf_path_str))
            && let Ok(samples) = render_soundfont_chord(&inst, preset_index, &[pitch], velocity, duration_ms, KEYSOUND_RENDER_RATE, &mut Default::default())
            && !samples.is_empty()
        {
            if let Some(audio) = app.playback.audio.as_ref() {
                audio.audition(Arc::new(AudioClip { samples, channels: 2, sample_rate: KEYSOUND_RENDER_RATE }), 0.9);
            }
            return json!({ "previewed": true });
        }
    }
    let channel = track_meta.as_ref().map_or(0, |m| m.0);
    if let Some(ref instance_id) = live_id {
        let _ = app
            .plugins
            .vst3
            .send_preview_note(instance_id, MidiPreviewNote { channel, note: pitch, velocity, duration_ms: duration_ms.clamp(20.0, 4000.0).round() as u32 });
    }
    if target_track_id.is_some_and(|tid| app.preview_keysound_vst_note(tid, pitch, velocity, duration_ms)) {
        return json!({ "previewed": true });
    }
    let vst3_info = live_id.as_deref().and_then(|id| app.plugins.vst3.instance_info(id)).or_else(|| {
        track_meta.as_ref().and_then(|(_, path, uid, _, _)| {
            let raw = path.as_deref()?;
            if is_vst3_path(raw) { Some((PathBuf::from(raw), uid.clone())) } else { None }
        })
    });
    if let Some((plugin_path, plugin_uid)) = vst3_info
        && app.plugins.vst3.is_sidecar_available()
        && let Ok(host_exe) = app.plugins.vst3.host_executable()
    {
        let events = chord_midi_events(channel, &[pitch], velocity, duration_ms, KEYSOUND_RENDER_RATE);
        let state_b64 = live_id.as_deref().and_then(|id| app.plugins.vst3.get_plugin_state(id).ok()).or_else(|| track_meta.as_ref().and_then(|m| m.3.clone()));
        let shm_name = app.plugins.vst3.next_shm_name();
        let warnings = app.plugins.vst3.warnings().clone();
        let tmp_dir = app.shell.data_root.join("renders").join("preview-note");
        let fallback_synth = live_id.is_none();
        let (tx, rx) = std::sync::mpsc::channel();
        app.jobs.async_jobs.keysounds_preview_rx = Some(rx);
        std::thread::spawn(move || {
            let rendered = crate::vst3::render_midi_batches_standalone(
                host_exe,
                shm_name,
                tmp_dir,
                plugin_path,
                plugin_uid,
                state_b64,
                &[events],
                KEYSOUND_RENDER_RATE,
                None,
                &warnings,
            );
            if let Ok(mut batches) = rendered
                && let Some(samples) = batches.pop()
                && !samples.is_empty()
            {
                let clip = Arc::new(AudioClip { samples, channels: 2, sample_rate: KEYSOUND_RENDER_RATE });
                let _ = tx.send((target_track_id, clip, 0.9));
            } else if fallback_synth {
                let _ = tx.send((target_track_id, synth_note_clip(pitch, velocity, duration_ms), 0.8));
            }
        });
        return json!({ "previewed": true });
    }
    if let Some(audio) = app.playback.audio.as_ref()
        && live_id.is_none()
    {
        audio.audition(synth_note_clip(pitch, velocity, duration_ms), 0.8);
    }
    // The caller only wants the sound; building the whole summary per key press is waste.
    json!({ "previewed": true })
}

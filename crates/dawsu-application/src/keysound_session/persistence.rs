//! `.dawsuks` persistence, map-switch reset/auto-restore, and SoundFont inspection/audition.

use super::{KEYSOUND_RENDER_RATE, KeysoundUndoHistory};
use crate::Application;
use dawsu_audio::AudioClip;
use dawsu_audio_instruments::{SampleInstrument, SamplerClip, SamplerNote};
use dawsu_foundation::digest::sha256_hex;
use dawsu_foundation::safe_write::{self, BackupPolicy, WriteOutcome, replace};
use dawsu_keysounding::KeysoundProject;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const MAX_DAWSUKS_BYTES: u64 = 16 * 1024 * 1024;

fn validate_dawsuks_path(path: &Path) -> Result<(), String> {
    if path.as_os_str().is_empty() {
        return Err("Choose a .dawsuks file path first.".to_string());
    }
    if !path.is_absolute() {
        return Err("Keysound project path must be an absolute path.".to_string());
    }
    if path.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
        return Err("Project path may not contain parent directory segments (..).".to_string());
    }
    let is_dawsuks = path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("dawsuks"));
    if !is_dawsuks {
        return Err("Keysound projects must use the .dawsuks file extension.".to_string());
    }
    Ok(())
}

pub(crate) fn default_dawsuks_path_for(data_root: &Path, map_path: &Path) -> PathBuf {
    let key = sha256_hex(map_path.to_string_lossy().as_bytes());
    data_root.join("keysounds-projects").join(format!("{}.dawsuks", &key[..16]))
}

fn default_dawsuks_path(app: &Application) -> Option<PathBuf> {
    let doc = app.doc_session.document.as_ref()?;
    let path = default_dawsuks_path_for(&app.shell.data_root, &doc.path);
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    Some(path)
}

pub(super) fn load_cached_soundfont(app: &mut Application, path: &Path) -> Result<Arc<SampleInstrument>, String> {
    if let Some(cached) = app.keysound.keysound_history.soundfont_cache.get(path).cloned() {
        app.warm_keysound_live_clips(path, &cached);
        return Ok(cached);
    }
    let loaded = Arc::new(SampleInstrument::load(path)?);
    app.keysound.keysound_history.soundfont_cache.insert(path.to_path_buf(), loaded.clone());
    app.warm_keysound_live_clips(path, &loaded);
    Ok(loaded)
}

fn decode_sfz_sample(path: &Path) -> Result<SamplerClip, String> {
    let clip = dawsu_audio::decode(path)?;
    Ok(SamplerClip { samples: clip.samples.clone(), channels: clip.channels as u16, sample_rate: clip.sample_rate })
}

pub(crate) fn render_soundfont_chord(
    instrument: &SampleInstrument,
    preset_index: usize,
    pitches: &[u8],
    velocity: u8,
    duration_ms: f64,
    sample_rate: u32,
) -> Result<Vec<f32>, String> {
    let notes: Vec<SamplerNote> = pitches
        .iter()
        .map(|&pitch| SamplerNote { start_ms: 0.0, duration_ms: duration_ms.clamp(20.0, 4000.0), pitch, velocity: velocity.clamp(1, 127) })
        .collect();
    let audio = instrument.render_notes_with(preset_index, &notes, sample_rate, decode_sfz_sample)?;
    Ok(audio.samples)
}

pub(crate) fn inspect_soundfont(app: &mut Application, path: &Path) -> Result<dawsu_audio_instruments::SamplerSummary, String> {
    let inst = load_cached_soundfont(app, path)?;
    Ok(inst.summary())
}

pub(crate) fn audition_soundfont_note(
    app: &mut Application,
    path: &Path,
    preset_index: usize,
    pitch: u8,
    velocity: u8,
    duration_ms: f64,
) -> Result<(), String> {
    let inst = load_cached_soundfont(app, path)?;
    let samples = render_soundfont_chord(&inst, preset_index, &[pitch.min(127)], velocity.clamp(1, 127), duration_ms, KEYSOUND_RENDER_RATE)?;
    if samples.is_empty() {
        return Err("No playable sample mapped to that key in this SoundFont.".into());
    }
    if let Some(audio) = app.playback.audio.as_ref() {
        audio.audition(Arc::new(AudioClip { samples, channels: 2, sample_rate: KEYSOUND_RENDER_RATE }), 0.9);
    }
    Ok(())
}

/// Resets Keysound state when switching or closing maps, unloading any Keysounds VST3 instances
/// and automatically loading a previously saved bound `.dawsuks` project for `map_path` if present.
pub(crate) fn reset_for_map(app: &mut Application, map_path: Option<&Path>) {
    app.detach_all_keysound_vst_tracks();
    let old_instances: Vec<String> = app.keysound.keysound_history.track_instances.values().cloned().collect();
    for inst_id in old_instances {
        let _ = app.plugins.vst3.unload_plugin(&inst_id);
    }
    let audio_hint = map_path.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    app.keysound.keysounds = KeysoundProject::new(audio_hint, "Keysounds");
    app.keysound.keysound_history = KeysoundUndoHistory::default();
    if !app.tap_recording_armed() {
        // Taps that waited for the lanes of the map before.
        app.keysound.tap_recorded_hits.clear();
    }

    if let Some(path) = map_path {
        let bound = default_dawsuks_path_for(&app.shell.data_root, path);
        if bound.is_file()
            && let Ok(meta) = std::fs::metadata(&bound)
            && meta.len() <= MAX_DAWSUKS_BYTES
            && let Ok(raw_bytes) = std::fs::read(&bound)
            && let Ok(text) = std::str::from_utf8(&raw_bytes)
            && let Ok(loaded) = KeysoundProject::from_json(text)
        {
            let first_id = loaded.document.tracks.first().map(|t| t.id);
            app.keysound.keysounds = loaded;
            app.keysound.keysound_history = KeysoundUndoHistory::for_loaded(bound, raw_bytes, first_id);
        }
    }
    app.spawn_keysound_vst3_restore();
}

/// Saves the open Keysound project safely using optimistic concurrency against `saved_bytes`.
pub(crate) fn save_dawsuks_to(app: &mut Application, explicit_path: Option<PathBuf>, allow_overwrite_unloaded: bool) -> Result<PathBuf, String> {
    let path = match explicit_path {
        Some(p) => {
            validate_dawsuks_path(&p)?;
            p
        }
        None => app
            .keysound
            .keysound_history
            .project_path
            .clone()
            .or_else(|| default_dawsuks_path(app))
            .ok_or("Open a difficulty or choose a .dawsuks path first.")?,
    };
    validate_dawsuks_path(&path)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    app.capture_keysound_vst3_states();
    let json_text = app.keysound.keysounds.to_json().map_err(|e| e.to_string())?;
    let json_bytes = json_text.into_bytes();
    if path.exists() {
        let expected = if app.keysound.keysound_history.project_path.as_deref() == Some(path.as_path()) {
            app.keysound.keysound_history.saved_bytes.clone()
        } else if allow_overwrite_unloaded {
            std::fs::read(&path).ok()
        } else {
            None
        };
        let Some(expected_bytes) = expected else {
            return Err("A .dawsuks project already exists on disk and was not loaded into this session. Open it first or choose another path.".into());
        };
        let policy = BackupPolicy::new(app.shell.data_root.join("backups"), 10);
        match replace(&path, &expected_bytes, &json_bytes, &policy).map_err(|e| e.to_string())? {
            WriteOutcome::Saved { .. } => {
                app.keysound.keysound_history.mark_saved(path.clone(), json_bytes);
                Ok(path)
            }
            WriteOutcome::ChangedOnDisk => Err("Keysound project changed on disk since it was loaded. Reopen it or save under another name.".into()),
        }
    } else {
        safe_write::create(&path, &json_bytes).map_err(|e| e.to_string())?;
        app.keysound.keysound_history.mark_saved(path.clone(), json_bytes);
        Ok(path)
    }
}

/// Loads a `.dawsuks` project from disk, updating `saved_bytes` baseline and clearing dirty state.
pub(crate) fn load_dawsuks_from(app: &mut Application, path: PathBuf) -> Result<PathBuf, String> {
    validate_dawsuks_path(&path)?;
    let meta = std::fs::metadata(&path).map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err("Project path must be a regular .dawsuks file.".to_string());
    }
    if meta.len() > MAX_DAWSUKS_BYTES {
        return Err(format!("Project file is too large ({} bytes, limit {} bytes).", meta.len(), MAX_DAWSUKS_BYTES));
    }
    let raw_bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
    let text = std::str::from_utf8(&raw_bytes).map_err(|e| format!("Invalid UTF-8 in .dawsuks project: {e}"))?;
    let loaded = KeysoundProject::from_json(text).map_err(|e| e.to_string())?;
    app.detach_all_keysound_vst_tracks();
    let old_instances: Vec<String> = app.keysound.keysound_history.track_instances.values().cloned().collect();
    for inst_id in old_instances {
        let _ = app.plugins.vst3.unload_plugin(&inst_id);
    }
    let first_id = loaded.document.tracks.first().map(|t| t.id);
    app.keysound.keysounds = loaded;
    app.keysound.keysound_history = KeysoundUndoHistory::for_loaded(path.clone(), raw_bytes, first_id);
    app.spawn_keysound_vst3_restore();
    Ok(path)
}

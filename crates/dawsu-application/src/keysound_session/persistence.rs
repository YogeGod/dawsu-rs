//! `.dawsuks` persistence, map-switch reset/auto-restore, and SoundFont inspection/audition.

use super::guard::{self, Unreadable};
use super::replace::{replace_document, save_over_damaged_file};
use super::{KEYSOUND_RENDER_RATE, KeysoundUndoHistory};
use crate::Application;
use crate::practice::same_normalized_path;
use crate::project_file::clean_opened_keysounds;
use dawsu_audio::AudioClip;
use dawsu_audio_instruments::{SampleInstrument, SamplerClip, SamplerNote};
use dawsu_foundation::digest::sha256_hex;
use dawsu_foundation::safe_write::{self, BackupPolicy, WriteOutcome, replace};
use dawsu_keysounding::KeysoundProject;
use dawsu_keysounding::generate::SampleManifestEntry;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// For a file the mapper picks: as much as a session or a `.dawsuhs` project may hold.
const MAX_DAWSUKS_BYTES: u64 = 192 * 1024 * 1024;

/// Another window saved the keysounds of this difficulty since they were read here.
const CHANGED: &str = "These keysounds changed on disk since you opened them. Use Save keysounds as… to keep yours, then open the difficulty again.";

fn is_dawsuks(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("dawsuks"))
}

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
    if !is_dawsuks(path) {
        return Err("Keysound projects must use the .dawsuks file extension.".to_string());
    }
    Ok(())
}

pub(crate) fn default_dawsuks_path_for(data_root: &Path, map_path: &Path) -> PathBuf {
    let key = sha256_hex(map_path.to_string_lossy().as_bytes());
    data_root.join("keysounds-projects").join(format!("{}.dawsuks", &key[..16]))
}

pub(super) fn default_dawsuks_path(app: &Application) -> Option<PathBuf> {
    let doc = app.doc_session.document.as_ref()?;
    let path = default_dawsuks_path_for(&app.shell.data_root, &doc.path);
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    Some(path)
}

/// Forgets the instruments that lack samples, or only the one at `loaded`, which the mapper loads
/// now: they may have added the samples since. The keys and the roll then read them again too.
pub(super) fn forget_instruments_that_lack_samples(app: &mut Application, loaded: Option<&Path>) {
    let instruments = &mut app.keysound.keysound_history.soundfont_cache;
    let before = instruments.len();
    instruments.retain(|path, instrument| loaded.is_some_and(|loaded| path != loaded) || instrument.missing_samples().is_empty());
    let mut clips = app.keysound.keysound_cue_clips.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    // After opening a map, the roll has read the instrument by itself.
    if instruments.len() < before || loaded.is_some_and(|loaded| clips.plays(loaded)) {
        app.keysound.keysound_live.forget_missing_samples();
        clips.make_again();
    }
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

/// The first two names, and `…` when there are more.
fn first_names(missing: &[String]) -> String {
    let more = if missing.len() > 2 { ", …" } else { "" };
    format!("{}{more}", missing[..missing.len().min(2)].join(", "))
}

/// What the status line adds about samples that are not there.
pub(super) fn missing_samples_status(missing: &[String]) -> String {
    let names = first_names(missing);
    match missing.len() {
        0 => String::new(),
        1 => format!(" 1 sample is missing: {names}."),
        2 => format!(" 2 samples are missing: {names}."),
        n => format!(" {n} samples are missing: {names}"),
    }
}

impl Application {
    /// Whether samples of a loaded SF2 or SFZ file are not there.
    pub fn soundfont_lacks_samples(&self, path: &str) -> bool {
        self.keysound.keysound_history.soundfont_cache.get(Path::new(path)).is_some_and(|instrument| !instrument.missing_samples().is_empty())
    }
}

/// One sentence for each instrument file that an export used and that lacks samples. They also stay
/// with the audio warnings.
pub(crate) fn warn_about_missing_samples(app: &mut Application, manifest: &[SampleManifestEntry]) -> Vec<String> {
    let mut told = Vec::new();
    for track in &app.keysound.keysounds.document.tracks {
        let Some(path) = track.instrument.soundfont_path.as_deref().map(Path::new) else { continue };
        let Some(instrument) = app.keysound.keysound_history.soundfont_cache.get(path) else { continue };
        let missing = instrument.missing_samples();
        if missing.is_empty() || !manifest.iter().any(|entry| entry.track_id == track.id) {
            continue;
        }
        let file = path.file_name().unwrap_or_default().to_string_lossy();
        let names = first_names(missing);
        let warning = match missing.len() {
            1 => format!("{file} lacks {names}. Notes that need it sound thinner or play the built-in synth."),
            n => format!("{file} lacks {n} of its samples ({names}). Notes that need them sound thinner or play the built-in synth."),
        };
        if !app.shell.warnings.contains(&warning) {
            app.shell.warnings.push(warning.clone());
        }
        if !told.contains(&warning) {
            told.push(warning);
        }
    }
    told
}

/// The SFZ samples one job has decoded, so notes that share a sample read its file once. A job keeps
/// its own: the next one reads a changed file again.
#[derive(Default)]
pub(crate) struct DecodedSamples {
    clips: HashMap<PathBuf, Arc<SamplerClip>>,
    bytes: usize,
}

impl DecodedSamples {
    /// A big library must not fill the memory: past this the job starts over with an empty store.
    const CAP_BYTES: usize = 256 * 1024 * 1024;

    pub(super) fn load(&mut self, path: &Path) -> Result<Arc<SamplerClip>, String> {
        if let Some(clip) = self.clips.get(path) {
            return Ok(clip.clone());
        }
        let AudioClip { samples, channels, sample_rate } = Arc::unwrap_or_clone(dawsu_audio::decode(path)?);
        let clip = Arc::new(SamplerClip { samples, channels: channels as u16, sample_rate });
        let bytes = size_of_val(clip.samples.as_slice());
        if self.bytes + bytes > Self::CAP_BYTES {
            self.clips.clear();
            self.bytes = 0;
        }
        self.bytes += bytes;
        self.clips.insert(path.to_path_buf(), clip.clone());
        Ok(clip)
    }
}

pub(crate) fn render_soundfont_chord(
    instrument: &SampleInstrument,
    preset_index: usize,
    pitches: &[u8],
    velocity: u8,
    duration_ms: f64,
    sample_rate: u32,
    decoded: &mut DecodedSamples,
) -> Result<Vec<f32>, String> {
    let notes: Vec<SamplerNote> = pitches
        .iter()
        .map(|&pitch| SamplerNote { start_ms: 0.0, duration_ms: duration_ms.clamp(20.0, 4000.0), pitch, velocity: velocity.clamp(1, 127) })
        .collect();
    let audio = instrument.render_notes_with(preset_index, &notes, sample_rate, |path| decoded.load(path))?;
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
    let samples =
        render_soundfont_chord(&inst, preset_index, &[pitch.min(127)], velocity.clamp(1, 127), duration_ms, KEYSOUND_RENDER_RATE, &mut Default::default())?;
    if samples.is_empty() {
        return Err("No playable sample mapped to that key in this SoundFont.".into());
    }
    if let Some(audio) = app.playback.audio.as_ref() {
        audio.audition(Arc::new(AudioClip { samples, channels: 2, sample_rate: KEYSOUND_RENDER_RATE }), 0.9);
    }
    Ok(())
}

/// Stops the plug-ins of all keysound tracks, also one that is still loading.
pub(super) fn unload_instruments(app: &mut Application) {
    app.detach_all_keysound_vst_tracks();
    for instance in std::mem::take(&mut app.keysound.keysound_history.track_instances).into_values() {
        let _ = app.plugins.vst3.unload_plugin(&instance);
    }
    app.jobs.async_jobs.drop_keysounds_vst3_load();
}

/// Stops the plug-in of one keysound track.
pub(super) fn unload_instrument(app: &mut Application, track: u64) {
    app.detach_keysound_vst_track(track);
    if let Some(instance) = app.keysound.keysound_history.track_instances.remove(&track) {
        let _ = app.plugins.vst3.unload_plugin(&instance);
    }
}

/// Resets Keysound state when switching or closing maps, unloading any Keysounds VST3 instances
/// and automatically loading a previously saved bound `.dawsuks` project for `map_path` if present.
pub(crate) fn reset_for_map(app: &mut Application, map_path: Option<&Path>) {
    unload_instruments(app);
    let audio_hint = map_path.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    app.keysound.keysounds = KeysoundProject::new(audio_hint, "Keysounds");
    app.keysound.keysound_history = KeysoundUndoHistory::default();
    app.keysound.keysound_live.forget_samples();

    if let Some(path) = map_path {
        let bound = default_dawsuks_path_for(&app.shell.data_root, path);
        // Save writes any size, so any size is read again.
        match guard::there(&bound) {
            Ok(Some(raw_bytes)) => match guard::parse(&raw_bytes) {
                Ok(loaded) => {
                    let first_id = loaded.document.tracks.first().map(|t| t.id);
                    app.keysound.keysounds = loaded;
                    app.keysound.keysound_history = KeysoundUndoHistory::for_loaded(bound, raw_bytes, first_id);
                }
                Err(Unreadable::Newer) => app.shell.warnings.push(guard::NEWER.into()),
                Err(Unreadable::Damaged(_)) => app.shell.warnings.push(super::replace::DAMAGED.into()),
            },
            Err(error) => app.shell.warnings.push(error),
            Ok(None) => {}
        }
    }
    app.spawn_keysound_vst3_restore();
}

/// The keysounds are on disk. Unless hits still wait for a Save, no recovery copy is needed any more:
/// not the timed one, and not the one that was restored.
fn keysounds_saved(app: &mut Application, path: PathBuf, bytes: Vec<u8>) -> PathBuf {
    let own = default_dawsuks_path(app).as_ref() == Some(&path);
    app.keysound.keysound_history.mark_saved(path.clone(), bytes);
    if own && !app.has_unsaved_edits() {
        app.drop_autosave();
        app.archive_restored_copy();
    }
    if own {
        write_first_session(app);
    }
    path
}

/// After a rename or a move, a difficulty is found again by its session ([`crate::project_file::moved`]).
/// One that only ever had its keysounds saved has none until it closes, so a crash would lose them.
fn write_first_session(app: &mut Application) {
    let (Some(root), Some(document)) = (&app.doc_session.project_root, &app.doc_session.document) else { return };
    let has_one = crate::project::Project::files(root, &document.path).first().is_some_and(|session| session.is_file());
    if !has_one && let Err(error) = app.save_session() {
        app.shell.warnings.push(format!("The keysounds are saved, but the lanes and view of this difficulty are not: {error}"));
    }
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
    let own = default_dawsuks_path(app).as_ref() == Some(&path);
    let loaded = app.keysound.keysound_history.project_path.as_ref() == Some(&path);
    let current = if own || loaded { guard::own_target(&path)? } else { guard::picked_target(&path)? };
    if let Some(bytes) = current {
        if own {
            save_over_damaged_file(app);
        }
        let expected = if app.keysound.keysound_history.project_path.as_ref() == Some(&path) {
            app.keysound.keysound_history.saved_bytes.clone()
        } else if allow_overwrite_unloaded {
            Some(bytes)
        } else {
            None
        };
        let Some(expected_bytes) = expected else {
            if default_dawsuks_path(app).as_ref() == Some(&path) {
                return Err(CHANGED.into());
            }
            return Err("A .dawsuks project already exists on disk and was not loaded into this session. Open it first or choose another path.".into());
        };
        let policy = BackupPolicy::new(app.shell.data_root.join("backups"), 10);
        match replace(&path, &expected_bytes, &json_bytes, &policy).map_err(|e| e.to_string())? {
            WriteOutcome::Saved { .. } => Ok(keysounds_saved(app, path, json_bytes)),
            WriteOutcome::ChangedOnDisk => Err(CHANGED.into()),
        }
    } else {
        safe_write::create(&path, &json_bytes).map_err(|e| e.to_string())?;
        Ok(keysounds_saved(app, path, json_bytes))
    }
}

/// Save keysounds as…: writes a copy to a file of the mapper's choice and returns what to tell them.
/// The difficulty keeps its own file, and its unsaved keysounds stay unsaved.
pub(crate) fn save_dawsuks_copy(app: &mut Application, mut path: PathBuf) -> Result<String, String> {
    if !is_dawsuks(&path) {
        let mut name = path.file_name().ok_or("Choose a name for the keysound file.")?.to_owned();
        name.push(".dawsuks");
        path.set_file_name(name);
        // The file window asked about the name without the ending.
        if path.exists() {
            return Err(format!("{} is there already. Choose another name, or pick that file to replace it.", dawsu_foundation::display_path(&path)));
        }
    }
    validate_dawsuks_path(&path)?;
    let own = app.keysound.keysound_history.project_path.clone().or_else(|| default_dawsuks_path(app));
    if own.is_some_and(|own| same_normalized_path(&own, &path)) {
        let saved = save_dawsuks_to(app, None, false)?;
        return Ok(format!("Saved Keysound project ({}).", dawsu_foundation::display_path(&saved)));
    }
    app.remember_vst3_instruments();
    let mut copy = app.keysound.keysounds.clone();
    // Where the map is on this computer. Nobody reads it, and the file is there to be shared.
    copy.song_path.clear();
    if copy.target_difficulty.contains(['/', '\\']) {
        copy.target_difficulty.clear();
    }
    let text = copy.to_json().map_err(|e| e.to_string())?;
    if let Some(before) = guard::picked_target(&path)? {
        let policy = BackupPolicy::new(app.shell.data_root.join("backups"), 10);
        if replace(&path, &before, text.as_bytes(), &policy).map_err(|e| e.to_string())? == WriteOutcome::ChangedOnDisk {
            return Err(CHANGED.into());
        }
    } else {
        safe_write::create(&path, text.as_bytes()).map_err(|e| e.to_string())?;
    }
    Ok(format!("Saved a copy of the keysounds: {}", path.file_name().unwrap_or_default().to_string_lossy()))
}

/// Opens a `.dawsuks` file and returns what to tell the mapper. Its tracks are copied into the
/// difficulty, in one Undo step: Save keeps them with the difficulty and never writes the file. Only
/// the difficulty's own file is read again in place.
pub(crate) fn load_dawsuks_from(app: &mut Application, path: PathBuf) -> Result<String, String> {
    validate_dawsuks_path(&path)?;
    if app.doc_session.document.is_none() {
        return Err("Open a difficulty first.".to_string());
    }
    if app.jobs.async_jobs.keysounds_bounce.is_some() {
        return Err("Wait for the keysound export to finish first.".to_string());
    }
    let meta = std::fs::metadata(&path).map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err("Project path must be a regular .dawsuks file.".to_string());
    }
    if meta.len() > MAX_DAWSUKS_BYTES {
        return Err(format!("Project file is too large ({} bytes, limit {} bytes).", meta.len(), MAX_DAWSUKS_BYTES));
    }
    let raw_bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
    let mut loaded = guard::parse(&raw_bytes).map_err(|error| match error {
        Unreadable::Damaged(message) => message,
        Unreadable::Newer => format!("{} was saved by a newer dawsu!. Update dawsu! to open it.", path.file_name().unwrap_or_default().to_string_lossy()),
    })?;
    let own = [app.keysound.keysound_history.project_path.clone(), default_dawsuks_path(app)];
    if let Some(own) = own.into_iter().flatten().find(|own| same_normalized_path(own, &path)) {
        unload_instruments(app);
        let first_id = loaded.document.tracks.first().map(|t| t.id);
        // The revision only goes up, so nobody takes these keysounds for the ones before.
        let (revision, edits) = (app.keysound.keysound_history.revision, app.keysound.keysound_history.edits);
        app.keysound.keysounds = loaded;
        let message = format!("Opened Keysound project ({}).", dawsu_foundation::display_path(&own));
        app.keysound.keysound_history = KeysoundUndoHistory::for_loaded(own, raw_bytes, first_id);
        app.keysound.keysound_history.revision = revision;
        app.keysound.keysound_history.edits = edits;
        app.spawn_keysound_vst3_restore();
        return Ok(message);
    }
    // Somebody else can have made this file.
    let [plugins, soundfonts] = clean_opened_keysounds(&mut loaded, app.plugins.vst3.scanned_plugins());
    app.remember_vst3_instruments();
    let had_tracks = !app.keysound.keysounds.document.tracks.is_empty();
    let replaced = replace_document(app, loaded.document);
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let mut message = format!("The tracks from {name} are in this difficulty now. Save keeps them here. {name} itself does not change.");
    if had_tracks && replaced.changed {
        message.push_str(" Ctrl+Z brings back the tracks that were here.");
    }
    if replaced.damaged_file {
        message.push(' ');
        message.push_str(super::replace::DAMAGED);
    }
    if !(plugins.is_empty() && soundfonts.is_empty()) {
        let names = [&plugins[..], &soundfonts[..]].concat().join(", ");
        message.push_str(&format!(" dawsu! did not find: {names}. Their settings stay on the tracks."));
    }
    if !plugins.is_empty() {
        message.push_str(" Scan VST3 in the instrument menu looks for plug-ins again.");
    }
    Ok(message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keysound_session::handle;
    use crate::keysound_session::tests::setup_fixture;
    use dawsu_test_support::Scratch;
    use serde_json::json;

    fn open_map(name: &str) -> (Scratch, Application) {
        let (scratch, _, app) = setup_fixture(name, "0,500,4,1,0,100,1,0", "256,192,1000,1,0,0:0:0:0:\r\n", Application::headless_with_projects);
        (scratch, app)
    }

    /// What a sampler with a big library stores: 17 MB of base64 text.
    fn big_settings() -> String {
        "QUJD".repeat(17 * 1024 * 1024 / 4)
    }

    /// Without the settings in the message: they are 17 MB.
    fn assert_track_has(app: &Application, settings: &str) {
        let tracks = &app.keysound.keysounds.document.tracks;
        assert_eq!(tracks.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["Lead"], "the tracks on the screen");
        assert!(tracks[0].instrument.vst3_state_b64.as_deref() == Some(settings), "the plug-in settings of the track");
    }

    #[test]
    fn a_track_with_big_plug_in_settings_is_there_after_save_and_reopen() {
        let (scratch, mut app) = open_map("keysound-big-own");
        let settings = big_settings();
        handle(&mut app, &json!({ "kind": "add_track", "name": "Lead" })).unwrap();
        app.keysound.keysounds.document.tracks[0].instrument.vst3_state_b64 = Some(settings.clone());
        handle(&mut app, &json!({ "kind": "save_dawsuks" })).unwrap();
        let map = app.document().unwrap().path.clone();
        drop(app);

        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.request_open(map);
        crate::tests::wait(&mut app);
        assert_track_has(&app, &settings);
    }

    #[test]
    fn a_keysound_file_with_big_plug_in_settings_is_copied_in() {
        let (scratch, mut app) = open_map("keysound-big-picked");
        let settings = big_settings();
        let mut project = KeysoundProject::new("", "Mine");
        project.document.add_track("Lead", 0, false);
        project.document.tracks[0].instrument.vst3_state_b64 = Some(settings.clone());
        let file = scratch.path("mine.dawsuks");
        std::fs::write(&file, project.to_json().unwrap()).unwrap();

        let opened = handle(&mut app, &json!({ "kind": "load_dawsuks", "path": file.to_string_lossy() }));
        assert_eq!(opened.err(), None);
        assert_track_has(&app, &settings);
    }
}

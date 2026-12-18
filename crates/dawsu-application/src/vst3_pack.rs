//! VST3 kit to hitsound pack (R-VST3-PACK-MAKER): the user picks which osu! sample file each
//! instrument of the loaded Drum VST3 becomes; each file is rendered once offline (rows that pick
//! the same file are layered at their own velocities), capped at 3 s, peak-normalized to -1 dBFS,
//! written as 16-bit WAV to a folder the user picked and saved as a sample preset, so the kit
//! works later without the VST3. It makes sample files only; it never places hits (osu! RC).

use crate::Application;
use crate::bounce_plan;
use crate::drum_preset_jobs::lane_slot_identity;
use crate::drum_sample_presets;
use dawsu_audio_instruments::host::MidiEvent;
use dawsu_foundation::{CustomIndex, SampleIdentity, safe_write};
use dawsu_hitsounding::drums::{DrumAudio, DrumFamily, DrumMap, DrumRow};
use dawsu_hitsounding::rules::sample_file_name;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

#[path = "vst3_pack_dsp.rs"]
mod vst3_pack_dsp;
pub use vst3_pack_dsp::*;

/// The rate packs render at (the drum bounce's rate).
pub const PACK_SAMPLE_RATE: u32 = 44_100;
/// The longest a pack sample may be; longer tails are cut with a short fade.
pub const PACK_MAX_MS: u32 = 3_000;
/// The peak every pack file is normalized to.
pub const PACK_PEAK_DBFS: f32 = -1.0;
/// The velocity a row renders at unless the user picks another.
pub const DEFAULT_VELOCITY: u8 = 100;
/// How long each rendered note is held before its note-off.
const NOTE_MS: u64 = 100;

/// One instrument row of the kit in the pack dialog.
#[derive(Debug, Clone, PartialEq)]
pub struct PackRow {
    /// The instrument's name.
    pub name: String,
    /// The note it renders with; `None` cannot be rendered and is always skipped.
    pub note: Option<u8>,
    /// The MIDI channel, zero-based (GM drums: 9).
    pub channel: u8,
    /// The osu! sample it becomes (`index` 1 or more); `None` is Skip.
    pub target: Option<SampleIdentity>,
    /// The velocity it renders at, `1..=127`.
    pub velocity: u8,
    /// Per-instrument gain in dB (`-24.0..=12.0`, default `0.0`), applied before layering.
    pub gain_db: f32,
}

/// One file of the pack: the rows layered into it and its shared envelope/trim settings.
#[derive(Debug, Clone, PartialEq)]
pub struct PackFile {
    /// `drum-hitnormal.wav`.
    pub file_name: String,
    /// The preset slot key, `BeatmapFile|drum-hitnormal.wav`.
    pub slot_key: String,
    /// Individual layers rendered and mixed into this file.
    pub layers: Vec<PackLayer>,
    /// The instrument names layered into it.
    pub names: Vec<String>,
    /// Envelope and trim settings shared across all layers targeting this output file.
    pub settings: PackSampleSettings,
}

impl PackFile {
    /// Render key for caching raw VST3 layer renders (excludes DSP gain and trim settings).
    pub fn render_signature(&self) -> Vec<(u8, u8, u8)> {
        self.layers.iter().copied().map(PackLayer::render_key).collect()
    }
}

/// What the worker makes: the files, the folder they go to, the preset name, and export settings.
#[derive(Debug, Clone, PartialEq)]
pub struct PackRequest {
    pub preset_name: String,
    pub folder: PathBuf,
    pub files: Vec<PackFile>,
    /// The user chose Replace all for the files already in `folder`.
    pub replace: bool,
    /// Pack-level normalization mode and peak ceiling.
    pub export_settings: PackExportSettings,
}

/// The file an osu! sample target is saved as: index 0 (the skin's sound) is saved as index 1,
/// the file osu! plays for it. `None` for a target that is not a standard osu! sample.
pub fn target_file_name(target: &SampleIdentity) -> Option<String> {
    match lane_slot_identity(target) {
        SampleIdentity::Standard { set, sound, index } => sample_file_name(set, sound, index),
        SampleIdentity::File(_) => None,
    }
}

/// A target as the pack writes it: a standard sample on index 1 or more.
fn pack_target(target: SampleIdentity) -> Option<SampleIdentity> {
    let slot = lane_slot_identity(&target);
    matches!(slot, SampleIdentity::Standard { .. }).then_some(slot)
}

/// The kit's rows, pre-filled: a row keeps the osu! sample its slot (else its lane) already is, as
/// the sample preset list matches presets to rows; a row without one
/// gets the user's drum sound defaults (`choices`, Preferences). A row on a lane an earlier row
/// already took (an alias) starts on Skip, so one file is not layered by accident; a row
/// without a note is always Skip.
pub fn pack_rows(map: &DrumMap, choices: &std::collections::BTreeMap<String, String>) -> Vec<PackRow> {
    let lanes: Vec<Option<SampleIdentity>> =
        map.rows.iter().map(|row| row.slot.as_deref().or(row.lane.as_deref()).map(crate::drum_preset_jobs::slot_identity).and_then(pack_target)).collect();
    let mut taken: HashSet<SampleIdentity> = HashSet::new();
    for lane in lanes.iter().flatten() {
        // A lane on index 1 is the same file as the skin's sound (index 0) the defaults give out.
        if let SampleIdentity::Standard { set, sound, index } = lane
            && index.get() == 1
        {
            taken.insert(SampleIdentity::Standard { set: *set, sound: *sound, index: CustomIndex::new(0) });
        }
        taken.insert(lane.clone());
    }
    let without: Vec<usize> = (0..map.rows.len()).filter(|&i| lanes[i].is_none() && map.rows[i].midi_note.is_some()).collect();
    let names: Vec<&str> = without.iter().map(|&i| map.rows[i].name.as_str()).collect();
    let table = DrumFamily::sound_table(choices);
    let defaults = DrumFamily::osu_lanes_with(&names, &taken, &table);
    let mut seen: HashSet<SampleIdentity> = HashSet::new();
    map.rows
        .iter()
        .enumerate()
        .map(|(i, row)| {
            let target = match (&lanes[i], row.midi_note) {
                (_, None) => None,
                (Some(lane), Some(_)) => seen.insert(lane.clone()).then(|| lane.clone()),
                (None, Some(_)) => without.iter().position(|&w| w == i).and_then(|k| defaults.get(k).cloned()).and_then(pack_target),
            };
            PackRow { name: row.name.clone(), note: row.midi_note, channel: row_channel(row), target, velocity: DEFAULT_VELOCITY, gain_db: 0.0 }
        })
        .collect()
}

/// A row's zero-based MIDI channel; `None` is the GM drum channel 10.
fn row_channel(row: &DrumRow) -> u8 {
    row.midi_channel.filter(|c| (1..=16).contains(c)).map_or(9, |c| c - 1)
}

/// The files the rows make, in the order their first row comes: rows that pick the same file
/// are its layers; Skip rows and rows without a note are left out. Uses default sample settings.
pub fn plan_pack(rows: &[PackRow]) -> Vec<PackFile> {
    plan_pack_with_settings(rows, &BTreeMap::new())
}

/// Like [`plan_pack`], attaching per-output-file [`PackSampleSettings`] keyed by `file_name`.
pub fn plan_pack_with_settings(rows: &[PackRow], sample_settings: &BTreeMap<String, PackSampleSettings>) -> Vec<PackFile> {
    let mut files: Vec<PackFile> = Vec::new();
    for row in rows {
        let (Some(note), Some(file_name)) = (row.note, row.target.as_ref().and_then(target_file_name)) else { continue };
        let layer = PackLayer { channel: row.channel & 0x0F, note: note & 0x7F, velocity: row.velocity.clamp(1, 127), gain_db: clamp_gain_db(row.gain_db) };
        if let Some(file) = files.iter_mut().find(|f| f.file_name == file_name) {
            file.layers.push(layer);
            file.names.push(row.name.clone());
        } else {
            let settings = sample_settings.get(&file_name).copied().unwrap_or_default().clamped();
            files.push(PackFile { slot_key: format!("BeatmapFile|{file_name}"), file_name, layers: vec![layer], names: vec![row.name.clone()], settings });
        }
    }
    files
}

/// The pack files already in `folder` (live metadata, never a cached directory entry).
pub fn existing_files(folder: &Path, files: &[PackFile]) -> Vec<String> {
    files.iter().filter(|f| std::fs::metadata(folder.join(&f.file_name)).is_ok_and(|m| m.is_file())).map(|f| f.file_name.clone()).collect()
}

/// The MIDI of one layer: note-on at frame 0 and note-off after [`NOTE_MS`].
pub fn layer_events(layer: PackLayer, sample_rate: u32) -> Vec<MidiEvent> {
    let off = (NOTE_MS * u64::from(sample_rate.max(1)) / 1000).max(1);
    vec![
        MidiEvent { frame: 0, status: 0x90 | (layer.channel & 0x0F), data1: layer.note & 0x7F, data2: layer.velocity.clamp(1, 127) },
        MidiEvent { frame: off, status: 0x80 | (layer.channel & 0x0F), data1: layer.note & 0x7F, data2: 0 },
    ]
}

/// Individual MIDI batches for every layer of one [`PackFile`].
pub fn file_layer_batches(file: &PackFile, sample_rate: u32) -> Vec<Vec<MidiEvent>> {
    file.layers.iter().copied().map(|layer| layer_events(layer, sample_rate)).collect()
}

/// The MIDI of one file: every layer's note-on at frame 0, its note-off after [`NOTE_MS`].
pub fn file_events(file: &PackFile, sample_rate: u32) -> Vec<MidiEvent> {
    let off = (NOTE_MS * u64::from(sample_rate.max(1)) / 1000).max(1);
    let mut events: Vec<MidiEvent> =
        file.layers.iter().map(|l| MidiEvent { frame: 0, status: 0x90 | (l.channel & 0x0F), data1: l.note & 0x7F, data2: l.velocity.clamp(1, 127) }).collect();
    events.extend(file.layers.iter().map(|l| MidiEvent { frame: off, status: 0x80 | (l.channel & 0x0F), data1: l.note & 0x7F, data2: 0 }));
    events
}

/// Worker side: renders every layer in one standalone pass with `render` (one interleaved stereo
/// clip per layer batch at [`PACK_SAMPLE_RATE`]), mixes per-instrument gain, applies per-file
/// trim/envelope and pack-level normalization, refuses a silent file before anything is written,
/// then writes the folder and saves the preset. Returns the status line.
pub fn run_pack(data_root: &Path, req: &PackRequest, render: impl FnOnce(&[Vec<MidiEvent>], u32) -> Result<Vec<Vec<f32>>, String>) -> Result<String, String> {
    if req.files.is_empty() {
        return Err("Pick an osu! sound for at least one instrument.".into());
    }
    let mut batches: Vec<Vec<MidiEvent>> = Vec::new();
    for file in &req.files {
        batches.extend(file_layer_batches(file, PACK_SAMPLE_RATE));
    }
    let raw_clips = render(&batches, PACK_SAMPLE_RATE)?;
    if raw_clips.len() != batches.len() {
        return Err("The VST3 rendered fewer sounds than asked for.".into());
    }
    let mut raw_iter = raw_clips.into_iter();
    let mut raw_by_file: Vec<Vec<Vec<f32>>> = Vec::with_capacity(req.files.len());
    for file in &req.files {
        let mut layer_clips = Vec::with_capacity(file.layers.len());
        for _ in 0..file.layers.len() {
            layer_clips.push(raw_iter.next().ok_or("The VST3 rendered fewer sounds than asked for.")?);
        }
        raw_by_file.push(layer_clips);
    }
    let shaped = shape_pack_clips(&req.files, &raw_by_file, PACK_SAMPLE_RATE, req.export_settings);
    if let Some(&silent_idx) = shaped.silent_indices.first() {
        let file = &req.files[silent_idx];
        return Err(format!("{} rendered silent ({}); nothing was saved.", file.names.join(" + "), file.file_name));
    }
    let mut wavs = Vec::with_capacity(shaped.clips.len());
    for (file, clip) in req.files.iter().zip(shaped.clips) {
        if clip.is_empty() {
            return Err(format!("{} rendered silent ({}); nothing was saved.", file.names.join(" + "), file.file_name));
        }
        wavs.push(bounce_plan::encode_wav16_stereo(&clip, PACK_SAMPLE_RATE));
    }
    std::fs::create_dir_all(&req.folder).map_err(|e| format!("Could not make the folder: {e}"))?;
    for (file, wav) in req.files.iter().zip(&wavs) {
        let path = req.folder.join(&file.file_name);
        let written = if req.replace { safe_write::write_new(&path, wav) } else { safe_write::create(&path, wav) };
        written.map_err(|e| format!("Could not write {}: {e}", file.file_name))?;
    }
    let rows: Vec<DrumRow> = req.files.iter().map(preset_row).collect();
    let audio = req.files.iter().zip(wavs).map(|(f, bytes)| DrumAudio { lane: f.slot_key.clone(), slot: f.slot_key.clone(), bytes }).collect();
    let count = req.files.len();
    let files = if count == 1 { "file" } else { "files" };
    let folder = dawsu_foundation::display_path(&req.folder);
    let (id, created) = drum_sample_presets::save_preset(data_root, &req.preset_name, &rows, audio)
        .map_err(|e| format!("Saved {count} {files} to {folder}, but the sample preset was not saved: {e}"))?;
    let saved_as = drum_sample_presets::list(data_root).into_iter().find(|p| p.id == id).map(|p| p.name).unwrap_or_else(|| req.preset_name.clone());
    Ok(if created {
        format!("Saved {count} {files} to {folder} and as sample preset \"{saved_as}\".")
    } else {
        format!("Saved {count} {files} to {folder}; these sounds already are sample preset \"{saved_as}\".")
    })
}

/// The preset row of one pack file, named after the instruments in it.
fn preset_row(file: &PackFile) -> DrumRow {
    let hex = dawsu_foundation::digest::sha256_hex(file.slot_key.as_bytes());
    DrumRow {
        // A GUID from the slot key, as Save samples as preset… makes its row ids.
        id: format!("{}-{}-{}-{}-{}", &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32]),
        name: file.names.join(" + "),
        lane: Some(file.slot_key.clone()),
        slot: None,
        midi_note: None,
        choke_group: None,
        input_note: None,
        midi_channel: None,
        snap_divisor: None,
        muted: false,
        kind: dawsu_hitsounding::drums::DrumKind::from_name(file.names.first().map_or("", String::as_str)),
        color: None,
    }
}

/// Result of rendering one [`PackFile`]'s raw layers offline on the preview worker.
#[derive(Debug, Clone)]
pub struct PackPreviewRender {
    pub file_name: String,
    pub render_signature: Vec<(u8, u8, u8)>,
    /// Raw stereo layer clips (one per layer in [`PackFile::layers`]) cached for instant CPU re-shaping.
    pub raw_layers: Vec<Vec<f32>>,
    /// Shaped preview clip ready for waveform display and edited audition.
    pub shaped: PackPreviewClip,
}

/// Completed background preview event delivered by [`Application::poll_vst3_pack_preview`].
#[derive(Debug, Clone)]
pub struct PackPreviewOutcome {
    pub generation: u64,
    pub file_name: String,
    pub auto_play: bool,
    pub result: Result<PackPreviewRender, String>,
}

/// Background render job slot for VST3 pack Sample Editor previews (never writes user files).
#[derive(Default)]
pub(crate) struct PackPreviewJobState {
    generation: u64,
    in_flight_file: Option<String>,
    cancel: Option<bounce_plan::BounceCancelToken>,
    rx: Option<std::sync::mpsc::Receiver<PackPreviewOutcome>>,
    ready: Option<PackPreviewOutcome>,
}

impl PackPreviewJobState {
    pub(crate) fn is_active(&self) -> bool {
        self.rx.is_some()
    }

    pub(crate) fn in_flight_file(&self) -> Option<&str> {
        self.in_flight_file.as_deref()
    }
}

/// Renders one [`PackFile`]'s layers via `render`, sanitizes raw audio, and computes the shaped
/// [`PackPreviewClip`] for waveform display and edited audition.
pub fn run_pack_preview_with(
    file: &PackFile,
    export_settings: PackExportSettings,
    render: impl FnOnce(&[Vec<MidiEvent>], u32) -> Result<Vec<Vec<f32>>, String>,
) -> Result<PackPreviewRender, String> {
    if file.layers.is_empty() {
        return Err("Pick an osu! sound with a MIDI note first.".into());
    }
    let batches = file_layer_batches(file, PACK_SAMPLE_RATE);
    let mut raw_layers = render(&batches, PACK_SAMPLE_RATE)?;
    if raw_layers.len() != file.layers.len() {
        return Err("The VST3 rendered fewer layers than asked for.".into());
    }
    for layer_pcm in &mut raw_layers {
        sanitize_stereo(layer_pcm);
    }
    let shaped = shape_file_preview(file, &raw_layers, PACK_SAMPLE_RATE, export_settings);
    Ok(PackPreviewRender { file_name: file.file_name.clone(), render_signature: file.render_signature(), raw_layers, shaped })
}

/// Whether `folder` is the open mapset's folder or inside it (opening a mapset never edits it).
fn inside_mapset(app: &Application, folder: &Path) -> bool {
    let Some(mapset) = app.document().and_then(|d| d.path.parent()).and_then(|p| std::fs::canonicalize(p).ok()) else { return false };
    std::fs::canonicalize(folder).is_ok_and(|f| f.starts_with(&mapset))
}

impl Application {
    /// The active drum map's name and its rows for the pack dialog, pre-filled from the map and
    /// the drum sound defaults; whether or not the Drums view is on (Drum Map Setup works from
    /// Hitsounds mode too).
    pub fn vst3_pack_rows(&self, drums: &crate::drum_view::DrumView) -> Option<(String, Vec<PackRow>)> {
        let (map, _) = drums.rows_even_when_off(self)?;
        Some((map.name.clone(), pack_rows(map, &self.shell.preferences.drum_sound_defaults)))
    }

    /// Renders the pack on the sample preset worker through the loaded Drum VST3; the outcome is
    /// [`Self::take_sample_preset_result`]. Refuses a folder inside the open mapset.
    pub fn start_vst3_pack(&mut self, req: PackRequest) -> Result<(), String> {
        if req.files.is_empty() {
            return Err("Pick an osu! sound for at least one instrument.".into());
        }
        if req.preset_name.trim().is_empty() {
            return Err("Type a preset name first.".into());
        }
        if inside_mapset(self, &req.folder) {
            return Err("Pick a folder outside the open mapset: making a pack never changes the mapset.".into());
        }
        let instance_id = self.plugins.drum_vst.as_ref().map(|v| v.instance_id.clone()).ok_or("Load a Drum VST3 instrument first.")?;
        let (plugin_path, plugin_uid) =
            self.plugins.vst3.instance_info(&instance_id).ok_or_else(|| format!("VST3 plug-in instance '{instance_id}' is not loaded."))?;
        let state_b64 = self.plugins.vst3.get_plugin_state(&instance_id).ok().filter(|s| !s.is_empty());
        let host_exe = self.plugins.vst3.host_executable().map_err(|e| e.to_string())?;
        let shm_name = self.plugins.vst3.next_shm_name();
        let warnings = self.plugins.vst3.warnings().clone();
        let tmp_dir = std::env::temp_dir().join(format!("dawsu-pack-vst3-{}-{}", std::process::id(), shm_name));
        self.request_preset_write(move |data_root| {
            run_pack(data_root, &req, |batches, rate| {
                crate::vst3::render_midi_batches_standalone(host_exe, shm_name, tmp_dir, plugin_path, plugin_uid, state_b64, batches, rate, None, &warnings)
                    .map_err(|e| e.to_string())
            })
        })
    }

    /// Renders `file`'s raw layers through the loaded Drum VST3 on a background thread so the UI
    /// thread never blocks. Poll with [`Self::poll_vst3_pack_preview`].
    pub fn request_vst3_pack_preview(&mut self, file: PackFile, export_settings: PackExportSettings, auto_play: bool) -> Result<u64, String> {
        if file.layers.is_empty() {
            return Err("Pick an osu! sound with a MIDI note first.".into());
        }
        let instance_id = self.plugins.drum_vst.as_ref().map(|v| v.instance_id.clone()).ok_or("Load a Drum VST3 instrument first.")?;
        let (plugin_path, plugin_uid) =
            self.plugins.vst3.instance_info(&instance_id).ok_or_else(|| format!("VST3 plug-in instance '{instance_id}' is not loaded."))?;
        let state_b64 = self.plugins.vst3.get_plugin_state(&instance_id).ok().filter(|s| !s.is_empty());
        let host_exe = self.plugins.vst3.host_executable().map_err(|e| e.to_string())?;
        let shm_name = self.plugins.vst3.next_shm_name();
        let warnings = self.plugins.vst3.warnings().clone();
        let tmp_dir = std::env::temp_dir().join(format!("dawsu-pack-preview-{}-{}", std::process::id(), shm_name));

        let slot = &mut self.jobs.async_jobs.vst3_pack_preview;
        if let Some(prev) = slot.cancel.take() {
            prev.cancel();
        }
        slot.generation = slot.generation.wrapping_add(1);
        let generation = slot.generation;
        let cancel = bounce_plan::BounceCancelToken::new();
        let worker_cancel = cancel.clone();
        let (send, recv) = std::sync::mpsc::channel();
        let file_name = file.file_name.clone();
        slot.in_flight_file = Some(file_name.clone());
        slot.cancel = Some(cancel);
        slot.rx = Some(recv);
        slot.ready = None;
        self.bump_view_revision();

        std::thread::spawn(move || {
            let result = run_pack_preview_with(&file, export_settings, |batches, rate| {
                crate::vst3::render_midi_batches_standalone(
                    host_exe,
                    shm_name,
                    tmp_dir,
                    plugin_path,
                    plugin_uid,
                    state_b64,
                    batches,
                    rate,
                    Some(&worker_cancel),
                    &warnings,
                )
                .map_err(|e| e.to_string())
            });
            let _ = send.send(PackPreviewOutcome { generation, file_name, auto_play, result });
        });
        Ok(generation)
    }

    pub(crate) fn poll_vst3_pack_preview_job(&mut self) {
        let Some(rx) = self.jobs.async_jobs.vst3_pack_preview.rx.as_ref() else {
            return;
        };
        let done = match rx.try_recv() {
            Ok(outcome) => Ok(outcome),
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Err("VST3 pack preview worker stopped unexpectedly.".to_owned()),
        };
        let slot = &mut self.jobs.async_jobs.vst3_pack_preview;
        slot.rx = None;
        slot.cancel = None;
        let in_flight = slot.in_flight_file.take().unwrap_or_default();
        match done {
            Ok(outcome) if outcome.generation == slot.generation => {
                slot.ready = Some(outcome);
                self.bump_view_revision();
            }
            Ok(_) => {}
            Err(msg) => {
                slot.ready = Some(PackPreviewOutcome { generation: slot.generation, file_name: in_flight, auto_play: false, result: Err(msg) });
                self.bump_view_revision();
            }
        }
    }

    /// Takes the latest finished VST3 pack preview outcome, polling the worker channel first.
    pub fn poll_vst3_pack_preview(&mut self) -> Option<PackPreviewOutcome> {
        self.poll_vst3_pack_preview_job();
        self.jobs.async_jobs.vst3_pack_preview.ready.take()
    }

    /// Whether an offline VST3 pack preview render is currently running in the background.
    pub fn vst3_pack_preview_running(&self) -> bool {
        self.jobs.async_jobs.vst3_pack_preview.is_active()
    }

    /// The output file currently being rendered for preview, if any.
    pub fn vst3_pack_preview_file(&self) -> Option<&str> {
        self.jobs.async_jobs.vst3_pack_preview.in_flight_file()
    }

    /// Cancels any in-flight VST3 pack preview and drops any unread result.
    pub fn cancel_vst3_pack_preview(&mut self) {
        let slot = &mut self.jobs.async_jobs.vst3_pack_preview;
        if let Some(cancel) = slot.cancel.take() {
            cancel.cancel();
        }
        slot.rx = None;
        slot.in_flight_file = None;
        slot.ready = None;
        slot.generation = slot.generation.wrapping_add(1);
    }

    /// Plays an interleaved stereo preview clip through the audio engine's one-shot audition path.
    /// Non-finite samples are sanitized to `0.0` and clamped to `[-1.0, 1.0]`.
    pub fn play_preview_clip(&self, pcm_stereo: &[f32], sample_rate: u32) -> bool {
        let len = pcm_stereo.len() & !1;
        if len == 0 {
            return false;
        }
        let Some(audio) = &self.playback.audio else {
            return false;
        };
        let samples: Vec<f32> = pcm_stereo[..len].iter().map(|&s| if s.is_finite() { s.clamp(-1.0, 1.0) } else { 0.0 }).collect();
        let clip = std::sync::Arc::new(dawsu_audio::AudioClip { samples, channels: 2, sample_rate: sample_rate.max(1) });
        audio.stop_auditions();
        audio.audition(clip, 1.0);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_foundation::{Hitsound, SampleSet, Sound};
    use dawsu_test_support::Scratch;
    use std::collections::BTreeMap;

    fn sound(set: SampleSet, hit: Hitsound, index: u32) -> SampleIdentity {
        SampleIdentity::Standard { set, sound: Sound::Hit(hit), index: CustomIndex::new(index) }
    }

    fn row(name: &str, lane: Option<&str>, note: Option<u8>) -> DrumRow {
        DrumRow {
            id: name.into(),
            name: name.into(),
            lane: lane.map(Into::into),
            slot: None,
            midi_note: note,
            choke_group: None,
            input_note: None,
            midi_channel: None,
            snap_divisor: None,
            muted: false,
            kind: dawsu_hitsounding::drums::DrumKind::from_name(name),
            color: None,
        }
    }

    fn map(rows: Vec<DrumRow>) -> DrumMap {
        DrumMap { id: "map".into(), name: "Kit".into(), rows, audio: Vec::new() }
    }

    fn pack_row(name: &str, note: u8, target: Option<SampleIdentity>, velocity: u8) -> PackRow {
        PackRow { name: name.into(), note: Some(note), channel: 9, target, velocity, gain_db: 0.0 }
    }

    #[test]
    fn rows_keep_their_lane_and_take_the_defaults_otherwise() {
        let kit = map(vec![
            row("Kick", Some("Skin|drum-hitnormal"), Some(36)),
            row("Kick Alt", Some("BeatmapFile|drum-hitnormal.wav"), Some(35)),
            row("Snare", None, Some(38)),
            row("FX", None, None),
        ]);
        let rows = pack_rows(&kit, &BTreeMap::new());
        assert_eq!(rows.len(), 4, "every instrument is listed");
        assert_eq!(rows[0].target, Some(sound(SampleSet::Drum, Hitsound::Normal, 1)), "a skin lane is saved as its index-1 file");
        assert_eq!(rows[1].target, None, "an alias of an earlier row's lane starts on Skip");
        let snare = rows[2].target.clone().expect("the snare gets a default sound");
        assert!(target_file_name(&snare).is_some());
        assert_ne!(target_file_name(&snare), target_file_name(&rows[0].target.clone().unwrap()), "a default never takes a lane in use");
        assert_eq!(rows[3].target, None, "a row without a note cannot be rendered");
        assert!(rows.iter().all(|r| r.velocity == DEFAULT_VELOCITY));
    }

    #[test]
    fn a_kit_without_lanes_is_pre_filled_from_the_drum_sound_defaults() {
        let kit = map(vec![row("Kick", None, Some(36)), row("Snare", None, Some(38)), row("Closed Hi-Hat", None, Some(42))]);
        let table = DrumFamily::sound_table(&BTreeMap::new());
        let names = ["Kick", "Snare", "Closed Hi-Hat"];
        let expected: Vec<Option<SampleIdentity>> = DrumFamily::osu_lanes_with(&names, &HashSet::new(), &table).into_iter().map(pack_target).collect();
        let rows = pack_rows(&kit, &BTreeMap::new());
        assert_eq!(rows.iter().map(|r| r.target.clone()).collect::<Vec<_>>(), expected);
        assert!(rows.iter().all(|r| r.target.is_some()));
    }

    #[test]
    fn the_plan_layers_rows_on_one_file_and_leaves_skips_out() {
        let rows = vec![
            pack_row("Kick", 36, Some(sound(SampleSet::Drum, Hitsound::Normal, 0)), 100),
            pack_row("Snare", 38, Some(sound(SampleSet::Soft, Hitsound::Clap, 1)), 90),
            pack_row("Sub", 35, Some(sound(SampleSet::Drum, Hitsound::Normal, 1)), 64),
            pack_row("Ride", 51, None, 100),
            pack_row("Crash", 49, Some(sound(SampleSet::Drum, Hitsound::Clap, 2)), 127),
        ];
        let plan = plan_pack(&rows);
        let names: Vec<&str> = plan.iter().map(|f| f.file_name.as_str()).collect();
        assert_eq!(names, ["drum-hitnormal.wav", "soft-hitclap.wav", "drum-hitclap2.wav"]);
        assert_eq!(
            plan[0].layers,
            vec![PackLayer { channel: 9, note: 36, velocity: 100, gain_db: 0.0 }, PackLayer { channel: 9, note: 35, velocity: 64, gain_db: 0.0 }],
            "index 0 and 1 are one file; each layer keeps its velocity"
        );
        assert_eq!(plan[0].names, ["Kick", "Sub"]);
        assert_eq!(plan[0].slot_key, "BeatmapFile|drum-hitnormal.wav");
        let skin_lane = lane_slot_identity(&crate::drum_preset_jobs::slot_identity("Skin|drum-hitnormal"));
        assert_eq!(crate::drum_preset_jobs::slot_identity(&plan[0].slot_key), skin_lane, "the preset fits a row on the skin's drum-hitnormal");
        let events = file_events(&plan[0], 1000);
        assert_eq!(events.iter().filter(|e| e.frame == 0 && e.status == 0x99).count(), 2, "layers start together");
    }

    fn tone(len: usize, amp: f32) -> Vec<f32> {
        (0..len).map(|i| if i % 4 < 2 { amp } else { -amp }).collect()
    }

    fn request(folder: PathBuf) -> PackRequest {
        let rows = vec![
            pack_row("Kick", 36, Some(sound(SampleSet::Drum, Hitsound::Normal, 1)), 100),
            pack_row("Snare", 38, Some(sound(SampleSet::Drum, Hitsound::Clap, 1)), 100),
        ];
        PackRequest { preset_name: "My Kit".into(), folder, files: plan_pack(&rows), replace: false, export_settings: PackExportSettings::default() }
    }

    #[test]
    fn a_pack_writes_the_named_files_and_a_preset_with_their_audio() {
        let scratch = Scratch::new("vst3-pack-run");
        let data_root = scratch.path("data");
        let folder = scratch.path("pack");
        let req = request(folder.clone());
        // Ten seconds of tone: the 3 s cap must cut it.
        let status = run_pack(&data_root, &req, |batches, rate| {
            assert_eq!(batches.len(), 2);
            Ok(batches.iter().map(|_| tone(rate as usize * 2 * 10, 0.25)).collect())
        })
        .unwrap();
        assert!(status.contains("sample preset \"My Kit\""), "{status}");
        for name in ["drum-hitnormal.wav", "drum-hitclap.wav"] {
            let bytes = std::fs::read(folder.join(name)).unwrap();
            assert_eq!(&bytes[..4], b"RIFF");
            let frames = (bytes.len() - 44) / 4;
            assert!(frames <= (PACK_SAMPLE_RATE as usize * PACK_MAX_MS as usize) / 1000, "capped at 3 s");
            let peak = bytes[44..].chunks(2).map(|c| i16::from_le_bytes([c[0], c[1]]).unsigned_abs()).max().unwrap();
            let want = (10f32.powf(PACK_PEAK_DBFS / 20.0) * 32767.0) as u16;
            assert!(peak.abs_diff(want) <= 2, "peak {peak} at -1 dBFS ({want})");
        }
        let item = drum_sample_presets::list(&data_root).into_iter().find(|p| p.name == "My Kit").expect("preset saved");
        let preset = drum_sample_presets::read_preset(&data_root, &item.id).unwrap();
        let mut slots: Vec<&str> = preset.audio.iter().map(|a| a.slot.as_str()).collect();
        slots.sort_unstable();
        assert_eq!(slots, ["BeatmapFile|drum-hitclap.wav", "BeatmapFile|drum-hitnormal.wav"]);
        assert_eq!(preset.audio.iter().find(|a| a.slot.ends_with("hitnormal.wav")).unwrap().bytes, std::fs::read(folder.join("drum-hitnormal.wav")).unwrap());
    }

    #[test]
    fn a_folder_inside_the_open_mapset_is_refused() {
        let scratch = Scratch::new("vst3-pack-mapset");
        let mapset = scratch.path("mapset");
        std::fs::create_dir_all(mapset.join("pack")).unwrap();
        let osu = mapset.join("Map.osu");
        std::fs::write(
            &osu,
            b"osu file format v14
[General]
Mode:0
[TimingPoints]
0,500,4,1,0,100,1,0
[HitObjects]
256,192,1000,1,0,0:0:0:0:
",
        )
        .unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.request_open(osu);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while app.jobs.busy {
            app.poll();
            assert!(std::time::Instant::now() < deadline, "open job timed out");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
        for folder in [mapset.clone(), mapset.join("pack")] {
            let error = app.start_vst3_pack(request(folder)).unwrap_err();
            assert!(error.contains("outside the open mapset"), "{error}");
        }
        assert!(!app.sample_preset_job_running(), "nothing was started");
    }

    #[test]
    fn existing_files_are_kept_unless_replace_all_and_a_silent_render_writes_nothing() {
        let scratch = Scratch::new("vst3-pack-replace");
        let data_root = scratch.path("data");
        let folder = scratch.path("pack");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("drum-hitnormal.wav"), b"old").unwrap();
        let mut req = request(folder.clone());
        assert_eq!(existing_files(&folder, &req.files), ["drum-hitnormal.wav"]);
        let loud = |batches: &[Vec<MidiEvent>], _rate: u32| Ok(batches.iter().map(|_| tone(4_000, 0.5)).collect());
        assert!(run_pack(&data_root, &req, loud).is_err(), "never overwrites without Replace all");
        assert_eq!(std::fs::read(folder.join("drum-hitnormal.wav")).unwrap(), b"old");

        let silent =
            |batches: &[Vec<MidiEvent>], _rate: u32| Ok(batches.iter().enumerate().map(|(i, _)| tone(4_000, if i == 1 { 0.0 } else { 0.5 })).collect());
        req.replace = true;
        let error = run_pack(&data_root, &req, silent).unwrap_err();
        assert!(error.contains("Snare") && error.contains("silent"), "{error}");
        assert_eq!(std::fs::read(folder.join("drum-hitnormal.wav")).unwrap(), b"old", "a silent sound stops the pack before any write");

        run_pack(&data_root, &req, loud).unwrap();
        assert_ne!(std::fs::read(folder.join("drum-hitnormal.wav")).unwrap(), b"old", "Replace all replaces");
    }

    #[test]
    fn plan_pack_with_settings_syncs_trim_across_layered_rows_and_run_pack_applies_layer_gain() {
        let scratch = Scratch::new("vst3-pack-layered-gain");
        let data_root = scratch.path("data");
        let folder = scratch.path("pack");
        let target = Some(sound(SampleSet::Drum, Hitsound::Normal, 1));
        let rows = vec![
            PackRow { name: "Kick R".into(), note: Some(36), channel: 9, target: target.clone(), velocity: 100, gain_db: -3.0 },
            PackRow { name: "Kick L".into(), note: Some(35), channel: 9, target, velocity: 100, gain_db: -9.0206 },
        ];
        let custom = PackSampleSettings { auto_trim_silence: false, start_offset_ms: 0, max_length_ms: 200, fade_in_ms: 0, fade_out_ms: 0 };
        let mut settings_map = BTreeMap::new();
        settings_map.insert("drum-hitnormal.wav".to_owned(), custom);
        let files = plan_pack_with_settings(&rows, &settings_map);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].layers.len(), 2);
        assert_eq!(files[0].settings, custom);

        let req = PackRequest {
            preset_name: "Layered Kit".into(),
            folder: folder.clone(),
            files: files.clone(),
            replace: false,
            export_settings: PackExportSettings { normalize_mode: PackNormalizeMode::PerSampleThenGain, target_peak_dbfs: -1.0 },
        };
        // Render 2 separate layer batches: layer 0 active in first half, layer 1 in second half.
        let half = (PACK_SAMPLE_RATE as usize / 10) * 2; // 100 ms stereo
        let mut l0 = vec![0.0f32; half * 2];
        let mut l1 = vec![0.0f32; half * 2];
        l0[..half].fill(0.4);
        l1[half..].fill(0.4);
        run_pack(&data_root, &req, |batches, _rate| {
            assert_eq!(batches.len(), 2, "each layer is rendered as its own MIDI batch");
            Ok(vec![l0.clone(), l1.clone()])
        })
        .unwrap();

        let bytes = std::fs::read(folder.join("drum-hitnormal.wav")).unwrap();
        let samples: Vec<i16> = bytes[44..].as_chunks::<2>().0.iter().map(|&c| i16::from_le_bytes(c)).collect();
        let peak_first = samples[..half].iter().map(|s| s.unsigned_abs()).max().unwrap() as f32;
        let peak_second = samples[half..].iter().map(|s| s.unsigned_abs()).max().unwrap() as f32;
        assert!(((peak_second / peak_first) - 0.5).abs() < 0.01, "layer 2 should be 6 dB below layer 1 ({peak_second} / {peak_first})");
        let want_first = db_to_linear(-4.0) * 32767.0;
        assert!((peak_first - want_first).abs() <= 5.0, "layer 1 peak {peak_first} vs {want_first}");

        // Preview helper produces matching raw layers and shaped peaks/duration.
        let preview = run_pack_preview_with(&files[0], req.export_settings, |batches, _| {
            assert_eq!(batches.len(), 2);
            Ok(vec![l0, l1])
        })
        .unwrap();
        assert_eq!(preview.raw_layers.len(), 2);
        assert_eq!(preview.shaped.duration_ms, 200);
        assert_eq!(preview.shaped.waveform_peaks.len(), PREVIEW_WAVEFORM_BARS);
        assert!(!preview.shaped.silent);
    }
}

//! VST3 kit to hitsound pack (R-VST3-PACK-MAKER): the user picks which osu! sample file each
//! instrument of the loaded Drum VST3 becomes; each file is rendered once offline (rows that pick
//! the same file are layered at their own velocities), capped at 10 s, peak-normalized to -1 dBFS,
//! written as 16-bit WAV to a folder the user picked and saved as a sample preset, so the kit
//! works later without the VST3. It makes sample files only; it never places hits (osu! RC).

use crate::Application;
use crate::bounce_plan;
use crate::drum_preset_jobs::lane_slot_identity;
use crate::drum_sample_presets;
use dawsu_audio_instruments::host::MidiEvent;
use dawsu_foundation::{CustomIndex, SampleIdentity};
use dawsu_sample_editor::SampleEditRecipe;
#[path = "pack_publish.rs"]
mod pack_publish;
pub use dawsu_audio::add_wav_title;
pub use pack_publish::PackReview;
#[path = "pack_takes.rs"]
mod pack_takes;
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
pub const PACK_MAX_MS: u32 = 10_000;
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
    /// An extra lane of the drum above it, such as a ghost note.
    pub extra: bool,
    /// The drum it is one sound of. The sounds of one drum keep their loudness against each other.
    pub piece: Option<String>,
}

/// One file of the pack: the rows layered into it and its Sample Editor edits.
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
    /// Sample Editor edits, shared by every layer in this file.
    pub recipe: SampleEditRecipe,
    /// The drum all its layers belong to; `None` when they come from several.
    pub piece: Option<String>,
}

impl PackFile {
    /// Render key for caching raw VST3 layer renders (excludes gain and edits).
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
    let names: Vec<_> = without.iter().map(|&i| map.rows[i].drum_name()).collect();
    let names: Vec<&str> = names.iter().map(AsRef::as_ref).collect();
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
            PackRow {
                name: row.name.clone(),
                note: row.midi_note,
                channel: row_channel(row),
                target,
                velocity: row.strength.unwrap_or(DEFAULT_VELOCITY),
                gain_db: 0.0,
                extra: i > 0 && row.piece.is_some() && map.rows[i - 1].piece == row.piece,
                piece: row.piece.clone(),
            }
        })
        .collect()
}

/// A row's zero-based MIDI channel; `None` is the GM drum channel 10.
fn row_channel(row: &DrumRow) -> u8 {
    row.midi_channel.filter(|c| (1..=16).contains(c)).map_or(9, |c| c - 1)
}

/// The files the rows make, in the order their first row comes: rows that pick the same file
/// are its layers; Skip rows and rows without a note are left out, without edits.
pub fn plan_pack(rows: &[PackRow]) -> Vec<PackFile> {
    plan_pack_with_edits(rows, &BTreeMap::new())
}

/// Like [`plan_pack`], with the Sample Editor edits of each file, keyed by `file_name`.
pub fn plan_pack_with_edits(rows: &[PackRow], edits: &BTreeMap<String, SampleEditRecipe>) -> Vec<PackFile> {
    let mut files: Vec<PackFile> = Vec::new();
    for row in rows {
        let (Some(note), Some(file_name)) = (row.note, row.target.as_ref().and_then(target_file_name)) else { continue };
        let layer = PackLayer { channel: row.channel & 0x0F, note: note & 0x7F, velocity: row.velocity.clamp(1, 127), gain_db: clamp_gain_db(row.gain_db) };
        if let Some(file) = files.iter_mut().find(|f| f.file_name == file_name) {
            file.layers.push(layer);
            file.names.push(row.name.clone());
            file.piece = file.piece.take().filter(|piece| row.piece.as_ref() == Some(piece));
        } else {
            let recipe = edits.get(&file_name).map(SampleEditRecipe::sanitized).unwrap_or_default();
            files.push(PackFile {
                slot_key: format!("BeatmapFile|{file_name}"),
                file_name,
                layers: vec![layer],
                names: vec![row.name.clone()],
                recipe,
                piece: row.piece.clone(),
            });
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
/// clip per layer batch at [`PACK_SAMPLE_RATE`]), mixes per-instrument gain, applies each file's
/// edits and pack-level normalization, refuses a silent file before anything is written,
/// then writes the folder and saves the preset. Returns the status line.
pub fn run_pack(data_root: &Path, req: &PackRequest, render: impl FnOnce(&[Vec<MidiEvent>], u32) -> Result<Vec<Vec<f32>>, String>) -> Result<String, String> {
    run_pack_job(data_root, req, None, &PackProgress::default(), render)
}

#[derive(Default)]
struct PackProgress {
    cancel: bounce_plan::BounceCancelToken,
    stage: std::sync::atomic::AtomicUsize,
    count: usize,
}

impl PackProgress {
    fn check(&self, stage: usize) -> Result<(), String> {
        self.stage.store(stage, std::sync::atomic::Ordering::Release);
        if self.cancel.is_cancelled() { Err("Pack export cancelled.".into()) } else { Ok(()) }
    }
}

fn silent_layer(file: &PackFile, index: usize) -> String {
    let name = file.names.get(index).map_or("Instrument", String::as_str);
    let layer = file.layers[index];
    format!("{name} rendered silent (MIDI {}, velocity {}, {}). Check the loaded kit.", layer.note, layer.velocity, file.file_name)
}

fn check_layers(file: &PackFile, clips: &[Vec<f32>]) -> Result<(), String> {
    if let Some(index) = clips.iter().position(|pcm| pack_takes::silent(pcm)) {
        return Err(silent_layer(file, index));
    }
    Ok(())
}

fn run_pack_job(
    data_root: &Path,
    req: &PackRequest,
    reviewed: Option<pack_publish::Batch>,
    progress: &PackProgress,
    render: impl FnOnce(&[Vec<MidiEvent>], u32) -> Result<Vec<Vec<f32>>, String>,
) -> Result<String, String> {
    if req.files.is_empty() {
        return Err("Pick an osu! sound for at least one instrument.".into());
    }
    let batch = if let Some(batch) = reviewed {
        batch.verify_folder(None)?;
        batch.verify_files()?;
        batch
    } else {
        pack_publish::Batch::review(req)?
    };
    let mut batches: Vec<Vec<MidiEvent>> = Vec::new();
    for file in &req.files {
        batches.extend(file_layer_batches(file, PACK_SAMPLE_RATE));
    }
    progress.check(0)?;
    let raw_clips = render(&batches, PACK_SAMPLE_RATE)?;
    progress.check(1)?;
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
        check_layers(file, &layer_clips)?;
        raw_by_file.push(layer_clips);
    }
    let shaped = shape_pack_clips(&req.files, &raw_by_file, PACK_SAMPLE_RATE, req.export_settings)?;
    let cut_tails: Vec<&str> = shaped.cut_indices.iter().map(|&idx| req.files[idx].file_name.as_str()).collect();
    if let Some(&silent_idx) = shaped.silent_indices.first() {
        let file = &req.files[silent_idx];
        return Err(format!("{} rendered silent ({}); nothing was saved.", file.names.join(" + "), file.file_name));
    }
    let mut wavs = Vec::with_capacity(shaped.clips.len());
    for (file, clip) in req.files.iter().zip(shaped.clips) {
        if clip.is_empty() {
            return Err(format!("{} rendered silent ({}); nothing was saved.", file.names.join(" + "), file.file_name));
        }
        let mut wav = bounce_plan::encode_wav16_stereo(&clip, PACK_SAMPLE_RATE);
        // osu! needs the file name; the sample browser shows the instrument.
        add_wav_title(&mut wav, &file.names.join(" + "));
        wavs.push(wav);
    }
    let (id, created) = batch.publish(
        data_root,
        &wavs,
        |n| progress.check(n + 1),
        || {
            let rows: Vec<DrumRow> = req.files.iter().map(preset_row).collect();
            let audio =
                req.files.iter().zip(&wavs).map(|(f, bytes)| DrumAudio { lane: f.slot_key.clone(), slot: f.slot_key.clone(), bytes: bytes.clone() }).collect();
            drum_sample_presets::save_preset(data_root, &req.preset_name, &rows, audio)
        },
    )?;
    let count = req.files.len();
    let files = if count == 1 { "file" } else { "files" };
    let folder = dawsu_foundation::display_path(&req.folder);
    let saved_as = drum_sample_presets::list(data_root).into_iter().find(|p| p.id == id).map(|p| p.name).unwrap_or_else(|| req.preset_name.clone());
    let mut status = if created {
        format!("Saved {count} {files} to {folder} and as sample preset \"{saved_as}\".")
    } else {
        format!("Saved {count} {files} to {folder}; these sounds already are sample preset \"{saved_as}\".")
    };
    if req.files.iter().any(|file| file.layers.len() > 1) {
        status.push_str(" Layered sounds share one WAV and have no single MIDI note in this preset.");
    }
    if !cut_tails.is_empty() {
        status.push_str(&format!(" The length limit cut audible tails in {}.", cut_tails.join(", ")));
    }
    Ok(status)
}

/// The preset row of one pack file, named after the instruments in it.
fn preset_row(file: &PackFile) -> DrumRow {
    let hex = dawsu_foundation::digest::sha256_hex(file.slot_key.as_bytes());
    let single = match file.layers.as_slice() {
        [layer] => Some(layer),
        _ => None,
    };
    DrumRow {
        // A GUID from the slot key, as Save samples as preset… makes its row ids.
        id: format!("{}-{}-{}-{}-{}", &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32]),
        name: file.names.join(" + "),
        lane: Some(file.slot_key.clone()),
        slot: None,
        midi_note: single.map(|layer| layer.note),
        choke_group: None,
        input_note: None,
        midi_channel: single.map(|layer| layer.channel + 1),
        strength: single.map(|layer| layer.velocity),
        input_velocity: None,
        snap_divisor: None,
        muted: false,
        piece: None,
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
}

/// Completed background preview event delivered by [`Application::poll_vst3_pack_preview`].
#[derive(Debug, Clone)]
pub struct PackPreviewOutcome {
    pub generation: u64,
    pub file_name: String,
    pub result: Result<PackPreviewRender, String>,
}

/// Background render job slot for VST3 pack Sample Editor previews (never writes user files).
#[derive(Default)]
pub(crate) struct PackPreviewJobState {
    export: std::sync::Weak<PackProgress>,
    cache: pack_takes::Cache,
    /// The kit loaded for renders while the pack maker is open. Only workers lock it.
    host: std::sync::Arc<std::sync::Mutex<Option<crate::vst3::OfflineRenderer>>>,
    preview_open: bool,
    /// The instrument and its settings the open pack maker renders with. Asking the plug-in for
    /// them blocks the editor, so that happens once.
    kit: Option<(String, String)>,
    generation: u64,
    in_flight_file: Option<String>,
    cancel: Option<bounce_plan::BounceCancelToken>,
    rx: Option<std::sync::mpsc::Receiver<PackPreviewOutcome>>,
    ready: Option<PackPreviewOutcome>,
}

impl PackPreviewJobState {
    // While a dialog owns a preview, never silently swap its cache for a
    // different kit. Closing releases the guard, keeping same-kit retries.
    fn takes_for_request(
        &mut self,
        instance: &str,
        state: Option<&str>,
        choke: [u8; 128],
    ) -> Result<std::sync::Arc<std::sync::Mutex<pack_takes::Takes>>, String> {
        if self.preview_open { self.cache.checked(instance, state, choke) } else { Ok(self.cache.for_kit(instance, state, choke)) }
    }

    /// Stops the render under way and closes the host. A pack maker still open keeps its kit, so
    /// it reports a changed one instead of mixing two.
    pub(crate) fn unload_kit(&mut self) {
        if let Some(cancel) = self.cancel.take() {
            cancel.cancel();
        }
        // Closing the host waits for it to quit: not on the editor thread.
        if std::sync::Arc::strong_count(&self.host) > 1 || self.host.try_lock().is_ok_and(|host| host.is_some()) {
            let host = std::mem::take(&mut self.host);
            std::thread::spawn(move || drop(host));
        }
    }

    pub(crate) fn is_active(&self) -> bool {
        self.rx.is_some()
    }

    pub(crate) fn in_flight_file(&self) -> Option<&str> {
        self.in_flight_file.as_deref()
    }
}

/// Renders one [`PackFile`]'s layers via `render` and sanitizes the raw audio.
pub fn run_pack_preview_with(
    file: &PackFile,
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
    check_layers(file, &raw_layers)?;
    Ok(PackPreviewRender { file_name: file.file_name.clone(), render_signature: file.render_signature(), raw_layers })
}

/// The picker returns an existing folder. Refuse missing or inaccessible
/// destinations instead of recreating a directory whose location we cannot verify.
fn external_pack_folder(document: Option<&Path>, folder: &Path) -> Result<PathBuf, String> {
    let error = "Pick an existing folder outside the open mapset. Making a pack never changes the mapset.";
    let folder = folder.canonicalize().map_err(|_| error)?;
    if !folder.is_dir() {
        return Err(error.into());
    }
    if let Some(path) = document {
        let mapset = path.parent().ok_or(error)?.canonicalize().map_err(|_| error)?;
        if folder.starts_with(mapset) {
            return Err(error.into());
        }
    }
    Ok(folder)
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
    pub fn start_vst3_pack(&mut self, mut req: PackRequest) -> Result<(), String> {
        req.folder = external_pack_folder(self.document().map(|d| d.path.as_path()), &req.folder)?;
        if req.replace {
            return Err("Review the pack folder before replacing files.".into());
        }
        self.launch_pack(req, None)
    }

    /// Export only the reviewed mapping, checking the same destinations before render and publication.
    pub fn start_reviewed_vst3_pack(&mut self, review: PackReview) -> Result<(), String> {
        self.launch_pack(review.request, Some(review.batch))
    }

    fn launch_pack(&mut self, req: PackRequest, reviewed: Option<pack_publish::Batch>) -> Result<(), String> {
        if req.files.is_empty() {
            return Err("Pick an osu! sound for at least one instrument.".into());
        }
        if req.preset_name.trim().is_empty() {
            return Err("Type a preset name first.".into());
        }
        let document = self.document().map(|d| d.path.clone());
        let instance_id = self.plugins.drum_vst.as_ref().map(|v| v.instance_id.clone()).ok_or("Load a Drum VST3 instrument first.")?;
        let (plugin_path, plugin_uid) =
            self.plugins.vst3.instance_info(&instance_id).ok_or_else(|| format!("VST3 plug-in instance '{instance_id}' is not loaded."))?;
        let state_b64 = self.plugins.vst3.get_plugin_state(&instance_id).ok().filter(|s| !s.is_empty());
        let choke = self.plugins.drum_vst.as_ref().unwrap().choke_snapshot();
        let takes = self.jobs.async_jobs.vst3_pack_preview.takes_for_request(&instance_id, state_b64.as_deref(), choke)?;
        let host_exe = self.plugins.vst3.host_executable().map_err(|e| e.to_string())?;
        let shm_name = self.plugins.vst3.next_shm_name();
        let warnings = self.plugins.vst3.warnings().clone();
        let tmp_dir = std::env::temp_dir().join(format!("dawsu-pack-vst3-{}-{}", std::process::id(), shm_name));
        let progress = std::sync::Arc::new(PackProgress { count: req.files.len(), ..Default::default() });
        let handle = std::sync::Arc::downgrade(&progress);
        self.request_preset_write(move |data_root| {
            if let Some(batch) = &reviewed {
                batch.verify_folder(document.as_deref())?;
            }
            run_pack_job(data_root, &req, reviewed, &progress, |batches, rate| {
                takes.lock().map_err(|_| "Drum preview cache unavailable.")?.resolve(&req.files, batches, false, |batches| {
                    crate::vst3::render_midi_batches_standalone(
                        host_exe,
                        shm_name,
                        tmp_dir,
                        plugin_path,
                        plugin_uid,
                        state_b64,
                        batches,
                        rate,
                        Some(&progress.cancel),
                        &warnings,
                    )
                    .map_err(|e| e.to_string())
                })
            })
        })?;
        self.jobs.async_jobs.vst3_pack_preview.export = handle;
        Ok(())
    }

    /// Reports the current export stage until the worker has finished. The preset
    /// commit is final, even if cancellation arrives after the last file check.
    pub fn vst3_pack_progress(&self) -> Option<(String, bool)> {
        let job = self.jobs.async_jobs.vst3_pack_preview.export.upgrade()?;
        let stage = job.stage.load(std::sync::atomic::Ordering::Acquire);
        let cancelled = job.cancel.is_cancelled();
        let label = match stage {
            _ if stage > job.count + 1 => "Saving preset…".into(),
            _ if cancelled => "Cancelling export and checking files…".into(),
            0 => format!("Rendering {} sounds…", job.count),
            1 => "Preparing WAV files…".into(),
            n => format!("Writing WAV {} of {}…", n - 1, job.count),
        };
        Some((label, !cancelled && stage <= job.count + 1))
    }

    pub fn cancel_vst3_pack(&self) {
        if let Some(job) = self.jobs.async_jobs.vst3_pack_preview.export.upgrade() {
            job.cancel.cancel();
        }
    }

    /// Renders `file`'s raw layers through the loaded Drum VST3 on a background thread so the UI
    /// thread never blocks. The kit is loaded once and stays loaded until
    /// [`Self::cancel_vst3_pack_preview`]; a sound rendered before with this kit is reused. Poll with [`Self::poll_vst3_pack_preview`].
    pub fn request_vst3_pack_preview(&mut self, file: PackFile) -> Result<u64, String> {
        if file.layers.is_empty() {
            return Err("Pick an osu! sound with a MIDI note first.".into());
        }
        let instance_id = self.plugins.drum_vst.as_ref().map(|v| v.instance_id.clone()).ok_or("Load a Drum VST3 instrument first.")?;
        let (plugin_path, plugin_uid) =
            self.plugins.vst3.instance_info(&instance_id).ok_or_else(|| format!("VST3 plug-in instance '{instance_id}' is not loaded."))?;
        let state_b64 = match &self.jobs.async_jobs.vst3_pack_preview.kit {
            Some((instance, state)) if *instance == instance_id => Some(state.clone()),
            Some(_) => return Err(pack_takes::KIT_CHANGED.into()),
            None => self.plugins.vst3.get_plugin_state(&instance_id).ok().filter(|s| !s.is_empty()),
        };
        let choke = self.plugins.drum_vst.as_ref().unwrap().choke_snapshot();
        let takes = self.jobs.async_jobs.vst3_pack_preview.takes_for_request(&instance_id, state_b64.as_deref(), choke)?;
        let host_exe = self.plugins.vst3.host_executable().map_err(|e| e.to_string())?;
        let shm_name = self.plugins.vst3.next_shm_name();
        let warnings = self.plugins.vst3.warnings().clone();
        let tmp_dir = std::env::temp_dir().join(format!("dawsu-pack-preview-{}-{}", std::process::id(), shm_name));

        if state_b64.is_none() {
            return Err("Cannot freeze a preview without the instrument settings. Check the loaded kit.".into());
        }
        let slot = &mut self.jobs.async_jobs.vst3_pack_preview;
        slot.preview_open = true;
        slot.kit = state_b64.clone().map(|state| (instance_id, state));
        if let Some(prev) = slot.cancel.take() {
            prev.cancel();
        }
        slot.generation = slot.generation.wrapping_add(1);
        let generation = slot.generation;
        let host = slot.host.clone();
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
            let result = run_pack_preview_with(&file, |batches, rate| {
                takes.lock().map_err(|_| "Drum preview cache unavailable.")?.resolve(std::slice::from_ref(&file), batches, false, |batches| {
                    let mut host = host.lock().map_err(|_| "The drum kit renderer is unavailable.")?;
                    // Taken out while it renders, so a failed one is closed and the next render loads the kit again.
                    let mut renderer = match host.take() {
                        Some(renderer) => renderer,
                        None => {
                            let config = dawsu_audio_instruments::host::Vst3HostConfig {
                                host_executable: host_exe,
                                shm_name,
                                parent_pid: std::process::id(),
                                plugin_path,
                                plugin_uid,
                                offline: true,
                                sample_rate_hz: rate,
                            };
                            crate::vst3::OfflineRenderer::open(config, state_b64.as_deref(), &warnings).map_err(|e| e.to_string())?
                        }
                    };
                    let clips = renderer.render(&tmp_dir, batches, Some(&worker_cancel)).map_err(|e| e.to_string())?;
                    *host = Some(renderer);
                    Ok(clips)
                })
            });
            let _ = send.send(PackPreviewOutcome { generation, file_name, result });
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
                slot.ready = Some(PackPreviewOutcome { generation: slot.generation, file_name: in_flight, result: Err(msg) });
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

    /// Cancels any in-flight VST3 pack preview, drops any unread result and unloads the kit.
    pub fn cancel_vst3_pack_preview(&mut self) {
        let slot = &mut self.jobs.async_jobs.vst3_pack_preview;
        slot.preview_open = false;
        slot.kit = None;
        slot.unload_kit();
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
            strength: None,
            input_velocity: None,
            snap_divisor: None,
            muted: false,
            piece: None,
            kind: dawsu_hitsounding::drums::DrumKind::from_name(name),
            color: None,
        }
    }

    fn map(rows: Vec<DrumRow>) -> DrumMap {
        DrumMap { id: "map".into(), name: "Kit".into(), rows, audio: Vec::new() }
    }

    fn pack_row(name: &str, note: u8, target: Option<SampleIdentity>, velocity: u8) -> PackRow {
        PackRow { name: name.into(), note: Some(note), channel: 9, target, velocity, gain_db: 0.0, extra: false, piece: None }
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
    fn the_sounds_of_one_drum_are_its_extra_lanes() {
        let of = |piece: &str, name: &str, note| DrumRow { piece: Some(piece.into()), ..row(name, None, Some(note)) };
        let kit = map(vec![of("Snare", "Snare", 38), of("Snare", "Ghost", 38), of("Ride", "Ride", 51), row("Kick", None, Some(36))]);
        let rows = pack_rows(&kit, &BTreeMap::new());
        assert_eq!(rows.iter().map(|r| r.extra).collect::<Vec<_>>(), [false, true, false, false]);
        let snare_table = DrumFamily::sound_table(&BTreeMap::new());
        let expected = DrumFamily::osu_lanes_with(&["Snare", "Snare Ghost", "Ride", "Kick"], &HashSet::new(), &snare_table);
        assert_eq!(rows[1].target, pack_target(expected[1].clone()), "a ghost note of the snare gets a snare sound");
        let plan = plan_pack(&rows);
        assert_eq!(plan.iter().map(|f| f.piece.as_deref()).collect::<Vec<_>>(), [Some("Snare"), Some("Snare"), Some("Ride"), None]);
        // A file with a ride in it as well is no longer one of the snare's sounds.
        let mut layered = rows.clone();
        layered[2].target = layered[1].target.clone();
        assert_eq!(plan_pack(&layered).iter().map(|f| f.piece.as_deref()).collect::<Vec<_>>(), [Some("Snare"), None, None]);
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
        assert_eq!(crate::drum_preset_jobs::slot_identity("Skin|drum-hitnormal1"), skin_lane, "and a row on index 1 without its file");
        let events = file_events(&plan[0], 1000);
        assert_eq!(events.iter().filter(|e| e.frame == 0 && e.status == 0x99).count(), 2, "layers start together");
    }

    /// The audio of a pack file: the instrument's name comes after it.
    fn wav_audio(bytes: &[u8]) -> &[u8] {
        &bytes[44..44 + u32::from_le_bytes(bytes[40..44].try_into().unwrap()) as usize]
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
    fn silent_layer_cannot_hide_behind_an_audible_row() {
        let scratch = Scratch::new("pack-missing-layer");
        let mut req = request(scratch.path("pack"));
        let snare = req.files.pop().unwrap();
        req.files[0].layers.extend(snare.layers);
        req.files[0].names.extend(snare.names);
        let render = |_: &[Vec<MidiEvent>], _: u32| Ok(vec![tone(4000, 0.4), vec![0.; 4000]]);
        let err = run_pack(&scratch.path("data"), &req, render).unwrap_err();
        assert!(err.contains("Snare") && err.contains("38") && err.contains("drum-hitnormal.wav"), "{err}");
        assert!(!req.folder.join("drum-hitnormal.wav").exists());
        let err = run_pack_preview_with(&req.files[0], render).unwrap_err();
        assert!(err.contains("Snare"), "{err}");
    }

    #[test]
    fn a_pack_writes_the_named_files_and_a_preset_with_their_audio() {
        let scratch = Scratch::new("vst3-pack-run");
        let data_root = scratch.path("data");
        let folder = scratch.path("pack");
        let req = request(folder.clone());
        // Twelve seconds of tone: the 10 s cap must cut it.
        let status = run_pack(&data_root, &req, |batches, rate| {
            assert_eq!(batches.len(), 2);
            Ok(batches.iter().map(|_| tone(rate as usize * 2 * 12, 0.25)).collect())
        })
        .unwrap();
        assert!(status.contains("sample preset \"My Kit\""), "{status}");
        assert!(status.contains("tail") && status.contains("drum-hitnormal.wav") && status.contains("drum-hitclap.wav"), "{status}");
        for name in ["drum-hitnormal.wav", "drum-hitclap.wav"] {
            let bytes = std::fs::read(folder.join(name)).unwrap();
            assert_eq!(&bytes[..4], b"RIFF");
            let audio = wav_audio(&bytes);
            let frames = audio.len() / 4;
            assert!(frames <= (PACK_SAMPLE_RATE as usize * PACK_MAX_MS as usize) / 1000, "capped at 10 s");
            let peak = audio.chunks(2).map(|c| i16::from_le_bytes([c[0], c[1]]).unsigned_abs()).max().unwrap();
            let want = (10f32.powf(PACK_PEAK_DBFS / 20.0) * 32767.0) as u16;
            assert!(peak.abs_diff(want) <= 2, "peak {peak} at -1 dBFS ({want})");
            let instrument = if name == "drum-hitnormal.wav" { &req.files[0] } else { &req.files[1] }.names.join(" + ");
            assert_eq!(dawsu_audio::read_wav_title(&folder.join(name)), Some(instrument), "the file knows its instrument");
        }
        let item = drum_sample_presets::list(&data_root).into_iter().find(|p| p.name == "My Kit").expect("preset saved");
        let preset = drum_sample_presets::read_preset(&data_root, &item.id).unwrap();
        assert_eq!(preset.rows.iter().map(|r| (r.midi_note, r.midi_channel)).collect::<Vec<_>>(), [(Some(36), Some(10)), (Some(38), Some(10))]);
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
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while app.jobs.busy {
            app.poll();
            assert!(std::time::Instant::now() < deadline, "open job timed out");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
        for folder in [mapset.clone(), mapset.join("pack"), mapset.join("new-pack")] {
            let error = app.start_vst3_pack(request(folder)).unwrap_err();
            assert!(error.contains("outside the open mapset"), "{error}");
        }
        assert!(!app.sample_preset_job_running(), "nothing was started");
    }

    #[test]
    fn separate_outputs_freeze_distinct_takes_for_the_same_note() {
        let scratch = Scratch::new("alternate-takes");
        let mut files = request(scratch.path("pack")).files;
        files[1].layers = files[0].layers.clone();
        let batch = file_layer_batches(&files[0], PACK_SAMPLE_RATE);
        let mut cache = pack_takes::Takes::default();
        for (index, file) in files.iter().enumerate() {
            cache.resolve(std::slice::from_ref(file), &batch, true, |_| Ok(vec![tone(200, if index == 0 { 0.25 } else { 0.75 })])).unwrap();
        }
        let both = [batch[0].clone(), batch[0].clone()];
        let clips = cache.resolve(&files, &both, false, |_| panic!("lost a take")).unwrap();
        assert_eq!((clips[0][0], clips[1][0]), (0.25, 0.75));
    }

    #[test]
    fn pack_retry_uses_the_preview_take_and_only_renders_missing_layers() {
        let scratch = Scratch::new("pack-takes");
        let req = request(scratch.path("pack"));
        let data = scratch.path("data");
        let mut takes = pack_takes::Takes::default();
        let kick = file_layer_batches(&req.files[0], PACK_SAMPLE_RATE);
        let sample = tone(4_000, 0.4);
        let raw = takes.resolve(&req.files, &kick, true, |_| Ok(vec![sample.clone()])).unwrap();
        assert_eq!(raw[0], sample);
        std::fs::create_dir(&data).unwrap();
        let block = data.join("drum-maps");
        std::fs::write(&block, b"blocked").unwrap();
        let first = run_pack(&data, &req, |batches, _| {
            takes.resolve(&req.files, batches, false, |missing| {
                assert_eq!(missing, file_layer_batches(&req.files[1], PACK_SAMPLE_RATE));
                Ok(vec![tone(4_000, 0.3)])
            })
        });
        assert!(first.is_err());
        std::fs::remove_file(block).unwrap();
        run_pack(&data, &req, |batches, _| takes.resolve(&req.files, batches, false, |_| panic!("retry rerendered"))).unwrap();
        let second = takes.resolve(&req.files, &kick, true, |_| Ok(vec![tone(4_000, 0.7)])).unwrap();
        assert_ne!(raw, second);
        assert_eq!(takes.resolve(&req.files, &kick, false, |_| panic!("refresh lost")).unwrap(), second);
    }

    #[test]
    fn rollback_preserves_files_changed_by_another_writer() {
        let scratch = Scratch::new("pack-rollback-conflict");
        let req = request(scratch.path("pack"));
        let batch = pack_publish::Batch::review(&req).unwrap();
        let first = req.folder.join(&req.files[0].file_name);
        let last = req.folder.join(&req.files[1].file_name);
        let error = batch
            .publish(
                &scratch.path("data"),
                &[vec![1], vec![2]],
                |_| Ok(()),
                || {
                    std::fs::write(&first, b"other editor").unwrap();
                    Err::<(), _>("preset failed".into())
                },
            )
            .unwrap_err();
        assert!(error.contains(&req.files[0].file_name));
        assert!(error.contains(&req.files[1].file_name) && error.contains("Missing") && error.contains("Conflicting"), "{error}");
        assert_eq!(std::fs::read(first).unwrap(), b"other editor");
        assert!(!last.exists());
    }

    #[test]
    fn pack_progress_cancel_stops_before_commit_and_expires_with_worker() {
        let mut app = Application::headless();
        let job = std::sync::Arc::new(PackProgress { count: 3, ..Default::default() });
        app.jobs.async_jobs.vst3_pack_preview.export = std::sync::Arc::downgrade(&job);
        assert_eq!(app.vst3_pack_progress(), Some(("Rendering 3 sounds…".into(), true)));
        job.check(3).unwrap();
        assert_eq!(app.vst3_pack_progress(), Some(("Writing WAV 2 of 3…".into(), true)));
        app.cancel_vst3_pack();
        assert!(job.check(4).is_err());
        assert!(!app.vst3_pack_progress().unwrap().1);
        drop(job);
        assert!(app.vst3_pack_progress().is_none());
    }

    #[test]
    fn cancelled_pack_rolls_back_first_middle_last_and_precommit() {
        for stop in 1..=4 {
            let scratch = Scratch::new("pack-cancel-stage");
            let mut req = request(scratch.path("pack"));
            req.replace = true;
            req.files.extend(plan_pack(&[pack_row("Ride", 51, Some(sound(SampleSet::Normal, Hitsound::Finish, 2)), 100)]));
            std::fs::create_dir(&req.folder).unwrap();
            let first = req.folder.join(&req.files[0].file_name);
            std::fs::write(&first, b"old").unwrap();
            let batch = pack_publish::Batch::review(&req).unwrap();
            let job = PackProgress::default();
            let result: Result<(), String> = batch.publish(
                &scratch.path("data"),
                &[vec![1], vec![2], vec![3]],
                |i| {
                    if i == stop {
                        job.cancel.cancel();
                    }
                    job.check(i)
                },
                || panic!("preset committed after cancellation"),
            );
            assert!(result.unwrap_err().contains("cancelled"));
            assert_eq!(std::fs::read(first).unwrap(), b"old");
            assert_eq!(std::fs::read_dir(&req.folder).unwrap().count(), 1);
        }
    }

    #[test]
    fn failed_wav_write_restores_the_batch_and_allows_retry() {
        for stop in 1..=3 {
            let scratch = Scratch::new("pack-write-failure");
            let mut req = request(scratch.path("pack"));
            req.replace = true;
            req.files.extend(plan_pack(&[pack_row("Ride", 51, Some(sound(SampleSet::Normal, Hitsound::Finish, 2)), 100)]));
            std::fs::create_dir(&req.folder).unwrap();
            let first = req.folder.join(&req.files[0].file_name);
            if stop > 1 {
                std::fs::write(&first, b"old").unwrap();
            }
            let blocked = req.folder.join(&req.files[stop - 1].file_name);
            let batch = pack_publish::Batch::review(&req).unwrap();
            let wavs = [vec![1], vec![2], vec![3]];
            let data = scratch.path("data");
            let result: Result<(), String> = batch.publish(
                &data,
                &wavs,
                |i| {
                    if i == stop {
                        std::fs::create_dir(&blocked).unwrap();
                    }
                    Ok(())
                },
                || panic!("preset committed after a failed write"),
            );
            assert!(result.unwrap_err().contains("Preset not saved"));
            assert!(blocked.is_dir());
            if stop > 1 {
                assert_eq!(std::fs::read(&first).unwrap(), b"old");
            }
            std::fs::remove_dir(&blocked).unwrap();
            assert_eq!(std::fs::read_dir(&req.folder).unwrap().count(), usize::from(stop > 1));
            batch.publish(&data, &wavs, |_| Ok(()), || Ok(())).unwrap();
            for (file, wav) in req.files.iter().zip(wavs) {
                assert_eq!(std::fs::read(req.folder.join(&file.file_name)).unwrap(), wav);
            }
        }
    }

    #[test]
    fn oversized_existing_pack_audio_is_refused_before_rendering() {
        let scratch = Scratch::new("pack-oversized");
        let mut req = request(scratch.path("pack"));
        req.replace = true;
        std::fs::create_dir(&req.folder).unwrap();
        let file = std::fs::File::create(req.folder.join(&req.files[0].file_name)).unwrap();
        file.set_len(96 * 1024 * 1024 + 1).unwrap();
        assert!(pack_publish::Batch::review(&req).is_err());
    }

    #[test]
    fn frozen_pack_rejects_changed_kit_instead_of_silently_rendering_again() {
        let mut dialog = PackPreviewJobState::default();
        let frozen = dialog.takes_for_request("A", Some("state"), [0; 128]).unwrap();
        dialog.preview_open = true;
        for (instance, state, choke) in [("A", Some("new"), [0; 128]), ("B", Some("state"), [0; 128]), ("A", Some("state"), [1; 128]), ("A", None, [0; 128])] {
            assert!(dialog.takes_for_request(instance, state, choke).is_err());
        }
        assert!(std::sync::Arc::ptr_eq(&frozen, &dialog.takes_for_request("A", Some("state"), [0; 128]).unwrap()));
        dialog.preview_open = false;
        assert!(!std::sync::Arc::ptr_eq(&frozen, &dialog.takes_for_request("A", Some("new"), [0; 128]).unwrap()));
    }

    #[test]
    fn take_cache_separates_kit_state_instance_and_choke() {
        let mut cache = pack_takes::Cache::default();
        let first = cache.for_kit("A", Some("state"), [0; 128]);
        assert!(std::sync::Arc::ptr_eq(&first, &cache.for_kit("A", Some("state"), [0; 128])));
        let choke = cache.for_kit("A", Some("state"), [1; 128]);
        let changed = cache.for_kit("A", Some("changed"), [1; 128]);
        let swapped = cache.for_kit("B", Some("changed"), [1; 128]);
        let missing = cache.for_kit("B", None, [1; 128]);
        for (old, new) in [(&first, &choke), (&choke, &changed), (&changed, &swapped), (&missing, &cache.for_kit("B", None, [1; 128]))] {
            assert!(!std::sync::Arc::ptr_eq(old, new));
        }
    }

    #[test]
    fn failed_pack_preset_restores_replacements_and_removes_only_new_wavs() {
        let scratch = Scratch::new("pack-preset-failure");
        let data = scratch.path("blocked");
        std::fs::create_dir(&data).unwrap();
        std::fs::write(data.join("drum-maps"), b"not a folder").unwrap();
        let mut req = request(scratch.path("pack"));
        req.replace = true;
        std::fs::create_dir(&req.folder).unwrap();
        let first = req.folder.join(&req.files[0].file_name);
        std::fs::write(&first, b"original").unwrap();
        let result = run_pack(&data, &req, |batches, _| Ok(batches.iter().map(|_| tone(4000, 0.5)).collect()));
        assert!(result.is_err());
        assert!(std::fs::read(first).unwrap() == b"original");
        assert!(!req.folder.join(&req.files[1].file_name).exists());
    }

    #[test]
    fn unchanged_review_replaces_only_the_planned_wavs() {
        let scratch = Scratch::new("pack-verified");
        let req = request(scratch.path("pack"));
        std::fs::create_dir(&req.folder).unwrap();
        let first = req.folder.join(&req.files[0].file_name);
        std::fs::write(&first, b"old").unwrap();
        assert!(PackReview::check(req.clone(), Some(&req.folder.join("map.osu"))).is_err());
        let review = PackReview::check(req.clone(), None).unwrap();
        let other = req.folder.join("unrelated.wav");
        std::fs::write(&other, b"other").unwrap();
        run_pack_job(&scratch.path("data"), &review.request, Some(review.batch), &PackProgress::default(), |batches, _| {
            Ok(batches.iter().map(|_| tone(4000, 0.5)).collect())
        })
        .unwrap();
        assert!(std::fs::read(first).unwrap().starts_with(b"RIFF"));
        assert_eq!(std::fs::read(other).unwrap(), b"other");
    }

    #[test]
    fn a_pack_gets_a_new_folder_in_the_library_that_goes_away_when_nothing_is_written() {
        let scratch = dawsu_test_support::Scratch::new("pack-library-folder");
        let library = scratch.path("library");
        std::fs::create_dir_all(library.join("Kit A")).unwrap();
        std::fs::write(library.join("Kit A").join("drum-hitnormal.wav"), b"mine").unwrap();
        let mut req = request(PathBuf::new());
        req.preset_name = "Kit: A".into();
        let made = library.join("Kit A (2)");

        let review = PackReview::check_in_library(req.clone(), &library, None).unwrap();
        assert!(made.is_dir() && review.existing().is_empty() && review.request().folder.ends_with("Kit A (2)"));
        drop(review);
        assert!(!made.exists(), "Back leaves no empty folder");

        let review = PackReview::check_in_library(req.clone(), &library, None).unwrap();
        run_pack_job(&scratch.path("data"), &review.request, Some(review.batch), &PackProgress::default(), |batches, _| {
            Ok(batches.iter().map(|_| tone(4_000, 0.5)).collect())
        })
        .unwrap();
        assert!(made.join("drum-hitnormal.wav").is_file());
        assert_eq!(std::fs::read(library.join("Kit A").join("drum-hitnormal.wav")).unwrap(), b"mine");
        assert!(PackReview::check_in_library(req, &library, Some(&library.join("map.osu"))).is_err(), "never inside the open mapset");
    }

    #[test]
    fn reviewed_pack_rejects_changes_before_rendering() {
        for change in ["edited", "removed", "created", "folder gone"] {
            let scratch = Scratch::new("pack-review");
            let req = request(scratch.path("pack"));
            std::fs::create_dir(&req.folder).unwrap();
            let first = req.folder.join(&req.files[0].file_name);
            let second = req.folder.join(&req.files[1].file_name);
            std::fs::write(&first, b"old").unwrap();
            let review = PackReview::check(req.clone(), None).unwrap();
            assert_eq!(review.existing(), [req.files[0].file_name.clone()]);
            match change {
                "edited" => std::fs::write(&first, b"new").unwrap(),
                "removed" => std::fs::remove_file(&first).unwrap(),
                "created" => std::fs::write(&second, b"new").unwrap(),
                _ => std::fs::rename(&req.folder, scratch.path("moved")).unwrap(),
            }
            let before = [std::fs::read(&first).ok(), std::fs::read(&second).ok()];
            let result =
                run_pack_job(&scratch.path("data"), &review.request, Some(review.batch), &PackProgress::default(), |_, _| panic!("rendered after {change}"));
            assert!(result.is_err());
            assert_eq!(before, [std::fs::read(&first).ok(), std::fs::read(&second).ok()]);
            assert_eq!(req.folder.exists(), change != "folder gone");
        }
    }

    #[test]
    fn pack_rechecks_external_changes_during_render() {
        let scratch = Scratch::new("pack-race");
        let mut req = request(scratch.path("pack"));
        req.replace = true;
        std::fs::create_dir(&req.folder).unwrap();
        let last = req.folder.join(&req.files.last().unwrap().file_name);
        std::fs::write(&last, b"earlier").unwrap();
        let result = run_pack(&scratch.path("data"), &req, |batches, _| {
            std::fs::write(&last, b"newer").unwrap();
            Ok(batches.iter().map(|_| tone(4000, 0.5)).collect())
        });
        assert!(result.is_err());
        assert!(std::fs::read(last).unwrap() == b"newer");
        assert!(!req.folder.join(&req.files[0].file_name).exists());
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
    fn plan_pack_with_edits_syncs_trim_across_layered_rows_and_run_pack_applies_layer_gain() {
        let scratch = Scratch::new("vst3-pack-layered-gain");
        let data_root = scratch.path("data");
        let folder = scratch.path("pack");
        let target = Some(sound(SampleSet::Drum, Hitsound::Normal, 1));
        let rows = vec![
            PackRow { name: "Kick R".into(), note: Some(36), channel: 9, target: target.clone(), velocity: 100, gain_db: -3.0, extra: false, piece: None },
            PackRow { name: "Kick L".into(), note: Some(35), channel: 9, target, velocity: 100, gain_db: -9.0206, extra: false, piece: None },
        ];
        let custom = SampleEditRecipe { trim_end_ms: Some(200.0), zero_cross_snap: false, ..Default::default() };
        let mut settings_map = BTreeMap::new();
        settings_map.insert("drum-hitnormal.wav".to_owned(), custom.clone());
        let files = plan_pack_with_edits(&rows, &settings_map);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].layers.len(), 2);
        assert_eq!(files[0].recipe, custom);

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
        let samples: Vec<i16> = wav_audio(&bytes).as_chunks::<2>().0.iter().map(|&c| i16::from_le_bytes(c)).collect();
        let peak_first = samples[..half].iter().map(|s| s.unsigned_abs()).max().unwrap() as f32;
        let peak_second = samples[half..].iter().map(|s| s.unsigned_abs()).max().unwrap() as f32;
        assert!(((peak_second / peak_first) - 0.5).abs() < 0.01, "layer 2 should be 6 dB below layer 1 ({peak_second} / {peak_first})");
        let want_first = db_to_linear(-4.0) * 32767.0;
        assert!((peak_first - want_first).abs() <= 5.0, "layer 1 peak {peak_first} vs {want_first}");

        // The preview renders the same raw layers.
        let preview = run_pack_preview_with(&files[0], |batches, _| {
            assert_eq!(batches.len(), 2);
            Ok(vec![l0, l1])
        })
        .unwrap();
        assert_eq!(preview.raw_layers.len(), 2);
    }
}

//! VST3 kit to hitsound pack: the user picks which osu! sample file each instrument of the loaded
//! Drum VST3 becomes. Instruments are rendered offline and layered when they share a file. Files are
//! capped at 10 s, normalized as chosen (per file, whole kit or off) and written as 16-bit WAV plus
//! a sample preset, so the kit works without the VST3. It never places hits (osu! RC).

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
use dawsu_hitsounding::drums::{DrumAudio, DrumFamily, DrumMap, DrumRow, DrumSoundTable, default_lanes_for_rows};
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
/// The velocity a row renders at unless the user picks another.
pub const DEFAULT_VELOCITY: u8 = 100;
/// How long each rendered note is held before its note-off.
const NOTE_MS: u64 = 100;

/// One instrument row of the kit in the pack dialog.
#[derive(Debug, Clone, PartialEq)]
pub struct PackRow {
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
    pack_rows_with(map, &DrumFamily::sound_table(choices))
}

/// [`pack_rows`] with the user's defaults for single rows too.
fn pack_rows_with(map: &DrumMap, table: &DrumSoundTable) -> Vec<PackRow> {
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
    let defaults = default_lanes_for_rows(map, &without, &taken, table);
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
        Some((map.name.clone(), pack_rows_with(map, &self.drum_sound_table())))
    }

    /// Renders the pack on the sample preset worker through the loaded Drum VST3; the outcome is
    /// [`Self::take_sample_preset_result`]. Export only the reviewed mapping, checking the same
    /// destinations before render and publication.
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
        // Without its settings the instrument would render its default kit.
        let state = self.plugins.vst3.get_plugin_state(&instance_id).map_err(|_| "Could not read the drum instrument settings.")?;
        let state_b64 = Some(state).filter(|s| !s.is_empty());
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
#[path = "../../../tests/crates/dawsu-application/unit/vst3_pack.rs"]
mod tests;

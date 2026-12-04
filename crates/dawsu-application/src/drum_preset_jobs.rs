//! Sample preset jobs (issue #129) on one worker channel: refresh the preset list, read and decode
//! a preset for Apply, and import a drum file. Each Apply carries a [`MapToken`]; its result is
//! refused when the open map changed meanwhile. Only `pending.add` disk I/O runs on the UI thread.

use crate::Application;
use crate::drum_sample_presets::{self, SamplePresetItem};
use crate::lane_edit::{StagedSample, sniff_audio_ext, stage_sample_bytes};
use dawsu_foundation::{CustomIndex, SampleIdentity};
use dawsu_hitsounding::drums::DrumMap;
use dawsu_hitsounding::rules::read_sample_file_name;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

const STALE: &str = "The map changed while the preset loaded. Apply again.";

/// The open map when a job was asked for: path, document generation and history version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MapToken {
    map: PathBuf,
    generation: u64,
    history_version: u64,
}

/// One drum row Apply may replace: its composer lane row, its name and its effective slot.
#[derive(Clone, Debug)]
pub(crate) struct ApplyTarget {
    pub lane_row: usize,
    pub name: String,
    pub slot: SampleIdentity,
}

/// A drum file read on the worker, waiting for `DrumView` to take it.
pub(crate) struct FinishedImport {
    pub expected_map: PathBuf,
    pub path: PathBuf,
    pub into_library: bool,
    pub result: Result<DrumMap, String>,
}

type StagedRows = Vec<(usize, String, StagedSample)>;

enum Done {
    Refresh(Vec<SamplePresetItem>),
    Apply(MapToken, Result<StagedRows, String>),
    Import(FinishedImport, Vec<SamplePresetItem>),
    /// A preset write (Save as, Delete): its status line, then the presets listed again.
    Write(Result<String, String>, Vec<SamplePresetItem>),
}

#[derive(Default)]
pub(crate) struct DrumPresetJobs {
    rx: Option<mpsc::Receiver<Done>>,
    presets: Vec<SamplePresetItem>,
    result: Option<Result<String, String>>,
    import: Option<FinishedImport>,
}

impl DrumPresetJobs {
    pub(crate) fn is_active(&self) -> bool {
        self.rx.is_some()
    }
}

/// A slot key (`Skin|drum-hitnormal`, `BeatmapFile|drum-hitnormal.wav`) as a comparable sample:
/// the part after `|`, read as an osu! sample name (`.wav` assumed when it has no ending), else
/// a file name compared case-insensitively.
pub(crate) fn slot_identity(key: &str) -> SampleIdentity {
    let tail = key.split_once('|').map_or(key, |(_, tail)| tail);
    read_sample_file_name(tail)
        .or_else(|| read_sample_file_name(&format!("{tail}.wav")))
        .unwrap_or_else(|| SampleIdentity::File(tail.to_lowercase()))
}

/// A lane as a comparable sample: a skin lane (index 0) is the same slot as its index-1 file.
pub(crate) fn lane_slot_identity(lane: &SampleIdentity) -> SampleIdentity {
    match lane {
        SampleIdentity::Standard { set, sound, index } if index.get() == 0 => {
            SampleIdentity::Standard { set: *set, sound: *sound, index: CustomIndex::new(1) }
        }
        SampleIdentity::Standard { .. } => lane.clone(),
        SampleIdentity::File(name) => SampleIdentity::File(name.to_lowercase()),
    }
}

/// Worker side of Apply: reads the preset and decodes every sample in it, refusing the whole
/// preset when one fails, then pairs each target with the sample for its slot.
fn stage_preset(data_root: &Path, id: &str, targets: Vec<ApplyTarget>) -> Result<StagedRows, String> {
    let preset = drum_sample_presets::read_preset(data_root, id)?;
    let mut staged = Vec::with_capacity(preset.audio.len());
    for audio in preset.audio {
        let slot = audio.slot.rsplit('|').next().unwrap_or(&audio.slot).to_owned();
        let ext = sniff_audio_ext(&audio.bytes)
            .ok_or_else(|| format!("The sample for {slot} is not a WAV, OGG, FLAC or MP3 file."))?;
        let sample = stage_sample_bytes(ext, audio.bytes)
            .map_err(|e| format!("The sample for {slot} could not be read: {e}"))?;
        if sample.clip.samples.is_empty() {
            return Err(format!("The sample for {slot} holds no audio."));
        }
        staged.push((slot_identity(&audio.slot), sample));
    }
    let rows: StagedRows = targets
        .into_iter()
        .filter_map(|t| {
            let (_, sample) = staged.iter().find(|(slot, _)| *slot == t.slot)?;
            Some((t.lane_row, t.name, sample.clone()))
        })
        .collect();
    if rows.is_empty() {
        return Err("This sample preset has no sample for the drum rows of this map.".into());
    }
    Ok(rows)
}

impl Application {
    fn map_token(&self) -> Option<MapToken> {
        let document = self.document.as_ref()?;
        Some(MapToken {
            map: document.path.clone(),
            generation: self.document_generation,
            history_version: document.composer.history.version(),
        })
    }

    fn spawn_preset_job(&mut self, job: impl FnOnce() -> Done + Send + 'static) -> Result<(), String> {
        let jobs = &mut self.async_jobs.drum_presets;
        if jobs.rx.is_some() {
            return Err("Wait for the current sample preset job to finish.".into());
        }
        let (send, recv) = mpsc::channel();
        jobs.rx = Some(recv);
        jobs.result = None;
        self.bump_view_revision();
        std::thread::spawn(move || {
            let _ = send.send(job());
        });
        Ok(())
    }

    /// The sample presets as last listed (by [`Self::refresh_sample_presets`] or an import).
    pub fn sample_presets(&self) -> &[SamplePresetItem] {
        &self.async_jobs.drum_presets.presets
    }

    pub fn sample_preset_job_running(&self) -> bool {
        self.async_jobs.drum_presets.is_active()
    }

    /// The status of the last finished Apply: the message shown, or why it was refused.
    pub fn take_sample_preset_result(&mut self) -> Option<Result<String, String>> {
        self.async_jobs.drum_presets.result.take()
    }

    /// Lists the sample presets on the worker.
    pub fn refresh_sample_presets(&mut self) -> Result<(), String> {
        let data_root = self.data_root.clone();
        self.spawn_preset_job(move || Done::Refresh(drum_sample_presets::list(&data_root)))
    }

    /// Reads and decodes preset `id` on the worker for the drum rows in `targets`; the result is
    /// applied in [`Self::poll_drum_preset_jobs`] when the map is still as it is now.
    pub(crate) fn request_apply_sample_preset(
        &mut self,
        expected_map: &Path,
        id: &str,
        targets: Vec<ApplyTarget>,
    ) -> Result<(), String> {
        if self.busy || self.is_stroke_open() {
            return Err("Finish the current operation before applying a sample preset.".into());
        }
        let token = self.map_token().ok_or("Open a difficulty first.")?;
        if token.map != expected_map {
            return Err(STALE.into());
        }
        if targets.is_empty() {
            return Err("Assign drum rows to lanes before applying a sample preset.".into());
        }
        let (data_root, id) = (self.data_root.clone(), id.to_owned());
        self.spawn_preset_job(move || Done::Apply(token, stage_preset(&data_root, &id, targets)))
    }

    /// Reads drum file `path` on the worker, keeping its samples as a preset; `DrumView` takes
    /// the map with [`Self::take_finished_drum_import`].
    pub(crate) fn request_drum_import(
        &mut self,
        expected_map: &Path,
        path: &Path,
        into_library: bool,
    ) -> Result<(), String> {
        let (data_root, expected_map, path) =
            (self.data_root.clone(), expected_map.to_path_buf(), path.to_path_buf());
        self.spawn_preset_job(move || {
            let result = drum_sample_presets::import_drum_file(&data_root, &path);
            let presets = drum_sample_presets::list(&data_root);
            Done::Import(FinishedImport { expected_map, path, into_library, result }, presets)
        })
    }

    /// Runs a preset write (`job`: Save as, Delete) on the worker, then lists the presets again;
    /// its status line is [`Self::take_sample_preset_result`].
    pub(crate) fn request_preset_write(
        &mut self,
        job: impl FnOnce(&Path) -> Result<String, String> + Send + 'static,
    ) -> Result<(), String> {
        let data_root = self.data_root.clone();
        self.spawn_preset_job(move || {
            let result = job(&data_root);
            Done::Write(result, drum_sample_presets::list(&data_root))
        })
    }

    pub(crate) fn take_finished_drum_import(&mut self) -> Option<FinishedImport> {
        self.async_jobs.drum_presets.import.take()
    }

    pub(crate) fn poll_drum_preset_jobs(&mut self) {
        let Some(rx) = self.async_jobs.drum_presets.rx.as_ref() else {
            return;
        };
        let done = match rx.try_recv() {
            Ok(done) => Ok(done),
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err("The sample preset job stopped unexpectedly."),
        };
        self.async_jobs.drum_presets.rx = None;
        match done {
            Ok(Done::Refresh(presets)) => self.async_jobs.drum_presets.presets = presets,
            Ok(Done::Apply(token, staged)) => {
                let result = staged.and_then(|rows| self.finish_apply(&token, rows));
                if let Err(e) = &result {
                    self.status = e.clone();
                }
                self.async_jobs.drum_presets.result = Some(result);
            }
            Ok(Done::Import(import, presets)) => {
                self.async_jobs.drum_presets.presets = presets;
                self.async_jobs.drum_presets.import = Some(import);
            }
            Ok(Done::Write(result, presets)) => {
                self.async_jobs.drum_presets.presets = presets;
                match &result {
                    Ok(status) | Err(status) => self.status = status.clone(),
                }
                self.async_jobs.drum_presets.result = Some(result);
            }
            Err(e) => self.async_jobs.drum_presets.result = Some(Err(e.into())),
        }
        self.bump_view_revision();
    }

    /// Replaces each staged row's lanes in one undo step. A row that fails is named and skipped.
    fn finish_apply(&mut self, token: &MapToken, rows: StagedRows) -> Result<String, String> {
        if self.map_token().as_ref() != Some(token) || self.busy || self.is_stroke_open() {
            return Err(STALE.into());
        }
        let total = rows.len();
        let active_lane = self.active_lane;
        let mut skipped = Vec::new();
        self.document.as_mut().expect("token matched an open map").composer.history.begin("Apply sample preset");
        for (lane_row, name, sample) in rows {
            if self.replace_lane_with_staged(lane_row, sample).is_err() {
                skipped.push(name);
            }
        }
        self.document.as_mut().expect("token matched an open map").composer.history.commit();
        self.active_lane = active_lane;
        self.sync_audio();
        let applied = total - skipped.len();
        self.status = if skipped.is_empty() {
            format!("Applied {applied} of {total} samples.")
        } else {
            format!("Applied {applied} of {total} samples. Skipped: {}.", skipped.join(", "))
        };
        Ok(self.status.clone())
    }
}

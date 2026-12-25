//! Sample preset jobs (issue #129) on one worker channel: refresh the preset list, read and decode
//! a preset for Apply, and import a drum file. Each Apply carries a [`MapToken`]; its result is
//! refused when the open map changed meanwhile. Only `pending.add` disk I/O runs on the UI thread.

use crate::Application;
use crate::drum_sample_presets::{self, SamplePresetItem};
use crate::drum_view::{DrumRowGroups, DrumView};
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
    /// The drum row groups of the running Apply, built from the drum view's rows when it was
    /// asked for: the app keeps none while the Drums view is off.
    apply_groups: Option<DrumRowGroups>,
}

impl DrumPresetJobs {
    pub(crate) fn is_active(&self) -> bool {
        self.rx.is_some()
    }
}

/// A slot key (`Skin|drum-hitnormal`, `BeatmapFile|drum-hitnormal.wav`) as a comparable sample:
/// the part after `|`, read as an osu! sample name (`.wav` assumed when it has no ending), else
/// a file name compared case-insensitively. Index 1 without a file (`Skin|drum-hitnormal1`) is the
/// slot of the file without a number.
pub(crate) fn slot_identity(key: &str) -> SampleIdentity {
    let tail = key.split_once('|').map_or(key, |(_, tail)| tail);
    read_sample_file_name(tail)
        .or_else(|| read_sample_file_name(&format!("{tail}.wav")))
        .or_else(|| read_sample_file_name(&format!("{}.wav", tail.strip_suffix('1')?)))
        .unwrap_or_else(|| SampleIdentity::File(tail.to_lowercase()))
}

/// A lane as a comparable sample: a skin lane (index 0) is the same slot as its index-1 file.
pub(crate) fn lane_slot_identity(lane: &SampleIdentity) -> SampleIdentity {
    match lane {
        SampleIdentity::Standard { set, sound, index } if index.get() == 0 => SampleIdentity::Standard { set: *set, sound: *sound, index: CustomIndex::new(1) },
        SampleIdentity::Standard { .. } => lane.clone(),
        SampleIdentity::File(name) => SampleIdentity::File(name.to_lowercase()),
    }
}

fn list_all_presets(data_root: &Path, media_folders: &[PathBuf]) -> Vec<SamplePresetItem> {
    let mut items = drum_sample_presets::list(data_root);
    items.extend(crate::hitsound_pack_presets::list_pack_presets(data_root, media_folders));
    items
}

/// Worker side of Apply: reads the preset (or Hitsound Pack folder) and decodes every sample in it,
/// refusing the whole preset when one fails, then pairs each target with the sample for its slot.
fn stage_preset(data_root: &Path, id: &str, targets: Vec<ApplyTarget>) -> Result<StagedRows, String> {
    let preset = if crate::hitsound_pack_presets::is_pack_preset_id(id) {
        crate::hitsound_pack_presets::read_pack_preset(id)?
    } else {
        drum_sample_presets::read_preset(data_root, id)?
    };
    let mut staged = Vec::with_capacity(preset.audio.len());
    for audio in preset.audio {
        let slot = audio.slot.rsplit('|').next().unwrap_or(&audio.slot).to_owned();
        let ext = sniff_audio_ext(&audio.bytes).ok_or_else(|| format!("The sample for {slot} is not a WAV, OGG, FLAC or MP3 file."))?;
        let sample = stage_sample_bytes(ext, audio.bytes).map_err(|e| format!("The sample for {slot} could not be read: {e}"))?;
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

impl DrumView {
    /// The drum row groups Apply replaces lanes by, from the shown drum rows whether or not the
    /// Drums view is on.
    pub(crate) fn apply_row_groups(&self, app: &Application) -> Option<DrumRowGroups> {
        self.rows_even_when_off(app)?.1.drum_rows.map(|rows| DrumRowGroups::from_rows(&rows))
    }

    /// Runs a preset action; an Apply that started keeps the drum row groups it replaces by.
    pub(crate) fn preset_action_with_groups(
        &mut self,
        app: &mut Application,
        expected_map: &Path,
        action: crate::drum_view_presets::PresetAction,
    ) -> Result<bool, String> {
        let apply = matches!(action, crate::drum_view_presets::PresetAction::Apply { .. });
        let edited = self.preset_action(app, expected_map, action)?;
        if apply {
            app.set_apply_row_groups(self.apply_row_groups(app));
        }
        Ok(edited)
    }
}

impl Application {
    /// Keeps `groups` for the Apply job just started; [`Self::finish_apply`] uses them when the
    /// app has no drum row groups of its own (the Drums view is off).
    pub(crate) fn set_apply_row_groups(&mut self, groups: Option<DrumRowGroups>) {
        let jobs = &mut self.jobs.async_jobs.drum_presets;
        jobs.apply_groups = if jobs.rx.is_some() { groups } else { None };
    }

    fn map_token(&self) -> Option<MapToken> {
        let document = self.doc_session.document.as_ref()?;
        Some(MapToken { map: document.path.clone(), generation: self.doc_session.document_generation, history_version: document.composer.history.version() })
    }

    fn spawn_preset_job(&mut self, job: impl FnOnce() -> Done + Send + 'static) -> Result<(), String> {
        let jobs = &mut self.jobs.async_jobs.drum_presets;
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
        &self.jobs.async_jobs.drum_presets.presets
    }

    /// A job that writes files runs (a bounce, a sound set save, a sample preset job, the Export
    /// after a Save). Closing the window waits for it; `is_busy` stays narrow so the editing buttons keep working.
    pub fn has_disk_write_in_flight(&self) -> bool {
        self.jobs.async_jobs.has_disk_write_in_flight() || self.exports_after_save()
    }

    pub fn sample_preset_job_running(&self) -> bool {
        self.jobs.async_jobs.drum_presets.is_active()
    }

    /// The status of the last finished Apply: the message shown, or why it was refused.
    pub fn take_sample_preset_result(&mut self) -> Option<Result<String, String>> {
        self.jobs.async_jobs.drum_presets.result.take()
    }

    /// Lists the sample presets and discovered Hitsound Packs on the worker.
    pub fn refresh_sample_presets(&mut self) -> Result<(), String> {
        let data_root = self.shell.data_root.clone();
        let media_folders: Vec<PathBuf> = self.shell.preferences.hitsound_library.iter().cloned().collect();
        self.spawn_preset_job(move || Done::Refresh(list_all_presets(&data_root, &media_folders)))
    }

    /// Reads and decodes preset `id` on the worker for the drum rows in `targets`; the result is
    /// applied in [`Self::poll_drum_preset_jobs`] when the map is still as it is now.
    pub(crate) fn request_apply_sample_preset(&mut self, expected_map: &Path, id: &str, targets: Vec<ApplyTarget>) -> Result<(), String> {
        if self.jobs.busy || self.is_stroke_open() {
            return Err("Finish the current operation before applying a sample preset.".into());
        }
        let token = self.map_token().ok_or("Open a difficulty first.")?;
        if token.map != expected_map {
            return Err(STALE.into());
        }
        if targets.is_empty() {
            return Err("Assign drum rows to lanes before applying a sample preset.".into());
        }
        let (data_root, id) = (self.shell.data_root.clone(), id.to_owned());
        self.spawn_preset_job(move || Done::Apply(token, stage_preset(&data_root, &id, targets)))
    }

    /// Reads drum file `path` on the worker, keeping its samples as a preset; `DrumView` takes
    /// the map with [`Self::take_finished_drum_import`].
    pub(crate) fn request_drum_import(&mut self, expected_map: &Path, path: &Path, into_library: bool) -> Result<(), String> {
        let (data_root, media_folders, expected_map, path) = (
            self.shell.data_root.clone(),
            self.shell.preferences.hitsound_library.iter().cloned().collect::<Vec<_>>(),
            expected_map.to_path_buf(),
            path.to_path_buf(),
        );
        self.spawn_preset_job(move || {
            let result = drum_sample_presets::import_drum_file(&data_root, &path);
            let presets = list_all_presets(&data_root, &media_folders);
            Done::Import(FinishedImport { expected_map, path, into_library, result }, presets)
        })
    }

    /// Runs a preset write (`job`: Save as, Delete) on the worker, then lists the presets again;
    /// its status line is [`Self::take_sample_preset_result`].
    pub(crate) fn request_preset_write(&mut self, job: impl FnOnce(&Path) -> Result<String, String> + Send + 'static) -> Result<(), String> {
        let data_root = self.shell.data_root.clone();
        let media_folders: Vec<PathBuf> = self.shell.preferences.hitsound_library.iter().cloned().collect();
        self.spawn_preset_job(move || {
            let result = job(&data_root);
            Done::Write(result, list_all_presets(&data_root, &media_folders))
        })
    }

    pub(crate) fn take_finished_drum_import(&mut self) -> Option<FinishedImport> {
        self.jobs.async_jobs.drum_presets.import.take()
    }

    pub(crate) fn poll_drum_preset_jobs(&mut self) {
        let Some(rx) = self.jobs.async_jobs.drum_presets.rx.as_ref() else {
            return;
        };
        let done = match rx.try_recv() {
            Ok(done) => Ok(done),
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err("The sample preset job stopped unexpectedly."),
        };
        self.jobs.async_jobs.drum_presets.rx = None;
        let apply_groups = self.jobs.async_jobs.drum_presets.apply_groups.take();
        match done {
            Ok(Done::Refresh(presets)) => self.jobs.async_jobs.drum_presets.presets = presets,
            Ok(Done::Apply(token, staged)) => {
                let result = staged.and_then(|rows| self.finish_apply(&token, rows, apply_groups));
                if let Err(e) = &result {
                    self.shell.status = e.clone();
                }
                self.jobs.async_jobs.drum_presets.result = Some(result);
            }
            Ok(Done::Import(import, presets)) => {
                self.jobs.async_jobs.drum_presets.presets = presets;
                self.jobs.async_jobs.drum_presets.import = Some(import);
            }
            Ok(Done::Write(result, presets)) => {
                self.jobs.async_jobs.drum_presets.presets = presets;
                match &result {
                    Ok(status) | Err(status) => self.shell.status = status.clone(),
                }
                self.jobs.async_jobs.drum_presets.result = Some(result);
            }
            Err(e) => self.jobs.async_jobs.drum_presets.result = Some(Err(e.into())),
        }
        self.bump_view_revision();
    }

    /// Replaces each staged row's lanes in one undo step: every lane merged into its drum row, by
    /// the app's drum row groups, else by `apply_groups` (the Drums view is off). A row that fails
    /// is named and skipped.
    fn finish_apply(&mut self, token: &MapToken, rows: StagedRows, apply_groups: Option<DrumRowGroups>) -> Result<String, String> {
        if self.map_token().as_ref() != Some(token) || self.jobs.busy || self.is_stroke_open() {
            return Err(STALE.into());
        }
        let groups = self.editor_view.drum_row_groups.clone().or(apply_groups);
        let total = rows.len();
        let active_lane = self.editor_view.active_lane;
        let mut skipped = Vec::new();
        self.doc_session.document.as_mut().expect("token matched an open map").composer.history.begin("Apply sample preset");
        for (lane_row, name, sample) in rows {
            if self.replace_lane_with_staged(lane_row, sample, groups.as_ref()).is_err() {
                skipped.push(name);
            }
        }
        self.doc_session.document.as_mut().expect("token matched an open map").composer.history.commit();
        self.editor_view.active_lane = active_lane;
        self.sync_audio();
        let applied = total - skipped.len();
        self.shell.status = if skipped.is_empty() {
            format!("Applied {applied} of {total} samples.")
        } else {
            format!("Applied {applied} of {total} samples. Skipped: {}.", skipped.join(", "))
        };
        Ok(self.shell.status.clone())
    }
}

#[cfg(test)]
mod tests {
    use crate::Application;
    use crate::drum_sample_presets::save_preset;
    use crate::drum_view::{DrumMapAction, DrumView};
    use crate::drum_view_presets::PresetAction;
    use dawsu_foundation::SampleIdentity;
    use dawsu_hitsounding::MomentId;
    use dawsu_hitsounding::drums::DrumAudio;
    use dawsu_test_support::Scratch;
    use std::fs;
    use std::time::{Duration, Instant};

    /// One normal hit with a clap, both on index-1 beatmap files.
    const MAP: &str = "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nArtist:Test\nTitle:Drums\nVersion:Hard\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1500,1,8,1:1:1:0:\n";

    /// A 16-bit mono WAV of `n` samples at `level`.
    fn wav(n: usize, level: i16) -> Vec<u8> {
        let data = (n * 2) as u32;
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&44_100u32.to_le_bytes());
        out.extend_from_slice(&88_200u32.to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data.to_le_bytes());
        for _ in 0..n {
            out.extend_from_slice(&level.to_le_bytes());
        }
        out
    }

    fn wait(app: &mut Application, done: impl Fn(&Application) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while !done(app) {
            app.poll();
            assert!(Instant::now() < deadline, "timed out");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn compact_drum_backing_skips_sibling_reservations_and_reuses_the_current_take() {
        use dawsu_foundation::{Hitsound, SampleSet};
        let scratch = Scratch::new("compact-apply");
        let dir = scratch.path("map");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Test - Drums (Me) [Hard].osu");
        fs::write(&path, MAP).unwrap();
        fs::write(dir.join("drum-hitnormal36.wav"), wav(128, 1200)).unwrap();
        fs::write(dir.join("sibling.osu"), MAP.replace("1:1:1:0:", "1:1:3:0:")).unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.request_open(path);
        wait(&mut app, |a| !a.jobs.busy);
        let target = |index| crate::drum_library::drum_osu_target(SampleSet::Drum, Hitsound::Normal, index);
        let staged = |level| crate::lane_edit::stage_sample_bytes("wav", wav(128, level)).unwrap();
        let row = app.document().unwrap().composer.lanes.iter().position(|l| *l == target(0)).unwrap();
        let first = app.replace_lane_with_staged(row, staged(2300), None).unwrap();
        assert_eq!(first, target(2));
        let current = app.document().unwrap().composer.lanes.iter().position(|l| *l == first).unwrap();
        assert_eq!(app.replace_lane_with_staged(current, staged(2300), None).unwrap(), first);
        assert_eq!(app.replace_lane_with_staged(current, staged(3200), None).unwrap(), target(4));
        assert_eq!(fs::read(dir.join("drum-hitnormal36.wav")).unwrap(), wav(128, 1200));
    }

    /// PR #249 review: Drum Map Setup applies from Hitsounds mode, where the app keeps no drum row
    /// groups. An alias row (two lanes on one sample) must still replace every merged lane.
    #[test]
    fn apply_from_hitsounds_mode_replaces_every_merged_lane_of_an_alias_row() {
        let scratch = Scratch::new("apply-preset-alias-drums-off");
        let folder = scratch.path("mapset");
        fs::create_dir_all(&folder).unwrap();
        // The normal and the clap play the one sample: they merge into one drum row.
        let shared = wav(64, 4321);
        fs::write(folder.join("normal-hitnormal.wav"), &shared).unwrap();
        fs::write(folder.join("normal-hitclap.wav"), &shared).unwrap();
        let path = folder.join("Test - Drums (Me) [Hard].osu");
        fs::write(&path, MAP).unwrap();
        let root = scratch.path("data");
        fs::create_dir_all(&root).unwrap();
        let mut app = Application::headless_with_projects(root);
        app.request_open(path);
        wait(&mut app, |a| !a.jobs.busy);
        assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
        let map = app.document().unwrap().path.clone();
        let mut drums = DrumView::for_editor();
        drums.sync_on_document_open(&mut app);
        drums.ensure_initialized(&mut app, &map).unwrap();
        drums.apply_action_and_sync(&mut app, &map, DrumMapAction::NewMap).unwrap();
        let assign = DrumMapAction::AssignRow { row_index: 0, lane_key: Some("BeatmapFile|normal-hitclap.wav".into()) };
        drums.apply_action_and_sync(&mut app, &map, assign).unwrap();
        // Back to Hitsounds mode, as Window > Drum Map leaves it.
        drums.toggle(&app, &map, false).unwrap();
        drums.sync_app(&mut app);
        assert!(app.editor_view.drum_row_groups.is_none(), "the Drums view is off");
        let rows = drums.rows_even_when_off(&app).unwrap().1.drum_rows.unwrap();
        assert!(rows.iter().any(|r| r.rows.len() > 1), "an alias row merges two lanes: {rows:?}");
        let before: Vec<SampleIdentity> = app.document().unwrap().composer.hitsounds().moment(MomentId(0)).hits().cloned().collect();
        assert_eq!(before.len(), 2, "{before:?}");

        let audio = DrumAudio { lane: "Skin|normal-hitclap".into(), slot: "Skin|normal-hitclap".into(), bytes: wav(32, 5000) };
        let id = save_preset(app.data_root(), "Kit", &[], vec![audio]).unwrap().0;
        drums.apply_action_and_sync(&mut app, &map, DrumMapAction::Preset(PresetAction::Apply { id })).unwrap();
        wait(&mut app, |a| !a.sample_preset_job_running());
        assert_eq!(app.take_sample_preset_result().expect("the job reports"), Ok("Applied 1 of 1 samples.".into()));
        let hits: Vec<SampleIdentity> = app.document().unwrap().composer.hitsounds().moment(MomentId(0)).hits().cloned().collect();
        assert_eq!(hits.len(), 1, "both merged lanes play the one new sample: {hits:?}");
        assert!(!hits.iter().any(|h| before.contains(h)), "no merged lane keeps the old sample: {hits:?}");
    }

    /// R-I129-FU1: Save with samples is refused while a preset job runs, and writes no file.
    #[test]
    fn save_with_samples_is_refused_while_a_preset_job_runs() {
        let scratch = Scratch::new("export-preset-while-busy");
        let folder = scratch.path("mapset");
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("Test - Drums (Me) [Hard].osu");
        fs::write(&path, MAP).unwrap();
        let root = scratch.path("data");
        fs::create_dir_all(&root).unwrap();
        let mut app = Application::headless_with_projects(root);
        app.request_open(path);
        wait(&mut app, |a| !a.jobs.busy);
        let map = app.document().unwrap().path.clone();
        let mut drums = DrumView::for_editor();
        drums.sync_on_document_open(&mut app);
        drums.ensure_initialized(&mut app, &map).unwrap();
        drums.apply_action_and_sync(&mut app, &map, DrumMapAction::NewMap).unwrap();
        let audio = DrumAudio { lane: "Skin|normal-hitclap".into(), slot: "Skin|normal-hitclap".into(), bytes: wav(32, 5000) };
        let id = save_preset(app.data_root(), "Kit", &[], vec![audio]).unwrap().0;

        app.refresh_sample_presets().unwrap();
        assert!(app.sample_preset_job_running());
        let out = scratch.path("kit.dawsudrum");
        let export = DrumMapAction::Preset(PresetAction::Export { id, path: out.clone() });
        let err = drums.apply_action_and_sync(&mut app, &map, export).unwrap_err();
        assert!(err.contains("Wait for the current sample preset job"), "{err}");
        wait(&mut app, |a| !a.sample_preset_job_running());
        assert!(!out.exists(), "a refused save writes no file");
    }
}

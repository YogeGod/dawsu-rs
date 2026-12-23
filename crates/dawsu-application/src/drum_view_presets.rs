//! Sample preset actions of the drum view (issue #129): list the presets, Apply one onto the
//! open map's drum rows, save the rows' custom samples as a preset, delete one, and import drum
//! files on the worker. The jobs live in `drum_preset_jobs`.

use crate::Application;
use crate::drum_preset_jobs::{ApplyTarget, lane_slot_identity, slot_identity};
pub use crate::drum_sample_presets::SamplePresetItem;
use crate::drum_sample_presets::{SaveSource, SourceFile};
use crate::drum_view::DrumView;
use dawsu_foundation::{SampleIdentity, Sound};
use dawsu_hitsounding::LaneSource;
use dawsu_hitsounding::drums::{DrumAudio, DrumMap};
use serde::Deserialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "preset", rename_all = "snake_case")]
pub enum PresetAction {
    /// Lists the sample presets on the worker ([`Application::sample_presets`]).
    Refresh,
    /// Replaces the samples of the drum rows whose slot the preset holds, in one undo step, once
    /// the worker has decoded the preset. The outcome is [`Application::take_sample_preset_result`].
    Apply { id: String },
    /// Saves the custom samples of the shown drum rows as a new preset named `name`, on the
    /// worker. Skin sounds and osu!'s default samples are skipped and named.
    SaveAs { name: String },
    /// Deletes preset `id` on the worker.
    Delete { id: String },
    /// Exports the active drum map to `path` as `.dawsudrum` with the samples of preset `id`, on
    /// the worker. Each sample goes to the lane of the exported row with its slot, one per lane.
    Export { id: String, path: PathBuf },
}

/// Gives each preset sample the lane of the first row in `rows` (lane key, effective slot) with
/// its slot whose lane holds no sample yet. Returns the samples kept and how many fit no row.
pub(crate) fn audio_for_rows(rows: &[(String, SampleIdentity)], audio: Vec<DrumAudio>) -> (Vec<DrumAudio>, usize) {
    let mut taken = HashSet::new();
    let mut kept = Vec::new();
    let mut unused = 0;
    for mut sample in audio {
        let slot = slot_identity(&sample.slot);
        match rows.iter().find(|(lane, row_slot)| *row_slot == slot && !taken.contains(lane)) {
            Some((lane, _)) => {
                taken.insert(lane.clone());
                sample.lane = lane.clone();
                kept.push(sample);
            }
            None => unused += 1,
        }
    }
    (kept, unused)
}

/// Worker side of Export: reads preset or Hitsound Pack `id`, puts its samples on `map`'s rows and writes `path`.
fn export_with_samples(data_root: &Path, mut map: DrumMap, rows: &[(String, SampleIdentity)], id: &str, path: &Path) -> Result<String, String> {
    // A preset over the `.dawsudrum` limits is refused by its reader ("… over 32 MB", "… over 96
    // MB", "at most 64 MB"): say so plainly.
    let preset = if crate::hitsound_pack_presets::is_pack_preset_id(id) {
        crate::hitsound_pack_presets::read_pack_preset(id)?
    } else {
        crate::drum_sample_presets::read_preset(data_root, id).map_err(|e| {
            if e.contains(" over ") || e.contains("at most") {
                "A sample in this preset is over 32 MB, or its samples are over 64 MB in all. Choose a smaller sample preset.".to_string()
            } else {
                e
            }
        })?
    };
    let (audio, unused) = audio_for_rows(rows, preset.audio);
    if audio.is_empty() {
        return Err("This sample preset has no sample for the drum rows of this map.".into());
    }
    let count = audio.len();
    map.audio = audio;
    crate::drum_library::export_map_to_path(&map, data_root, path)?;
    let mut status = format!("Saved drum map \"{}\" with {count} samples.", map.name);
    if unused > 0 {
        status.push_str(&format!(" {unused} samples fit no row and were left out."));
    }
    Ok(status)
}

/// One shown drum row with a lane, once per lane.
struct RowLane {
    lane_row: usize,
    name: String,
    /// The row's own slot key, when it has one.
    row_slot: Option<String>,
    /// The effective slot: the row's slot, or else its lane's logical slot.
    slot: SampleIdentity,
}

/// The slot key a preset stores a sample under: the row's own key, else `BeatmapFile|<name>`
/// for the slot. `None` for a slot no drum map key can name (a slider sound).
fn slot_key(row_slot: Option<&str>, slot: &SampleIdentity) -> Option<String> {
    if let Some(key) = row_slot {
        return Some(key.to_owned());
    }
    match slot {
        SampleIdentity::Standard { sound: Sound::Slider(_), .. } => None,
        SampleIdentity::Standard { .. } => Some(format!("BeatmapFile|{}.wav", crate::lane_name(slot))),
        SampleIdentity::File(name) => {
            let sound = dawsu_hitsounding::rules::read_sample_file_name(name);
            let slider = matches!(sound, Some(SampleIdentity::Standard { sound: Sound::Slider(_), .. }));
            (!slider && dawsu_osu_format::check_map_path(name).is_ok()).then(|| format!("BeatmapFile|{name}"))
        }
    }
}

impl DrumView {
    pub(crate) fn preset_action(&mut self, app: &mut Application, expected_map: &Path, action: PresetAction) -> Result<bool, String> {
        match action {
            PresetAction::Refresh => app.refresh_sample_presets()?,
            PresetAction::Apply { id } => {
                // Ensure osu! target lanes declared by the active drum map exist in the open map
                // when applying a preset/pack (e.g. on a fresh blank map using a pack drum map).
                self.ensure_preset_target_lanes(app, &id);
                let targets = self.apply_targets(app);
                app.request_apply_sample_preset(expected_map, &id, targets)?;
            }
            PresetAction::SaveAs { name } => {
                if app.document().map(|d| d.path.as_path()) != Some(expected_map) {
                    return Err("The difficulty changed. Try again.".into());
                }
                let (sources, skipped) = self.save_sources(app);
                if sources.is_empty() && skipped.is_empty() {
                    return Err("Assign drum rows to lanes before saving a sample preset.".into());
                }
                let defaults = app.shell.preferences.default_samples.clone();
                app.request_preset_write(move |root| crate::drum_sample_presets::save_kit_as_preset(root, &defaults, &name, sources, skipped))?;
            }
            PresetAction::Delete { id } => {
                if crate::hitsound_pack_presets::is_pack_preset_id(&id) {
                    return Err("Hitsound packs live in your Sample Library and cannot be deleted here.".into());
                }
                let name = app.sample_presets().iter().find(|p| p.id == id).map(|p| p.name.clone());
                let name = name.ok_or("This sample preset is gone. The list is refreshed.")?;
                app.request_preset_write(move |root| {
                    crate::drum_sample_presets::delete_preset(root, &id).map(|deleted| {
                        if deleted { format!("Deleted sample preset \"{name}\".") } else { format!("Sample preset \"{name}\" was already gone.") }
                    })
                })?;
            }
            PresetAction::Export { id, path } => {
                if app.document().map(|d| d.path.as_path()) != Some(expected_map) {
                    return Err("The difficulty changed. Try again.".into());
                }
                let (map, rows) = self.export_rows(app).ok_or("Open a drum map first.")?;
                app.request_preset_write(move |root| export_with_samples(root, map, &rows, &id, &path))?;
            }
        }
        Ok(false)
    }

    /// The active drum map with no samples, and each of its rows with a lane as (lane key,
    /// effective slot): the row's slot, else its session lane's logical slot, else its lane key.
    fn export_rows(&self, app: &Application) -> Option<(DrumMap, Vec<(String, SampleIdentity)>)> {
        let (map, view) = self.rows_even_when_off(app)?;
        let mut map = map.clone();
        map.audio.clear();
        let mut slots: Vec<Option<SampleIdentity>> = vec![None; map.rows.len()];
        if let (Some(document), Some(view_rows)) = (app.document(), view.drum_rows) {
            let model = document.composer.hitsounds();
            for snap in &view_rows {
                let (Some(index), Some(lane_row)) = (snap.drum_row_index, snap.row) else { continue };
                if let (Some(slot), Some(lane)) = (slots.get_mut(index), document.composer.lanes.get(lane_row)) {
                    *slot = Some(lane_slot_identity(model.lane_slot(lane).unwrap_or(lane)));
                }
            }
        }
        let rows = map
            .rows
            .iter()
            .zip(slots)
            .filter_map(|(row, lane_slot)| {
                let lane = row.lane.clone()?;
                let slot = row.slot.as_deref().map(slot_identity).or(lane_slot).unwrap_or_else(|| slot_identity(&lane));
                Some((lane, slot))
            })
            .collect();
        Some((map, rows))
    }

    /// The active drum map's name, for the file name Export suggests.
    pub fn active_map_name(&self, app: &Application) -> Option<String> {
        self.rows_even_when_off(app).map(|(map, _)| map.name.clone())
    }

    /// Each shown drum row with a lane, once per lane. Rows resolve through the drum view's own
    /// slot-aware row-to-lane lookup.
    fn row_lanes(&self, app: &Application) -> Vec<RowLane> {
        let Some(document) = app.document() else {
            return Vec::new();
        };
        let Some((map, Some(rows))) = self.rows_even_when_off(app).map(|(map, view)| (map, view.drum_rows)) else {
            return Vec::new();
        };
        let model = document.composer.hitsounds();
        let mut seen = HashSet::new();
        rows.iter()
            .filter_map(|snap| {
                let row = map.rows.get(snap.drum_row_index?)?;
                let lane_row = snap.row?;
                let lane = document.composer.lanes.get(lane_row)?;
                if !seen.insert(lane_row) {
                    return None;
                }
                let slot = row.slot.as_deref().map(slot_identity).unwrap_or_else(|| lane_slot_identity(model.lane_slot(lane).unwrap_or(lane)));
                Some(RowLane { lane_row, name: row.name.clone(), row_slot: row.slot.clone(), slot })
            })
            .collect()
    }

    fn apply_targets(&self, app: &Application) -> Vec<ApplyTarget> {
        self.row_lanes(app).into_iter().map(|r| ApplyTarget { lane_row: r.lane_row, name: r.name, slot: r.slot }).collect()
    }

    /// What Save as preset reads, one entry per lane and slot, and the rows it skips by name:
    /// skin sounds and slots no drum map key can name. Nothing is read here.
    fn save_sources(&self, app: &Application) -> (Vec<SaveSource>, Vec<String>) {
        let Some(document) = app.document() else {
            return (Vec::new(), Vec::new());
        };
        let Some(folder) = document.path.parent() else {
            return (Vec::new(), Vec::new());
        };
        let model = document.composer.hitsounds();
        let (mut sources, mut skipped, mut slots) = (Vec::new(), Vec::new(), HashSet::new());
        for row in self.row_lanes(app) {
            let identity = &document.composer.lanes[row.lane_row];
            let file = match model.lane(identity).map(|lane| &lane.source) {
                Some(LaneSource::File(name)) => match document.pending.get(name) {
                    Some(pending) => SourceFile::Pending(pending.path.clone()),
                    None => SourceFile::Mapset { folder: folder.to_path_buf(), name: name.clone() },
                },
                _ => {
                    skipped.push(row.name);
                    continue;
                }
            };
            let Some(key) = slot_key(row.row_slot.as_deref(), &row.slot) else {
                skipped.push(row.name);
                continue;
            };
            if slots.insert(row.slot) {
                sources.push(SaveSource { name: row.name, key, file });
            }
        }
        (sources, skipped)
    }

    /// Ensures every osu! slot row in the active drum map that the selected preset/pack supplies
    /// has a lane in the open difficulty so Apply can load samples even on a fresh blank map.
    fn ensure_preset_target_lanes(&self, app: &mut Application, id: &str) {
        let preset_slots: HashSet<SampleIdentity> =
            app.sample_presets().iter().find(|p| p.id == id).map(|p| p.slots.iter().map(|key| slot_identity(key)).collect()).unwrap_or_default();
        if preset_slots.is_empty() {
            return;
        }
        let existing: HashSet<SampleIdentity> = self.row_lanes(app).into_iter().map(|r| r.slot).collect();
        let missing: Vec<SampleIdentity> = self
            .rows_even_when_off(app)
            .map(|(map, _)| {
                map.rows
                    .iter()
                    .filter_map(|row| row.slot.as_deref().or(row.lane.as_deref()))
                    .map(slot_identity)
                    .filter(|slot| preset_slots.contains(slot) && !existing.contains(slot))
                    .filter(|slot| matches!(slot, SampleIdentity::Standard { sound: Sound::Hit(_), .. }))
                    .collect()
            })
            .unwrap_or_default();
        for target in missing {
            let _ = app.ensure_drum_target_lane(&target);
        }
    }

    /// The sample presets and Hitsound Packs that share at least one slot with the active drum
    /// map's rows (or shown drum lanes). Any pack whose name matches the active drum map is sorted first.
    pub fn fitting_sample_presets(&self, app: &Application) -> Vec<SamplePresetItem> {
        let mut slots: HashSet<SampleIdentity> = self.row_lanes(app).into_iter().map(|r| r.slot).collect();
        let active_name = self.rows_even_when_off(app).map(|(map, _)| {
            for row in &map.rows {
                if let Some(key) = row.slot.as_deref().or(row.lane.as_deref()) {
                    slots.insert(slot_identity(key));
                }
            }
            map.name.clone()
        });
        let mut out: Vec<SamplePresetItem> =
            app.sample_presets().iter().filter(|p| p.slots.iter().any(|key| slots.contains(&slot_identity(key)))).cloned().collect();
        if let Some(map_name) = active_name.as_deref() {
            out.sort_by(|a, b| {
                let a_match = crate::hitsound_pack_presets::pack_matches_drum_map_name(&a.name, map_name);
                let b_match = crate::hitsound_pack_presets::pack_matches_drum_map_name(&b.name, map_name);
                // Order: (1) name-matched Hitsound Pack first, (2) user's saved presets, (3) other packs.
                b_match
                    .cmp(&a_match)
                    .then_with(|| crate::hitsound_pack_presets::is_pack_preset_id(&a.id).cmp(&crate::hitsound_pack_presets::is_pack_preset_id(&b.id)))
                    .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
            });
        }
        out
    }

    /// Reads drum file `path` on the worker, keeping its samples as a sample preset;
    /// [`Self::finish_import`] takes it in. `into_library` imports as Drum Map Setup's Load does
    /// (into the library, active on this difficulty), else as the Drums panel's Import does.
    pub fn request_import(&self, app: &mut Application, expected_map: &Path, path: &Path, into_library: bool) -> Result<(), String> {
        if app.document().map(|d| d.path.as_path()) != Some(expected_map) {
            return Err("The difficulty changed while choosing a drum map.".into());
        }
        app.request_drum_import(expected_map, path, into_library)
    }

    /// Takes a finished worker import into this view; `None` while none is waiting.
    pub fn finish_import(&mut self, app: &mut Application) -> Option<Result<(), String>> {
        let done = app.take_finished_drum_import()?;
        Some(done.result.and_then(|preset| {
            if done.into_library {
                self.load_imported_into_library(app, &done.expected_map, &done.path, preset)
            } else {
                self.load_imported_and_sync(app, &done.expected_map, &done.path, preset)
            }
        }))
    }
}

#[cfg(test)]
impl DrumView {
    /// Imports drum file `path` on the worker and waits for it, as the UI does over frames.
    pub(crate) fn import_and_wait(&mut self, app: &mut Application, expected_map: &Path, path: &Path, into_library: bool) -> Result<(), String> {
        self.request_import(app, expected_map, path, into_library)?;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        loop {
            app.poll();
            if let Some(done) = self.finish_import(app) {
                return done;
            }
            assert!(std::time::Instant::now() < deadline, "the import timed out");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drum_sample_presets::save_preset;
    use crate::drum_view::{DrumMapAction, DrumRowGroups};
    use dawsu_foundation::SampleIdentity;
    use dawsu_foundation::digest::sha256_hex;
    use dawsu_foundation::{CustomIndex, Hitsound, SampleSet, Sound};
    use dawsu_hitsounding::MomentId;
    use dawsu_hitsounding::drums::DrumAudio;
    use dawsu_hitsounding::rules::read_sample_file_name;
    use dawsu_osu_format::list_folder;
    use dawsu_test_support::Scratch;
    use std::collections::HashMap;
    use std::fs;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    const HEAD: &str = "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nArtist:Test\nTitle:Drums\nVersion:Hard\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n";
    /// A drum kick (lane `drum-hitnormal`) and a normal hit with a clap.
    const HITS: &str = "256,192,1000,1,0,3:0:0:0:\n256,192,1500,1,8,1:1:0:0:\n";
    const SLIDER: &str = "100,100,2000,2,0,L|200:100,1,140\n";

    struct Fixture {
        _scratch: Scratch,
        folder: PathBuf,
        map: PathBuf,
        app: Application,
        drums: DrumView,
    }

    fn std_lane(set: SampleSet, sound: Hitsound) -> SampleIdentity {
        SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: CustomIndex::new(0) }
    }

    fn kick() -> SampleIdentity {
        std_lane(SampleSet::Drum, Hitsound::Normal)
    }

    fn clap() -> SampleIdentity {
        std_lane(SampleSet::Normal, Hitsound::Clap)
    }

    fn normal() -> SampleIdentity {
        std_lane(SampleSet::Normal, Hitsound::Normal)
    }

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

    fn audio(slot: &str, bytes: Vec<u8>) -> DrumAudio {
        DrumAudio { lane: slot.into(), slot: slot.into(), bytes }
    }

    fn data_root(name: &str) -> PathBuf {
        // `headless()` wipes `<pid>/` on its first call in the process: trigger it before seeding.
        drop(Application::headless());
        let root = std::env::temp_dir().join("dawsu-headless").join(std::process::id().to_string()).join(format!("apply-presets-{name}"));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        root
    }

    fn wait(app: &mut Application, done: impl Fn(&Application) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !done(app) {
            app.poll();
            assert!(Instant::now() < deadline, "timed out");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Opens a copied map with `objects` and activates a New Map kit (rows without slots).
    fn fixture(name: &str, objects: &str) -> Fixture {
        fixture_with(name, objects, &[])
    }

    /// As [`fixture`], with sample `files` in the mapset folder.
    fn fixture_with(name: &str, objects: &str, files: &[(&str, &[u8])]) -> Fixture {
        let scratch = Scratch::new(&format!("apply-preset-{name}"));
        let folder = scratch.path("mapset");
        fs::create_dir_all(&folder).unwrap();
        for (file, bytes) in files {
            fs::write(folder.join(file), bytes).unwrap();
        }
        let path = folder.join("Test - Drums (Me) [Hard].osu");
        fs::write(&path, format!("{HEAD}{objects}")).unwrap();
        let mut app = Application::headless_with_projects(data_root(name));
        app.request_open(path);
        wait(&mut app, |a| !a.jobs.busy);
        assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
        let map = app.document().unwrap().path.clone();
        let folder = map.parent().unwrap().to_path_buf();
        let mut drums = DrumView::for_editor();
        drums.sync_on_document_open(&mut app);
        drums.ensure_initialized(&mut app, &map).unwrap();
        drums.apply_action_and_sync(&mut app, &map, DrumMapAction::NewMap).unwrap();
        // New Map puts the Snare on the user's default (soft-hitclap, owner 2026-12-08); these
        // tests' clap is normal-hitclap, so the Snare row goes there as a mapper would put it.
        let snare = DrumMapAction::AssignRow { row_index: 1, lane_key: Some("Skin|normal-hitclap".into()) };
        drums.apply_action_and_sync(&mut app, &map, snare).unwrap();
        Fixture { _scratch: scratch, folder, map, app, drums }
    }

    impl Fixture {
        fn save(&self, audio: Vec<DrumAudio>) -> String {
            save_preset(self.app.data_root(), "Kit", &[], audio).unwrap().0
        }

        fn request(&mut self, id: &str) -> Result<(), String> {
            let action = DrumMapAction::Preset(PresetAction::Apply { id: id.into() });
            self.drums.apply_action_and_sync(&mut self.app, &self.map, action)
        }

        fn finish(&mut self) -> Result<String, String> {
            wait(&mut self.app, |a| !a.sample_preset_job_running());
            self.app.take_sample_preset_result().expect("the job reports")
        }

        fn apply(&mut self, id: &str) -> Result<String, String> {
            self.request(id)?;
            self.finish()
        }

        fn save_as(&mut self, name: &str) -> Result<String, String> {
            let action = DrumMapAction::Preset(PresetAction::SaveAs { name: name.into() });
            self.drums.apply_action_and_sync(&mut self.app, &self.map, action)?;
            self.finish()
        }

        fn assign(&mut self, row_index: usize, key: &str) {
            let action = DrumMapAction::AssignRow { row_index, lane_key: Some(key.into()) };
            self.drums.apply_action_and_sync(&mut self.app, &self.map, action).unwrap();
        }

        fn lane_row(&self, lane: &SampleIdentity) -> usize {
            self.app.document().unwrap().composer.lanes.iter().position(|l| l == lane).unwrap()
        }

        fn hits_at(&self, moment: usize) -> Vec<SampleIdentity> {
            let hits = self.app.document().unwrap().composer.hitsounds();
            hits.moment(MomentId(moment)).hits().cloned().collect()
        }

        /// The sha256 of the pending file behind `lane`.
        fn pending_sha(&self, lane: &SampleIdentity) -> Option<String> {
            let pending = &self.app.document().unwrap().pending;
            pending.files().find(|f| read_sample_file_name(&f.name).unwrap_or_else(|| SampleIdentity::File(f.name.clone())) == *lane).map(|f| f.sha256.clone())
        }

        #[allow(clippy::disallowed_methods)]
        fn files(&self) -> Vec<String> {
            list_folder(&self.folder).unwrap()
        }
    }

    #[test]
    fn slot_keys_compare_as_samples() {
        assert_eq!(slot_identity("Skin|drum-hitnormal"), slot_identity("BeatmapFile|drum-hitnormal.wav"));
        assert_eq!(slot_identity("Skin|drum-hitnormal"), lane_slot_identity(&kick()));
        assert_eq!(slot_identity("BeatmapFile|Kick.WAV"), lane_slot_identity(&SampleIdentity::File("kick.wav".into())));
        assert_ne!(slot_identity("Skin|drum-hitnormal2"), slot_identity("Skin|drum-hitnormal"));
        let action: DrumMapAction = serde_json::from_str(r#"{"kind":"preset","preset":"apply","id":"x"}"#).unwrap();
        assert!(matches!(action, DrumMapAction::Preset(PresetAction::Apply { id }) if id == "x"));
    }

    #[test]
    fn two_slots_are_replaced_in_one_undo_step_and_the_mapset_is_untouched() {
        let mut f = fixture("two-slots", HITS);
        let (kick_bytes, clap_bytes) = (wav(64, 9000), wav(64, -7000));
        // Saved from the New Map kit: its rows have no slot, so their lanes are the slots.
        let id = f.save(vec![audio("Skin|drum-hitnormal", kick_bytes.clone()), audio("Skin|normal-hitclap", clap_bytes.clone())]);
        // The active lane is a third lane, the clap's normal.
        let third = f.lane_row(&normal());
        f.app.editor_view.active_lane = third;
        let before_files = f.files();
        let before_hits = (f.hits_at(0), f.hits_at(1));
        let steps = f.app.document().unwrap().composer.history.position();

        let status = f.apply(&id).unwrap();
        assert_eq!(status, "Applied 2 of 2 samples.");
        assert_eq!(f.app.shell.status, status);
        assert_eq!(f.app.editor_view.active_lane, third, "the active lane stays");
        let new_kick = f.hits_at(0)[0].clone();
        assert_ne!(new_kick, kick());
        assert_eq!(f.pending_sha(&new_kick), Some(sha256_hex(&kick_bytes)));
        let new_clap = f.hits_at(1).into_iter().find(|l| *l != normal()).unwrap();
        assert_ne!(new_clap, clap());
        assert_eq!(f.pending_sha(&new_clap), Some(sha256_hex(&clap_bytes)));
        assert_eq!(f.app.document().unwrap().composer.history.position(), steps + 1, "one undo step");
        assert_eq!(f.files(), before_files, "nothing is written before Save");

        f.app.command("undo");
        assert_eq!((f.hits_at(0), f.hits_at(1)), before_hits, "one Undo restores both");
        // An unrelated edit, so the Save really writes the map (as in sound_sets.rs).
        f.app.doc_session.document.as_mut().unwrap().composer.add(1000.0, clap(), 100, 5.0);
        f.app.save();
        wait(&mut f.app, |a| !a.jobs.busy);
        assert!(f.app.shell.error.is_none(), "{:?}", f.app.shell.error);
        assert_eq!(f.files(), before_files, "Undo then Save writes no sample");
    }

    #[test]
    fn a_skin_row_matches_a_beatmap_file_slot_and_a_second_apply_replaces_again() {
        let mut f = fixture("second-apply", HITS);
        let first = f.save(vec![audio("BeatmapFile|drum-hitnormal.wav", wav(32, 4000))]);
        assert_eq!(f.apply(&first).unwrap(), "Applied 1 of 1 samples.");
        let after_first = f.hits_at(0)[0].clone();
        let second_bytes = wav(48, -3000);
        let second = f.save(vec![audio("BeatmapFile|drum-hitnormal.wav", second_bytes.clone())]);
        assert_eq!(f.apply(&second).unwrap(), "Applied 1 of 1 samples.");
        let after_second = f.hits_at(0)[0].clone();
        assert_ne!(after_second, after_first, "the second Apply finds the replaced row's lane");
        assert_eq!(f.pending_sha(&after_second), Some(sha256_hex(&second_bytes)));
    }

    #[test]
    fn an_alias_row_replaces_every_merged_lane() {
        let mut f = fixture("alias", HITS);
        let id = f.save(vec![audio("Skin|normal-hitclap", wav(32, 5000))]);
        f.request(&id).unwrap();
        // The Snare row merges the clap and the normal lane (as a shared sample would).
        let (clap_row, normal_row) = (f.lane_row(&clap()), f.lane_row(&normal()));
        f.app.editor_view.drum_row_groups = Some(DrumRowGroups {
            groups: vec![vec![clap_row, normal_row]],
            group_of_lane: HashMap::from([(clap_row, 0), (normal_row, 0)]),
            ..Default::default()
        });
        assert_eq!(f.finish().unwrap(), "Applied 1 of 1 samples.");
        let hits = f.hits_at(1);
        assert_eq!(hits.len(), 1, "both merged lanes play the one new sample: {hits:?}");
        assert!(!hits.contains(&clap()) && !hits.contains(&normal()));
    }

    #[test]
    fn a_folded_drum_gives_each_sound_its_own_preset_sample() {
        let mut f = fixture("folded-piece", HITS);
        let bytes = [wav(32, 5000), wav(48, -3000)];
        let id = f.save(vec![audio("Skin|normal-hitclap", bytes[0].clone()), audio("Skin|normal-hitnormal", bytes[1].clone())]);
        f.request(&id).unwrap();
        let (clap_row, normal_row) = (f.lane_row(&clap()), f.lane_row(&normal()));
        f.app.editor_view.drum_row_groups = Some(DrumRowGroups {
            groups: vec![vec![clap_row, normal_row]],
            group_of_lane: HashMap::from([(clap_row, 0), (normal_row, 0)]),
            sounds: HashMap::from([(clap_row, vec![clap_row]), (normal_row, vec![normal_row])]),
        });
        assert_eq!(f.finish().unwrap(), "Applied 2 of 2 samples.");
        let mut played: Vec<_> = f.hits_at(1).iter().map(|lane| f.pending_sha(lane)).collect();
        let mut wanted = bytes.map(|b| Some(sha256_hex(&b)));
        played.sort();
        wanted.sort();
        assert_eq!(played, wanted, "two hits, each with its own new file");
    }

    #[test]
    fn a_slider_row_is_skipped_and_named() {
        let mut f = fixture("slider", &format!("{HITS}{SLIDER}"));
        // A drum map key can never name a slider lane (the codec refuses it), but a row can merge
        // one: here the Snare row's clap shares its row with the slider's slide.
        let id = f.save(vec![audio("Skin|drum-hitnormal", wav(32, 1000)), audio("Skin|normal-hitclap", wav(32, 2000))]);
        let steps = f.app.document().unwrap().composer.history.position();
        f.request(&id).unwrap();
        let clap_row = f.lane_row(&clap());
        let slide_row = f
            .app
            .document()
            .unwrap()
            .composer
            .lanes
            .iter()
            .position(|l| matches!(l, SampleIdentity::Standard { sound: Sound::Slider(_), .. }))
            .expect("the slider has a slide lane");
        f.app.editor_view.drum_row_groups = Some(DrumRowGroups {
            groups: vec![vec![clap_row, slide_row]],
            group_of_lane: HashMap::from([(clap_row, 0), (slide_row, 0)]),
            ..Default::default()
        });
        assert_eq!(f.finish().unwrap(), "Applied 1 of 2 samples. Skipped: Acoustic Snare.");
        assert_ne!(f.hits_at(0)[0], kick());
        assert!(f.hits_at(1).contains(&clap()), "the skipped row keeps its sample");
        assert_eq!(f.app.document().unwrap().composer.history.position(), steps + 1, "still one undo step");
    }

    #[test]
    fn a_corrupt_sample_refuses_the_whole_preset_before_any_change() {
        let mut f = fixture("corrupt", HITS);
        let mut corrupt = b"RIFF\x24\0\0\0WAVEfmt ".to_vec();
        corrupt.extend_from_slice(&[0xAB; 40]);
        let id =
            f.save(vec![audio("Skin|drum-hitnormal", wav(32, 1000)), audio("Skin|normal-hitclap", corrupt), audio("Skin|normal-hitnormal", wav(32, 3000))]);
        let before = (f.hits_at(0), f.hits_at(1), f.files());
        let err = f.apply(&id).unwrap_err();
        assert!(err.contains("normal-hitclap"), "{err}");
        assert_eq!((f.hits_at(0), f.hits_at(1), f.files()), before);
        let document = f.app.document().unwrap();
        assert!(document.pending.is_empty(), "nothing pending");
        assert!(!document.composer.history.can_undo(), "no undo step");
    }

    #[test]
    fn a_stale_token_is_refused_with_nothing_pending() {
        let mut f = fixture("stale", HITS);
        let id = f.save(vec![audio("Skin|drum-hitnormal", wav(32, 1000))]);
        f.request(&id).unwrap();
        // The difficulty is opened again before the worker's result is taken.
        f.app.request_open(f.map.clone());
        wait(&mut f.app, |a| !a.jobs.busy);
        assert_eq!(f.finish().unwrap_err(), "The map changed while the preset loaded. Apply again.");
        let document = f.app.document().unwrap();
        assert!(document.pending.is_empty(), "nothing pending");
        assert!(!document.composer.history.can_undo(), "history unchanged");
        assert_eq!(f.hits_at(0), [kick()]);

        // Deterministic: one history edit between request and receipt, nothing busy.
        let mut f = fixture("stale-edit", HITS);
        let id = f.save(vec![audio("Skin|drum-hitnormal", wav(32, 1000))]);
        f.request(&id).unwrap();
        f.app.doc_session.document.as_mut().unwrap().composer.add(1000.0, clap(), 100, 5.0);
        let steps = f.app.document().unwrap().composer.history.position();
        assert_eq!(f.finish().unwrap_err(), "The map changed while the preset loaded. Apply again.");
        let document = f.app.document().unwrap();
        assert!(document.pending.is_empty());
        assert_eq!(document.composer.history.position(), steps);

        // Another difficulty of the mapset is opened before the result is taken.
        let mut f = fixture("stale-diff", HITS);
        let id = f.save(vec![audio("Skin|drum-hitnormal", wav(32, 1000))]);
        let other_text = format!("{HEAD}{HITS}").replace("Version:Hard", "Version:Normal");
        assert!(other_text.contains("Version:Normal"));
        let other = f.folder.join("Test - Drums (Me) [Normal].osu");
        fs::write(&other, other_text).unwrap();
        f.request(&id).unwrap();
        f.app.request_open(other);
        wait(&mut f.app, |a| !a.jobs.busy);
        assert_ne!(f.app.document().unwrap().path, f.map, "the other difficulty is open");
        assert_eq!(f.finish().unwrap_err(), "The map changed while the preset loaded. Apply again.");
        let document = f.app.document().unwrap();
        assert!(document.pending.is_empty(), "nothing pending on the other difficulty");
        assert!(!document.composer.history.can_undo(), "no undo step on the other difficulty");
    }

    #[test]
    fn a_running_preset_job_keeps_the_app_busy_so_the_window_cannot_close() {
        let mut f = fixture("close-guard", HITS);
        assert!(!f.app.is_busy());
        f.app.refresh_sample_presets().unwrap();
        // The window-close guard (apps/native/src/closing.rs) refuses while `is_busy()`.
        assert!(f.app.is_busy(), "a preset job in flight must block closing");
        wait(&mut f.app, |a| !a.sample_preset_job_running());
        assert!(!f.app.is_busy());
    }

    #[test]
    fn a_worker_import_keeps_the_samples_as_a_preset() {
        let mut f = fixture("import", HITS);
        let file = f._scratch.path("kit.dawsudrum");
        let kit = dawsu_hitsounding::drums::DrumMap {
            id: "d1000000-0000-4000-8000-000000000001".into(),
            name: "Imported".into(),
            rows: Vec::new(),
            audio: vec![audio("Skin|drum-hitnormal", wav(16, 100))],
        };
        fs::write(&file, dawsu_hitsounding::drums::write_dawsudrum(&kit).unwrap()).unwrap();
        f.drums.request_import(&mut f.app, &f.map, &file, true).unwrap();
        assert!(f.app.has_active_background_jobs());
        wait(&mut f.app, |a| !a.sample_preset_job_running());
        f.drums.finish_import(&mut f.app).unwrap().unwrap();
        assert_eq!(f.app.sample_presets().len(), 1);
        assert_eq!(f.app.sample_presets()[0].name, "Imported");
        f.drums.apply_action_and_sync(&mut f.app, &f.map, DrumMapAction::Preset(PresetAction::Refresh)).unwrap();
        wait(&mut f.app, |a| !a.sample_preset_job_running());
        assert_eq!(f.app.sample_presets().len(), 1);
    }

    /// Hits on the index-1 drum kick and normal clap, so the mapset's own files play.
    const FILE_HITS: &str = "256,192,1000,1,0,3:0:1:0:\n256,192,1500,1,8,1:1:1:0:\n";

    /// A short stereo Ogg Vorbis file.
    fn ogg() -> Vec<u8> {
        let samples: Vec<f32> = (0..8192).map(|i| ((i / 2) as f32 * 0.05).sin() * 0.5).collect();
        dawsu_export::encode_mix_ogg(&samples, 48_000).unwrap()
    }

    fn the_only_preset(f: &Fixture) -> dawsu_hitsounding::drums::DrumMap {
        let presets = crate::drum_sample_presets::list(f.app.data_root());
        assert_eq!(presets.len(), 1, "{presets:?}");
        crate::drum_sample_presets::read_preset(f.app.data_root(), &presets[0].id).unwrap()
    }

    #[test]
    fn slot_keys_read_back_as_their_slot() {
        let soft3 = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Whistle), index: CustomIndex::new(3) };
        for lane in [kick(), clap(), soft3] {
            let slot = lane_slot_identity(&lane);
            assert_eq!(slot_identity(&slot_key(None, &slot).unwrap()), slot, "{lane:?}");
        }
        let file = SampleIdentity::File("kick.ogg".into());
        assert_eq!(slot_identity(&slot_key(None, &file).unwrap()), file);
        let slide = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Slider(dawsu_foundation::SliderSound::Slide), index: CustomIndex::new(1) };
        assert_eq!(slot_key(None, &slide), None, "a slider sound has no drum map key");
        assert_eq!(slot_key(Some("Skin|drum-hitnormal"), &kick()).as_deref(), Some("Skin|drum-hitnormal"));
    }

    #[test]
    fn a_skin_only_kit_has_no_custom_samples_to_save() {
        let mut f = fixture("save-skin", HITS);
        assert_eq!(f.save_as("Mine").unwrap_err(), "No custom samples to save.");
        assert!(crate::drum_sample_presets::list(f.app.data_root()).is_empty());
    }

    #[test]
    fn a_numbered_default_layer_has_no_custom_samples_to_save() {
        let mut f = fixture("save-layer", HITS);
        f.app.editor_view.active_lane = f.lane_row(&kick());
        f.app.add_numbered_layer().unwrap();
        let layer = f.app.document().unwrap().composer.lanes[f.app.editor_view.active_lane].clone();
        assert!(matches!(layer, SampleIdentity::Standard { index, .. } if index.get() >= 1), "{layer:?}");
        f.assign(0, &format!("BeatmapFile|{}.wav", crate::lane_name(&layer)));
        assert_eq!(f.save_as("Mine").unwrap_err(), "No custom samples to save.");
        assert!(crate::drum_sample_presets::list(f.app.data_root()).is_empty());
    }

    #[test]
    fn an_alias_kit_saves_one_entry_per_lane_and_names_are_made_unique() {
        let kick_bytes = wav(64, 1234);
        let mut f = fixture_with("save-alias", FILE_HITS, &[("drum-hitnormal.wav", &kick_bytes)]);
        // Two rows on the one kick file: an alias.
        f.assign(0, "BeatmapFile|drum-hitnormal.wav");
        f.assign(1, "BeatmapFile|drum-hitnormal.wav");
        let status = f.save_as("Mine").unwrap();
        assert!(status.starts_with("Saved 1 sample as sample preset \"Mine\"."), "{status}");
        let preset = the_only_preset(&f);
        assert_eq!(preset.audio.len(), 1, "one entry per lane");
        assert_eq!(preset.audio[0].bytes, kick_bytes);
        assert_eq!(slot_identity(&preset.audio[0].slot), lane_slot_identity(&kick()));

        // The same samples again are not saved twice.
        let again = f.save_as("Other").unwrap();
        assert_eq!(again, "These samples are already saved as sample preset \"Mine\".");

        // Other samples saved through Save samples as preset… under a taken name get a unique name.
        fs::write(f.folder.join("drum-hitnormal.wav"), wav(64, -4321)).unwrap();
        let status = f.save_as("Mine").unwrap();
        assert!(status.starts_with("Saved 1 sample as sample preset \"Mine"), "{status}");
        assert!(!status.starts_with("Saved 1 sample as sample preset \"Mine\"."), "a unique name: {status}");
        let names: Vec<String> = crate::drum_sample_presets::list(f.app.data_root()).into_iter().map(|p| p.name).collect();
        assert_eq!(names.len(), 2);
        assert_ne!(names[0], names[1]);
        assert!(names.iter().all(|n| n.starts_with("Mine")), "{names:?}");
    }

    #[test]
    fn a_default_sample_in_the_mapset_is_skipped_and_named() {
        let default = fs::read(crate::default_sounds::path("drum-hitnormal.wav").unwrap()).unwrap();
        let clap_bytes = wav(64, -2222);
        let files: [(&str, &[u8]); 2] = [("drum-hitnormal.wav", &default), ("normal-hitclap.wav", &clap_bytes)];
        let mut f = fixture_with("save-default", FILE_HITS, &files);
        f.assign(0, "BeatmapFile|drum-hitnormal.wav");
        f.assign(1, "BeatmapFile|normal-hitclap.wav");
        let status = f.save_as("Mine").unwrap();
        assert!(status.contains("Skipped") && status.contains("Acoustic Bass Drum"), "{status}");
        let preset = the_only_preset(&f);
        assert_eq!(preset.audio.len(), 1);
        assert_eq!(preset.audio[0].bytes, clap_bytes);
    }

    #[test]
    fn wav_and_ogg_round_trip_byte_identical_through_apply_on_another_map() {
        let (kick_bytes, clap_bytes) = (wav(256, 3210), ogg());
        let files: [(&str, &[u8]); 2] = [("drum-hitnormal.wav", &kick_bytes), ("normal-hitclap.ogg", &clap_bytes)];
        let mut a = fixture_with("round-a", FILE_HITS, &files);
        a.assign(0, "BeatmapFile|drum-hitnormal.wav");
        a.assign(1, "BeatmapFile|normal-hitclap.ogg");
        a.save_as("Round trip").unwrap();
        let first = the_only_preset(&a);
        assert_eq!(first.audio.len(), 2);

        // A second copied map (skin sounds only) gets the preset, applies it, and saves its rows.
        let mut b = fixture("round-b", HITS);
        let id = crate::drum_sample_presets::list(a.app.data_root())[0].id.clone();
        let file = format!("drum-maps/sample-presets/{id}.dawsudrum");
        fs::create_dir_all(b.app.data_root().join("drum-maps/sample-presets")).unwrap();
        fs::copy(a.app.data_root().join(&file), b.app.data_root().join(&file)).unwrap();
        assert_eq!(b.apply(&id).unwrap(), "Applied 2 of 2 samples.");
        fs::remove_file(b.app.data_root().join(&file)).unwrap();
        b.save_as("Round trip").unwrap();
        let second = the_only_preset(&b);
        let sorted = |m: &dawsu_hitsounding::drums::DrumMap| {
            let mut audio: Vec<(String, Vec<u8>)> = m.audio.iter().map(|a| (format!("{:?}", slot_identity(&a.slot)), a.bytes.clone())).collect();
            audio.sort();
            audio
        };
        assert_eq!(sorted(&second), sorted(&first), "byte-identical samples per slot");
        assert!(second.audio.iter().any(|a| a.bytes == clap_bytes), "the Ogg file is kept as Ogg");
    }

    fn export(f: &mut Fixture, id: &str, path: &Path) -> Result<String, String> {
        let action = DrumMapAction::Preset(PresetAction::Export { id: id.into(), path: path.to_path_buf() });
        f.drums.apply_action_and_sync(&mut f.app, &f.map, action)?;
        f.finish()
    }

    #[test]
    fn export_with_samples_then_import_round_trips_rows_and_audio_byte_for_byte() {
        let mut a = fixture("export-a", HITS);
        let (kick_bytes, clap_bytes) = (wav(128, 4321), ogg());
        // Saved under other lanes: Export moves each sample to the exported row's lane.
        let id = save_preset(
            a.app.data_root(),
            "Kit",
            &[],
            vec![
                DrumAudio { lane: "Skin|soft-hitnormal".into(), slot: "BeatmapFile|drum-hitnormal.wav".into(), bytes: kick_bytes.clone() },
                DrumAudio { lane: "Skin|soft-hitclap".into(), slot: "Skin|normal-hitclap".into(), bytes: clap_bytes.clone() },
            ],
        )
        .unwrap()
        .0;
        let rows = a.drums.rows_even_when_off(&a.app).unwrap().0.rows.clone();
        let file = a._scratch.path("shared.dawsudrum");
        let status = export(&mut a, &id, &file).unwrap();
        assert!(status.starts_with("Saved drum map") && status.contains("with 2 samples."), "{status}");

        let (exported, audio) = crate::drum_library::parse_drum_file_with_audio(&file).unwrap();
        assert_eq!(exported.rows, rows, "the rows are exported as they are");
        assert_eq!(audio.len(), 2);
        for sample in &audio {
            let row = rows.iter().find(|r| r.lane.as_deref() == Some(sample.lane.as_str())).expect("a row's lane");
            assert_eq!(slot_identity(row.lane.as_deref().unwrap()), slot_identity(&sample.slot), "{sample:?}");
        }
        let lanes: HashSet<&str> = audio.iter().map(|s| s.lane.as_str()).collect();
        assert_eq!(lanes.len(), 2, "one sample per lane");

        // Another user's copied map imports it: the rows come back, the samples as a preset.
        let mut b = fixture("export-b", HITS);
        b.drums.import_and_wait(&mut b.app, &b.map.clone(), &file, true).unwrap();
        let imported = b.drums.rows_even_when_off(&b.app).unwrap().0.clone();
        assert_eq!(imported.rows, rows, "the rows round-trip");
        assert!(imported.audio.is_empty(), "the samples live in a preset, not in the session");
        let preset = the_only_preset(&b);
        let bytes = |m: &[DrumAudio]| {
            let mut out: Vec<(String, Vec<u8>)> = m.iter().map(|s| (format!("{:?}", slot_identity(&s.slot)), s.bytes.clone())).collect();
            out.sort();
            out
        };
        assert_eq!(bytes(&preset.audio), bytes(&audio), "the audio round-trips byte for byte");
        assert!(preset.audio.iter().any(|s| s.bytes == kick_bytes) && preset.audio.iter().any(|s| s.bytes == clap_bytes));
    }

    #[test]
    fn export_keeps_one_sample_per_lane_and_counts_the_rest() {
        let rows = vec![("Skin|drum-hitnormal".to_string(), slot_identity("Skin|drum-hitnormal"))];
        let (kept, unused) = audio_for_rows(
            &rows,
            vec![audio("BeatmapFile|drum-hitnormal.wav", wav(8, 1)), audio("Skin|drum-hitnormal", wav(8, 2)), audio("Skin|normal-hitclap", wav(8, 3))],
        );
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].lane, "Skin|drum-hitnormal");
        assert_eq!(kept[0].bytes, wav(8, 1));
        assert_eq!(unused, 2);
    }

    #[test]
    fn a_map_over_the_limits_gets_a_plain_message() {
        let f = fixture("export-limits", HITS);
        let file = f._scratch.path("big.dawsudrum");
        let mut map = f.drums.rows_even_when_off(&f.app).unwrap().0.clone();
        let lane = map.rows[0].lane.clone().unwrap();
        map.audio = vec![DrumAudio { lane: lane.clone(), slot: lane, bytes: vec![7; 32 * 1024 * 1024 + 1] }];
        let err = crate::drum_library::export_map_to_path(&map, f.app.data_root(), &file).unwrap_err();
        assert_eq!(err, "A sample is over 32 MB. Choose a sample preset with smaller samples.");
        map.audio = (0..3)
            .map(|i| DrumAudio { lane: map.rows[i].lane.clone().unwrap(), slot: map.rows[i].lane.clone().unwrap(), bytes: vec![7; 30 * 1024 * 1024] })
            .collect();
        let err = crate::drum_library::export_map_to_path(&map, f.app.data_root(), &file).unwrap_err();
        assert!(err.starts_with("The samples are over 64 MB"), "{err}");
        assert!(!file.exists(), "nothing is written");
    }

    #[test]
    fn export_with_a_preset_over_the_limits_gets_a_plain_message() {
        let mut f = fixture("export-preset-limits", HITS);
        let small = wav(8, 1);
        let id = f.save(vec![audio("Skin|drum-hitnormal", small.clone())]);
        // Swap in a sample over 32 MB on disk, as a hand-edited or foreign preset might hold.
        let preset = f.app.data_root().join(format!("drum-maps/sample-presets/{id}.dawsudrum"));
        let text = fs::read_to_string(&preset).unwrap();
        let encode = dawsu_hitsounding::drums::base64_encode;
        let big = text.replace(&encode(&small), &encode(&vec![7; 32 * 1024 * 1024 + 1]));
        assert_ne!(big, text);
        fs::write(&preset, big).unwrap();
        let file = f._scratch.path("big.dawsudrum");
        let err = export(&mut f, &id, &file).unwrap_err();
        assert!(err.starts_with("A sample in this preset is over 32 MB"), "{err}");
        assert_eq!(f.app.shell.status, err);
        assert!(!file.exists(), "nothing is written");
    }

    #[test]
    fn delete_removes_a_preset_on_the_worker() {
        let mut f = fixture("delete", HITS);
        let id = f.save(vec![audio("Skin|drum-hitnormal", wav(16, 5))]);
        f.drums.apply_action_and_sync(&mut f.app, &f.map, DrumMapAction::Preset(PresetAction::Refresh)).unwrap();
        wait(&mut f.app, |a| !a.sample_preset_job_running());
        assert_eq!(f.app.sample_presets().len(), 1);
        assert_eq!(f.drums.fitting_sample_presets(&f.app).len(), 1, "a kick preset fits the New Map kit");
        let action = DrumMapAction::Preset(PresetAction::Delete { id: id.clone() });
        f.drums.apply_action_and_sync(&mut f.app, &f.map, action).unwrap();
        assert_eq!(f.finish().unwrap(), "Deleted sample preset \"Kit\".");
        assert!(f.app.sample_presets().is_empty());
        let action = DrumMapAction::Preset(PresetAction::Delete { id });
        assert!(f.drums.apply_action_and_sync(&mut f.app, &f.map, action).is_err(), "a gone preset is refused");
    }
}

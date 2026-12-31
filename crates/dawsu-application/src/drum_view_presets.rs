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
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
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
    pub(crate) fn preset_action(&mut self, app: &mut Application, expected_map: &Path, action: PresetAction) -> Result<(), String> {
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
        Ok(())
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
        let mut done = None;
        crate::tests::poll_until(app, "the import", |app| {
            done = self.finish_import(app);
            done.is_some()
        });
        done.unwrap()
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/drum_view_presets.rs"]
mod tests;

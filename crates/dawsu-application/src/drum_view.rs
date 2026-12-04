use crate::drum_library::{
    self, DrumMapLibrary, apply_persisted_mutes, bind_preset_lanes, parse_builtin_id,
    read_and_bind_builtin,
};
pub use crate::drum_library::DrumMapListItem;
pub use crate::drum_view_snapshot::{
    AssignableLane, DecoratedDrumView, DrumRowGroups, DrumRowSnapshot, DrumSetupRow,
    DrumViewSnapshot,
};
use crate::drum_view_snapshot::ViewBuildContext;
use crate::presentation::{lane_header_rows, scene_lane_key};
use crate::{Application, Document, HsStarterMode};
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::{
    Lane,
    drums::{
        BUILTIN_DRUM_MAPS, DEFAULT_OSU_KIT_NAME, DrumMap, default_note, drum_map_from_kit,
        instrument_kit_by_name, kit_from_note_names, lane_for_key, lane_key, match_instrument_kit,
        read_dawsudrum, write_dawsudrum,
    },
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BuiltKitSummary {
    pub source: &'static str,
    pub kit_name: String,
    pub row_count: usize,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DrumMapAction {
    LoadBuiltin {
        name: String,
    },
    AssignRow {
        row_index: usize,
        lane_key: Option<String>,
    },
    SetMidiNote {
        row_index: usize,
        midi_note: Option<u8>,
    },
    AutoDetect,
    SetAutoDetect {
        on: bool,
    },
    SetHideUnassigned {
        on: bool,
    },
    MoveRow {
        from_index: usize,
        to_index: usize,
    },
    SelectMap {
        id: String,
    },
    NewMap,
    CopyActiveMap,
    RemoveMap {
        id: String,
    },
    AddRow,
    RemoveRow {
        row_index: usize,
    },
    RenameRow {
        row_index: usize,
        name: String,
    },
    SetInputNote {
        row_index: usize,
        note: Option<u8>,
    },
    SetMidiChannel {
        row_index: usize,
        channel: Option<u8>,
    },
    SetSnapDivisor {
        row_index: usize,
        divisor: Option<u32>,
    },
    ToggleRowMute {
        row_index: usize,
    },
    Preset(crate::drum_view_presets::PresetAction),
}

pub type SceneLaneKeys<'a> = (&'a [usize], &'a [(String, String)]);

struct Kit {
    preset: DrumMap,
    enabled: bool,
    auto_detected: bool,
}

pub struct DrumView {
    mapsets: HashMap<PathBuf, Kit>,
    /// Per-difficulty auto-activated kits (e.g. Path 2 `Default osu! kit`, VST3 kits), kept
    /// separate from mapset-wide user presets so they never bleed into sibling gameplay diffs.
    per_diff: HashMap<PathBuf, Kit>,
    library: DrumMapLibrary,
    last_generation: u64,
    last_history_version: u64,
    last_drum_vst_id: Option<String>,
    auto_detect: bool,
    hide_unassigned: bool,
    revision: u64,
}

impl Default for DrumView {
    fn default() -> Self {
        Self {
            mapsets: HashMap::new(),
            per_diff: HashMap::new(),
            library: DrumMapLibrary::default(),
            last_generation: 0,
            last_history_version: 0,
            last_drum_vst_id: None,
            auto_detect: true,
            hide_unassigned: false,
            revision: 0,
        }
    }
}

impl DrumView {
    /// Editor startup configuration: automatically detects kits from sounds and hides unassigned lanes.
    pub fn for_editor() -> Self {
        Self {
            mapsets: HashMap::new(),
            per_diff: HashMap::new(),
            library: DrumMapLibrary::default(),
            last_generation: 0,
            last_history_version: 0,
            last_drum_vst_id: None,
            auto_detect: true,
            hide_unassigned: true,
            revision: 0,
        }
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    fn bump_revision(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    fn kit_for(&self, document: &Document) -> Option<&Kit> {
        self.per_diff
            .get(&document.path)
            .or_else(|| document.path.parent().and_then(|folder| self.mapsets.get(folder)))
    }

    fn kit_for_mut(&mut self, expected_map: &Path, folder: &Path) -> Option<&mut Kit> {
        if self.per_diff.contains_key(expected_map) {
            self.per_diff.get_mut(expected_map)
        } else {
            self.mapsets.get_mut(folder)
        }
    }

    /// Syncs Drum VST3 routing and choke groups from the active kit onto `app`.
    pub fn sync_vst(&self, app: &mut Application) {
        app.set_drum_vst_routing(self.routed_midi_notes(app));
        app.set_drum_vst_choke_groups(self.choke_groups(app));
    }

    /// Syncs Drum VST3 routing, choke groups, and `Application::drum_row_groups` from the active kit.
    pub fn sync_app(&mut self, app: &mut Application) {
        self.sync_vst(app);
        let groups = if self.active_map(app).is_some() {
            self.build_view(app, true)
                .and_then(|view| view.drum_rows)
                .map(|rows| DrumRowGroups::from_rows(&rows))
        } else {
            None
        };
        app.set_drum_row_groups(groups);
        if let Some(doc) = app.document() {
            self.last_generation = app.document_generation();
            self.last_history_version = doc.composer.history.version();
            self.last_drum_vst_id = app.drum_vst_attached_id().map(str::to_owned);
        }
    }

    fn persist_per_diff(&self, app: &mut Application) {
        let Some(path) = app.document().map(|d| d.path.clone()) else {
            return;
        };
        if let Some(kit) = self.per_diff.get(&path)
            && let Ok(json) = write_dawsudrum(&kit.preset)
        {
            debug_assert!(kit.preset.audio.is_empty(), "samples belong in a sample preset, not the session file");
            app.set_saved_drum_map(Some(json), Some(kit.enabled));
        } else {
            app.set_saved_drum_map(None, None);
        }
    }

    fn promote_to_per_diff(&mut self, expected_map: &Path, folder: &Path) {
        if !self.per_diff.contains_key(expected_map)
            && let Some(kit) = self.mapsets.get(folder)
        {
            self.per_diff.insert(
                expected_map.to_path_buf(),
                Kit {
                    preset: kit.preset.clone(),
                    enabled: kit.enabled,
                    auto_detected: kit.auto_detected,
                },
            );
        }
    }

    fn persist_edit(&mut self, app: &mut Application, expected_map: &Path) {
        if let Some(folder) = expected_map.parent() {
            self.promote_to_per_diff(expected_map, folder);
        }
        self.persist_per_diff(app);
        if let Some(kit) = self.per_diff.get(expected_map)
            && self.library.contains_id(&kit.preset.id)
        {
            let _ = self.library.save_map(app.data_root(), &kit.preset);
        }
    }

    /// Ensures the active document has an initialized drum kit (e.g. when Drum Map Setup is opened
    /// from the menu while in Hitsounds mode) without forcing the timeline into Drums mode.
    pub fn ensure_initialized(
        &mut self,
        app: &mut Application,
        expected_map: &Path,
    ) -> Result<(), String> {
        self.library.ensure_loaded(app.data_root());
        let folder = current_mapset(app, expected_map)?.to_path_buf();
        if self.kit_for_mut(expected_map, &folder).is_some() {
            return Ok(());
        }
        let lanes = visible_lanes(app);
        let preset = read_and_bind_builtin(DEFAULT_OSU_KIT_NAME, &lanes)?;
        self.mapsets.insert(
            folder,
            Kit {
                preset,
                enabled: false,
                auto_detected: false,
            },
        );
        self.bump_revision();
        Ok(())
    }

    /// Auditions one drum map row: plays MIDI note on live Drum VST3 when enabled, otherwise
    /// auditions the row's assigned osu! hitsound lane sample.
    pub fn audition_row(&self, app: &Application, row_index: usize) {
        let Some(doc) = app.document() else { return };
        let Some(kit) = self.kit_for(doc) else { return };
        let Some(row) = kit.preset.rows.get(row_index) else { return };
        if let Some(vst) = app.drum_vst().filter(|v| v.is_enabled()) {
            let note = row
                .midi_note
                .or_else(|| default_note(&row.name))
                .unwrap_or(36)
                .min(127);
            vst.preview(note, 100);
            return;
        }
        let lanes = visible_lanes(app);
        if let Some(idx) = row.lane.as_deref().and_then(|k| lane_for_key(k, &lanes)) {
            app.audition(&lanes[idx].identity);
        }
    }

    /// Exports the active drum map atomically to `path` via `dawsu_foundation::safe_write`.
    pub fn export_active_to_path(&self, app: &Application, path: &Path) -> Result<(), String> {
        let doc = app.document().ok_or("Open a difficulty first.")?;
        let kit = self.kit_for(doc).ok_or("Open a drum map first.")?;
        drum_library::export_map_to_path(&kit.preset, app.data_root(), path)
    }

    /// Runs whenever the open document generation, edit history, or attached Drum VST3 changes:
    /// restores saved per-diff drum maps (re-ensuring any `vst-drum-*` virtual lanes),
    /// auto-activates Path 2's `Default osu! kit`, syncs Drum VST routing and merged row groups,
    /// and bumps [`DrumView::revision`].
    pub fn sync_on_document_open(&mut self, app: &mut Application) -> bool {
        self.library.ensure_loaded(app.data_root());
        let generation = app.document_generation();
        let history_version = app
            .document()
            .map_or(0, |doc| doc.composer.history.version());
        let attached_vst = app.drum_vst_attached_id().map(str::to_owned);
        if generation == 0 || app.document().is_none() {
            if app.drum_row_groups().is_some() {
                app.set_drum_row_groups(None);
            }
            self.last_drum_vst_id = None;
            return false;
        }
        if generation == self.last_generation {
            let mut changed = false;
            if attached_vst != self.last_drum_vst_id {
                self.last_drum_vst_id = attached_vst;
                self.sync_vst(app);
                changed = true;
            }
            if history_version != self.last_history_version {
                self.last_history_version = history_version;
                if self.active_map(app).is_some() {
                    self.sync_app(app);
                    changed = true;
                }
            }
            if changed {
                self.bump_revision();
            }
            return changed;
        }
        self.last_generation = generation;
        self.last_history_version = history_version;
        self.last_drum_vst_id = attached_vst;
        if let Some((path, starter_mode, has_mapset_preset)) = app.document().map(|doc| {
            (
                doc.path.clone(),
                doc.starter_mode,
                doc.path
                    .parent()
                    .is_some_and(|folder| self.mapsets.contains_key(folder)),
            )
        }) {
            if !self.per_diff.contains_key(&path)
                && let (Some(saved_json), saved_enabled) = app.saved_drum_map()
                && let Ok(mut preset) = read_dawsudrum(saved_json)
            {
                preset.audio = Vec::new();
                app.ensure_virtual_lanes_for_existing_rows(&preset);
                let lanes = visible_lanes(app);
                apply_persisted_mutes(app, &preset, &lanes);
                self.per_diff.insert(
                    path.clone(),
                    Kit {
                        preset,
                        enabled: saved_enabled.unwrap_or(true),
                        auto_detected: false,
                    },
                );
            } else if starter_mode == Some(HsStarterMode::Default12)
                && !self.per_diff.contains_key(&path)
                && !has_mapset_preset
                && let Some((_, text)) = BUILTIN_DRUM_MAPS
                    .iter()
                    .find(|(name, _)| *name == DEFAULT_OSU_KIT_NAME)
                && let Ok(mut preset) = read_dawsudrum(text)
            {
                preset.audio = Vec::new();
                self.per_diff.insert(
                    path,
                    Kit {
                        preset,
                        enabled: true,
                        auto_detected: false,
                    },
                );
            }
            self.sync_app(app);
            self.bump_revision();
            return true;
        }
        false
    }

    pub fn active_map(&self, app: &Application) -> Option<&DrumMap> {
        let document = app.document()?;
        let kit = self.kit_for(document)?;
        kit.enabled.then_some(&kit.preset)
    }

    pub(crate) fn load_imported(&mut self, app: &Application, expected_map: &Path, preset: DrumMap) -> Result<(), String> {
        let folder = current_mapset(app, expected_map)?.to_path_buf();
        self.per_diff.remove(expected_map);
        self.mapsets.insert(
            folder,
            Kit {
                preset,
                enabled: true,
                auto_detected: false,
            },
        );
        self.bump_revision();
        Ok(())
    }

    /// Takes an external `.dawsudrum`/`.drm`/`.nka` file read on the worker into the persistent
    /// user library, binds lanes, activates it on the current diff, and persists via `safe_write`.
    pub(crate) fn load_imported_into_library(
        &mut self,
        app: &mut Application,
        expected_map: &Path,
        path: &Path,
        mut preset: DrumMap,
    ) -> Result<(), String> {
        current_mapset(app, expected_map)?;
        let lanes = visible_lanes(app);
        bind_preset_lanes(&mut preset, &lanes);
        let saved = self.library.import_and_save(app.data_root(), preset)?;
        let mut active = saved;
        if matches!(
            path.extension()
                .and_then(|e| e.to_str())
                .map(str::to_ascii_lowercase)
                .as_deref(),
            Some("nka" | "drm")
        ) && app.document().is_some_and(|d| {
            d.starter_mode == Some(HsStarterMode::Vst3Kit) || lanes.is_empty()
        }) {
            app.ensure_vst_kit_lanes(&mut active, true);
        }
        apply_persisted_mutes(app, &active, &lanes);
        self.per_diff.insert(
            expected_map.to_path_buf(),
            Kit {
                preset: active,
                enabled: true,
                auto_detected: false,
            },
        );
        self.persist_per_diff(app);
        self.sync_app(app);
        self.bump_revision();
        Ok(())
    }

    /// Takes a drum file `path` read on the worker in as the mapset's drum map (Drums panel
    /// Import), making virtual VST3 kit lanes for a `.nka`/`.drm` file when the map needs them.
    pub(crate) fn load_imported_and_sync(
        &mut self,
        app: &mut Application,
        expected_map: &Path,
        path: &Path,
        preset: DrumMap,
    ) -> Result<(), String> {
        let should_create_virtual = matches!(
            path.extension()
                .and_then(|e| e.to_str())
                .map(str::to_ascii_lowercase)
                .as_deref(),
            Some("nka" | "drm")
        ) && app.document().is_some_and(|d| {
            d.starter_mode == Some(HsStarterMode::Vst3Kit) || visible_lanes(app).is_empty()
        });
        self.load_imported(app, expected_map, preset)?;
        if should_create_virtual {
            let folder = current_mapset(app, expected_map)?.to_path_buf();
            if let Some(mut kit) = self.mapsets.remove(&folder) {
                app.ensure_vst_kit_lanes(&mut kit.preset, true);
                self.per_diff.insert(expected_map.to_path_buf(), kit);
            }
        }
        self.persist_per_diff(app);
        self.sync_app(app);
        Ok(())
    }

    /// Builds and activates a full per-diff `DrumMap` from the loaded VST3 drum instrument:
    /// prefers live VST3 `NOTENAMES` (cached on background load, or refreshed on demand), falling
    /// back to bundled instrument presets (`GGD P5`, `GGD Matt Garstka`, `GGD Invasion`, `General MIDI`).
    pub fn build_from_instrument(
        &mut self,
        app: &mut Application,
        expected_map: &Path,
        plugin_name_override: Option<&str>,
        include_chokes: bool,
        create_virtual_lanes: Option<bool>,
        refresh_notes: bool,
    ) -> Result<BuiltKitSummary, String> {
        current_mapset(app, expected_map)?;
        let plugin_name = plugin_name_override
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| app.drum_vst_plugin_name())
            .unwrap_or("Drum VST3")
            .to_string();
        let note_names: Vec<(u8, String)> = if refresh_notes {
            app.drum_vst_note_names()
                .unwrap_or_else(|_| app.cached_drum_vst_note_names().to_vec())
        } else {
            app.cached_drum_vst_note_names().to_vec()
        };
        let mut seq = 0u64;
        let mut next_id = || {
            seq += 1;
            format!("d0000004-0000-4000-8000-{seq:012x}")
        };
        let (source, mut preset) = if !note_names.is_empty() {
            let map: BTreeMap<i32, String> = note_names
                .into_iter()
                .map(|(n, name)| (i32::from(n), name))
                .collect();
            let art = kit_from_note_names(&map);
            let kit = drum_map_from_kit(&plugin_name, &art, include_chokes, &mut next_id);
            if kit.rows.is_empty() {
                let (matched_name, fallback_art) = match_instrument_kit(&plugin_name);
                (
                    "preset",
                    drum_map_from_kit(matched_name, &fallback_art, include_chokes, &mut next_id),
                )
            } else {
                ("plugin_notes", kit)
            }
        } else {
            let (matched_name, art) = match_instrument_kit(&plugin_name);
            (
                "preset",
                drum_map_from_kit(matched_name, &art, include_chokes, &mut next_id),
            )
        };
        let should_create_lanes = create_virtual_lanes.unwrap_or_else(|| {
            app.document().is_some_and(|d| {
                d.starter_mode == Some(HsStarterMode::Vst3Kit) || visible_lanes(app).is_empty()
            })
        });
        if should_create_lanes {
            app.ensure_vst_kit_lanes(&mut preset, true);
        }
        let kit_name = preset.name.clone();
        let row_count = preset.rows.len();
        self.per_diff.insert(
            expected_map.to_path_buf(),
            Kit {
                preset,
                enabled: true,
                auto_detected: false,
            },
        );
        self.persist_per_diff(app);
        self.sync_app(app);
        self.bump_revision();
        Ok(BuiltKitSummary {
            source,
            kit_name,
            row_count,
        })
    }

    pub fn load_builtin(
        &mut self,
        app: &Application,
        expected_map: &Path,
        name: &str,
    ) -> Result<(), String> {
        let folder = current_mapset(app, expected_map)?.to_path_buf();
        let lanes = visible_lanes(app);
        let preset = read_and_bind_builtin(name, &lanes)?;
        self.per_diff.remove(expected_map);
        self.mapsets.insert(
            folder,
            Kit {
                preset,
                enabled: true,
                auto_detected: false,
            },
        );
        self.bump_revision();
        Ok(())
    }

    pub fn auto_detect_now(&mut self, app: &Application, expected_map: &Path) -> Result<(), String> {
        let folder = current_mapset(app, expected_map)?.to_path_buf();
        let lanes = visible_lanes(app);
        let hit_counts = app
            .document()
            .map(hit_counts_for)
            .unwrap_or_default();
        let preset = crate::drum_classify::auto_detect_drum_map_with_counts(
            &lanes,
            |id| app.lane_clip(id),
            &hit_counts,
        );
        self.per_diff.remove(expected_map);
        self.mapsets.insert(
            folder,
            Kit {
                preset,
                enabled: true,
                auto_detected: true,
            },
        );
        self.bump_revision();
        Ok(())
    }

    pub fn set_auto_detect(
        &mut self,
        app: &Application,
        expected_map: &Path,
        on: bool,
    ) -> Result<(), String> {
        let folder = current_mapset(app, expected_map)?.to_path_buf();
        self.auto_detect = on;
        if on {
            self.auto_detect_now(app, expected_map)?;
        } else if self.mapsets.get(&folder).is_some_and(|kit| kit.auto_detected) {
            self.load_builtin(app, expected_map, BUILTIN_DRUM_MAPS[0].0)?;
        } else {
            self.bump_revision();
        }
        Ok(())
    }

    pub fn set_hide_unassigned(
        &mut self,
        app: &Application,
        expected_map: &Path,
        on: bool,
    ) -> Result<(), String> {
        current_mapset(app, expected_map)?;
        self.hide_unassigned = on;
        self.bump_revision();
        Ok(())
    }

    pub fn move_row(
        &mut self,
        app: &Application,
        expected_map: &Path,
        from_index: usize,
        to_index: usize,
    ) -> Result<(), String> {
        let folder = current_mapset(app, expected_map)?.to_path_buf();
        let kit = self
            .kit_for_mut(expected_map, &folder)
            .ok_or("Open a drum map first.")?;
        let len = kit.preset.rows.len();
        if from_index >= len || to_index >= len {
            return Err("That drum row does not exist.".into());
        }
        if from_index != to_index {
            let row = kit.preset.rows.remove(from_index);
            kit.preset.rows.insert(to_index, row);
            self.bump_revision();
        }
        Ok(())
    }

    pub fn assign_row(
        &mut self,
        app: &Application,
        expected_map: &Path,
        row_index: usize,
        target_lane_key: Option<&str>,
    ) -> Result<(), String> {
        let folder = current_mapset(app, expected_map)?.to_path_buf();
        let document = app.document().ok_or("Open a difficulty first.")?;
        let model = document.composer.hitsounds();
        let resolved = match target_lane_key.map(str::trim).filter(|s| !s.is_empty()) {
            None => None,
            Some(key) => {
                if let Some(lane) = model
                    .lanes()
                    .iter()
                    .find(|lane| lane_key(lane) == key || scene_lane_key(&lane.identity) == key)
                {
                    Some(lane_key(lane))
                } else {
                    Some(key.to_owned())
                }
            }
        };
        let kit = self
            .kit_for_mut(expected_map, &folder)
            .ok_or("Open a drum map first.")?;
        let row = kit
            .preset
            .rows
            .get_mut(row_index)
            .ok_or("That drum row does not exist.")?;
        let previous = row.lane.clone();
        row.lane = resolved;
        if let Err(error) = kit.preset.validate() {
            kit.preset.rows[row_index].lane = previous;
            return Err(error.to_string());
        }
        self.bump_revision();
        Ok(())
    }

    pub fn set_midi_note(
        &mut self,
        app: &Application,
        expected_map: &Path,
        row_index: usize,
        midi_note: Option<u8>,
    ) -> Result<(), String> {
        let folder = current_mapset(app, expected_map)?.to_path_buf();
        let kit = self
            .kit_for_mut(expected_map, &folder)
            .ok_or("Open a drum map first.")?;
        let row = kit
            .preset
            .rows
            .get_mut(row_index)
            .ok_or("That drum row does not exist.")?;
        row.midi_note = midi_note.map(|n| n.min(127));
        self.bump_revision();
        Ok(())
    }

    pub fn set_row_choke_group(
        &mut self,
        app: &Application,
        expected_map: &Path,
        row_index: usize,
        choke_group: Option<u8>,
    ) -> Result<(), String> {
        let folder = current_mapset(app, expected_map)?.to_path_buf();
        let kit = self
            .kit_for_mut(expected_map, &folder)
            .ok_or("Open a drum map first.")?;
        let row = kit
            .preset
            .rows
            .get_mut(row_index)
            .ok_or("That drum row does not exist.")?;
        row.choke_group = choke_group.filter(|&g| g > 0);
        self.bump_revision();
        Ok(())
    }

    pub fn set_row_choke_group_and_sync(
        &mut self,
        app: &mut Application,
        expected_map: &Path,
        row_index: usize,
        choke_group: Option<u8>,
    ) -> Result<(), String> {
        let folder = current_mapset(app, expected_map)?.to_path_buf();
        let promoted_now = !self.per_diff.contains_key(expected_map);
        if promoted_now {
            self.promote_to_per_diff(expected_map, &folder);
        }
        if let Err(err) = self.set_row_choke_group(app, expected_map, row_index, choke_group) {
            if promoted_now {
                self.per_diff.remove(expected_map);
            }
            return Err(err);
        }
        self.persist_edit(app, expected_map);
        app.set_drum_vst_choke_groups(self.choke_groups(app));
        Ok(())
    }

    /// Collects `midi_note -> choke_group` from the active drum map's rows for live VST3 choking.
    pub fn choke_groups(&self, app: &Application) -> HashMap<u8, u8> {
        let mut groups = HashMap::new();
        let Some(document) = app.document() else {
            return groups;
        };
        let Some(kit) = self.kit_for(document) else {
            return groups;
        };
        for row in &kit.preset.rows {
            if let (Some(note), Some(gid)) = (row.midi_note, row.choke_group)
                && gid > 0
            {
                groups.insert(note.min(127), gid);
            }
        }
        groups
    }

    /// Computes the lane -> MIDI note routing table. With no drum map the skin's lanes play their
    /// General MIDI notes; with one, only the lanes its rows name do, and the rest keep their samples.
    pub fn routed_midi_notes(&self, app: &Application) -> HashMap<SampleIdentity, u8> {
        let mut notes = HashMap::new();
        let Some(document) = app.document() else {
            return notes;
        };
        let Some(kit) = self.kit_for(document) else {
            for lane in &document.composer.lanes {
                if let Some(note) = crate::drum_vst::default_skin_midi_note(lane) {
                    notes.insert(lane.clone(), note);
                }
            }
            return notes;
        };
        let lanes = visible_lanes(app);
        let model = document.composer.hitsounds();
        let hit_counts = hit_counts_for(document);
        let lane_refs: Vec<&Lane> = lanes.iter().collect();
        let (groups, group_of) = crate::sound_groups::group_lanes_by_sound(
            &lane_refs,
            &|id| app.lane_clip(id),
            &hit_counts,
            true,
        );
        let resolve_lane_idx = |key: &str| {
            lane_for_key(key, &lanes).or_else(|| {
                lanes.iter().position(|lane| {
                    model
                        .lane_slot(&lane.identity)
                        .and_then(|slot| model.lane(slot))
                        .is_some_and(|slot_lane| lane_key(slot_lane) == key)
                })
            })
        };
        let explicit_idxs: HashSet<usize> = kit
            .preset
            .rows
            .iter()
            .filter_map(|row| row.lane.as_deref().and_then(resolve_lane_idx))
            .collect();
        let mut seen = HashSet::new();
        for row in &kit.preset.rows {
            let Some(key) = row.lane.as_deref() else {
                continue;
            };
            let Some(idx) = resolve_lane_idx(key) else {
                continue;
            };
            if !seen.insert(idx) {
                continue;
            }
            let apply_note = |id: SampleIdentity, notes: &mut HashMap<SampleIdentity, u8>| {
                if let Some(midi_note) = row.midi_note {
                    notes.insert(id, midi_note.min(127));
                } else {
                    notes.remove(&id);
                }
            };
            apply_note(lanes[idx].identity.clone(), &mut notes);
            if let Some(g) = group_of[idx] {
                for &sibling_idx in &groups[g].member_indices {
                    if sibling_idx == idx || explicit_idxs.contains(&sibling_idx) {
                        continue;
                    }
                    if seen.insert(sibling_idx) {
                        apply_note(lanes[sibling_idx].identity.clone(), &mut notes);
                    }
                }
            }
        }
        notes
    }

    pub fn toggle(&mut self, app: &Application, expected_map: &Path, on: bool) -> Result<(), String> {
        let folder = current_mapset(app, expected_map)?.to_path_buf();
        if let Some(kit) = self.kit_for_mut(expected_map, &folder) {
            kit.enabled = on;
            self.bump_revision();
        } else if on {
            if self.auto_detect {
                self.auto_detect_now(app, expected_map)?;
            } else {
                let lanes = visible_lanes(app);
                let preset = read_and_bind_builtin(BUILTIN_DRUM_MAPS[0].0, &lanes)?;
                self.mapsets.insert(
                    folder,
                    Kit {
                        preset,
                        enabled: true,
                        auto_detected: false,
                    },
                );
                self.bump_revision();
            }
        }
        Ok(())
    }

    pub fn open_or_toggle_and_sync(
        &mut self,
        app: &mut Application,
        expected_map: &Path,
        preset: Option<&Path>,
        on: bool,
    ) -> Result<(), String> {
        match preset {
            // The file is read on the worker; `finish_import` takes it in.
            Some(path) => return self.request_import(app, expected_map, path, false),
            None => {
                self.toggle(app, expected_map, on)?;
                self.persist_per_diff(app);
            }
        }
        self.sync_app(app);
        Ok(())
    }

    fn toggle_row_mute(
        &mut self,
        app: &mut Application,
        expected_map: &Path,
        row_index: usize,
    ) -> Result<(), String> {
        let folder = current_mapset(app, expected_map)?.to_path_buf();
        let lanes = visible_lanes(app);
        let member_ids: Vec<SampleIdentity> = {
            let kit = self
                .kit_for_mut(expected_map, &folder)
                .ok_or("Open a drum map first.")?;
            if row_index >= kit.preset.rows.len() {
                return Err("That drum row does not exist.".into());
            }
            let members_by_row = drum_library::row_member_lane_indices(app, &kit.preset, &lanes);
            members_by_row[row_index]
                .iter()
                .map(|&idx| lanes[idx].identity.clone())
                .collect()
        };
        let kit = self
            .kit_for_mut(expected_map, &folder)
            .ok_or("Open a drum map first.")?;
        let row = kit
            .preset
            .rows
            .get_mut(row_index)
            .ok_or("That drum row does not exist.")?;
        let currently_muted = if member_ids.is_empty() {
            row.muted
        } else {
            member_ids.iter().all(|id| app.is_muted(id))
        };
        let next = !currently_muted;
        row.muted = next;
        for id in &member_ids {
            app.set_lane_muted(id, next);
        }
        self.bump_revision();
        Ok(())
    }

    pub fn apply_action_and_sync(
        &mut self,
        app: &mut Application,
        expected_map: &Path,
        action: DrumMapAction,
    ) -> Result<(), String> {
        self.library.ensure_loaded(app.data_root());
        let is_row_edit = matches!(
            action,
            DrumMapAction::AssignRow { .. }
                | DrumMapAction::SetMidiNote { .. }
                | DrumMapAction::MoveRow { .. }
                | DrumMapAction::AddRow
                | DrumMapAction::RemoveRow { .. }
                | DrumMapAction::RenameRow { .. }
                | DrumMapAction::SetInputNote { .. }
                | DrumMapAction::SetMidiChannel { .. }
                | DrumMapAction::SetSnapDivisor { .. }
                | DrumMapAction::ToggleRowMute { .. }
        );
        let promoted_now = if is_row_edit && !self.per_diff.contains_key(expected_map) {
            if let Ok(folder) = current_mapset(app, expected_map).map(Path::to_path_buf) {
                self.promote_to_per_diff(expected_map, &folder);
                self.per_diff.contains_key(expected_map)
            } else {
                false
            }
        } else {
            false
        };
        let outcome: Result<bool, String> = (|| match action {
            DrumMapAction::LoadBuiltin { name } => {
                if let Some(art) = instrument_kit_by_name(&name) {
                    current_mapset(app, expected_map)?;
                    let mut seq = 0u64;
                    let mut next_id = || {
                        seq += 1;
                        format!("d0000005-0000-4000-8000-{seq:012x}")
                    };
                    let mut preset = drum_map_from_kit(&name, &art, false, &mut next_id);
                    app.ensure_vst_kit_lanes(&mut preset, true);
                    self.per_diff.insert(
                        expected_map.to_path_buf(),
                        Kit {
                            preset,
                            enabled: true,
                            auto_detected: false,
                        },
                    );
                    self.bump_revision();
                } else {
                    self.load_builtin(app, expected_map, &name)?;
                }
                Ok(false)
            }
            DrumMapAction::SelectMap { id } => {
                if let Some(builtin_name) = parse_builtin_id(&id) {
                    self.apply_action_and_sync(
                        app,
                        expected_map,
                        DrumMapAction::LoadBuiltin {
                            name: builtin_name.to_string(),
                        },
                    )?;
                    return Ok(false);
                }
                current_mapset(app, expected_map)?;
                let mut preset = self
                    .library
                    .get(&id)
                    .cloned()
                    .ok_or("That drum map is no longer in the library.")?;
                let lanes = visible_lanes(app);
                bind_preset_lanes(&mut preset, &lanes);
                apply_persisted_mutes(app, &preset, &lanes);
                let enabled = self
                    .kit_for(app.document().ok_or("Open a difficulty first.")?)
                    .is_none_or(|k| k.enabled);
                self.per_diff.insert(
                    expected_map.to_path_buf(),
                    Kit {
                        preset,
                        enabled,
                        auto_detected: false,
                    },
                );
                self.bump_revision();
                Ok(false)
            }
            DrumMapAction::NewMap => {
                current_mapset(app, expected_map)?;
                let mut preset = self.library.create_new(app.data_root())?;
                let lanes = visible_lanes(app);
                bind_preset_lanes(&mut preset, &lanes);
                self.per_diff.insert(
                    expected_map.to_path_buf(),
                    Kit {
                        preset,
                        enabled: true,
                        auto_detected: false,
                    },
                );
                self.bump_revision();
                Ok(false)
            }
            DrumMapAction::CopyActiveMap => {
                let folder = current_mapset(app, expected_map)?.to_path_buf();
                let source = self
                    .kit_for_mut(expected_map, &folder)
                    .ok_or("Open a drum map first.")?
                    .preset
                    .clone();
                let mut preset = self.library.duplicate(app.data_root(), &source)?;
                let lanes = visible_lanes(app);
                bind_preset_lanes(&mut preset, &lanes);
                self.per_diff.insert(
                    expected_map.to_path_buf(),
                    Kit {
                        preset,
                        enabled: true,
                        auto_detected: false,
                    },
                );
                self.bump_revision();
                Ok(false)
            }
            DrumMapAction::RemoveMap { id } => {
                let folder = current_mapset(app, expected_map)?.to_path_buf();
                let was_active = self
                    .kit_for_mut(expected_map, &folder)
                    .is_some_and(|k| k.preset.id == id);
                self.library.remove(app.data_root(), &id)?;
                if was_active {
                    if let Some(next_id) = self.library.first_id().map(str::to_owned) {
                        self.apply_action_and_sync(
                            app,
                            expected_map,
                            DrumMapAction::SelectMap { id: next_id },
                        )?;
                        return Ok(false);
                    }
                    self.load_builtin(app, expected_map, DEFAULT_OSU_KIT_NAME)?;
                } else {
                    self.bump_revision();
                }
                Ok(false)
            }
            DrumMapAction::AssignRow { row_index, lane_key } => {
                self.assign_row(app, expected_map, row_index, lane_key.as_deref())?;
                Ok(true)
            }
            DrumMapAction::SetMidiNote {
                row_index,
                midi_note,
            } => {
                self.set_midi_note(app, expected_map, row_index, midi_note)?;
                Ok(true)
            }
            DrumMapAction::AutoDetect => {
                self.auto_detect_now(app, expected_map)?;
                Ok(false)
            }
            DrumMapAction::SetAutoDetect { on } => {
                self.set_auto_detect(app, expected_map, on)?;
                Ok(false)
            }
            DrumMapAction::SetHideUnassigned { on } => {
                self.set_hide_unassigned(app, expected_map, on)?;
                Ok(false)
            }
            DrumMapAction::MoveRow {
                from_index,
                to_index,
            } => {
                self.move_row(app, expected_map, from_index, to_index)?;
                Ok(true)
            }
            DrumMapAction::AddRow => {
                current_mapset(app, expected_map)?;
                let kit = self.per_diff.get_mut(expected_map).ok_or("Open a drum map first.")?;
                drum_library::add_row(&mut kit.preset, &mut self.library)?;
                self.bump_revision();
                Ok(true)
            }
            DrumMapAction::RemoveRow { .. }
            | DrumMapAction::RenameRow { .. }
            | DrumMapAction::SetInputNote { .. }
            | DrumMapAction::SetMidiChannel { .. }
            | DrumMapAction::SetSnapDivisor { .. } => {
                let folder = current_mapset(app, expected_map)?.to_path_buf();
                let kit = self.kit_for_mut(expected_map, &folder).ok_or("Open a drum map first.")?;
                match action {
                    DrumMapAction::RemoveRow { row_index } => drum_library::remove_row(&mut kit.preset, row_index)?,
                    DrumMapAction::RenameRow { row_index, name } => drum_library::rename_row(&mut kit.preset, row_index, &name)?,
                    DrumMapAction::SetInputNote { row_index, note } => drum_library::set_input_note(&mut kit.preset, row_index, note)?,
                    DrumMapAction::SetMidiChannel { row_index, channel } => drum_library::set_midi_channel(&mut kit.preset, row_index, channel)?,
                    DrumMapAction::SetSnapDivisor { row_index, divisor } => drum_library::set_snap_divisor(&mut kit.preset, row_index, divisor)?,
                    _ => unreachable!(),
                }
                self.bump_revision();
                Ok(true)
            }
            DrumMapAction::ToggleRowMute { row_index } => {
                self.toggle_row_mute(app, expected_map, row_index)?;
                Ok(true)
            }
            DrumMapAction::Preset(action) => {
                let apply = matches!(action, crate::drum_view_presets::PresetAction::Apply { .. });
                let edited = self.preset_action(app, expected_map, action)?;
                if apply {
                    app.set_apply_row_groups(self.apply_row_groups(app));
                }
                Ok(edited)
            }
        })();
        let edited = match outcome {
            Ok(edited) => edited,
            Err(err) => {
                if promoted_now {
                    self.per_diff.remove(expected_map);
                }
                return Err(err);
            }
        };
        if edited {
            self.persist_edit(app, expected_map);
        } else {
            self.persist_per_diff(app);
        }
        self.sync_app(app);
        Ok(())
    }

    /// Computes both the DrumView metadata snapshot and (when active and `want_scene`) shown drum
    /// rows directly from `Application`, or using precomputed `scene_lanes` (`(lane_order, [(key, source_key)])`).
    pub fn build_decorated_view(
        &self,
        app: &Application,
        scene_lanes: Option<SceneLaneKeys<'_>>,
    ) -> Option<DecoratedDrumView> {
        self.decorated_view(app, scene_lanes, false)
    }

    fn decorated_view(
        &self,
        app: &Application,
        scene_lanes: Option<SceneLaneKeys<'_>>,
        even_when_off: bool,
    ) -> Option<DecoratedDrumView> {
        let document = app.document()?;
        let kit = self.kit_for(document)?;
        crate::drum_view_snapshot::build_decorated_view(
            ViewBuildContext {
                preset: &kit.preset,
                enabled: kit.enabled || even_when_off,
                auto_detect: self.auto_detect,
                hide_unassigned: self.hide_unassigned,
                library: &self.library,
            },
            app,
            scene_lanes,
        )
    }

    /// Convenience helper for UI shells (like `apps/native`) that render directly from `Application`
    /// without building a full JSON scene first.
    pub fn build_view(&self, app: &Application, include_scene: bool) -> Option<DecoratedDrumView> {
        self.build_view_with(app, include_scene, false)
    }

    /// The drum map of this difficulty and its shown drum rows, whether or not the Drums view is
    /// on: Drum Map Setup's sample presets work from Hitsounds mode too.
    pub(crate) fn rows_even_when_off(&self, app: &Application) -> Option<(&DrumMap, DecoratedDrumView)> {
        let kit = self.kit_for(app.document()?)?;
        Some((&kit.preset, self.build_view_with(app, true, true)?))
    }

    fn build_view_with(&self, app: &Application, include_scene: bool, even_when_off: bool) -> Option<DecoratedDrumView> {
        let document = app.document()?;
        if !include_scene {
            return self.build_decorated_view(app, None);
        }
        let c = &document.composer;
        let model = c.hitsounds();
        let used: HashSet<_> = model.moments().iter().flat_map(|m| m.hits()).collect();
        let (lane_order, backing_slots) = lane_header_rows(document, &|lane| used.contains(lane));
        let lane_keys: Vec<(String, String)> = c
            .lanes
            .iter()
            .enumerate()
            .map(|(row, lane)| {
                let slot = backing_slots.get(&row).copied().unwrap_or(lane);
                (scene_lane_key(slot), scene_lane_key(lane))
            })
            .collect();
        self.decorated_view(app, Some((&lane_order, &lane_keys)), even_when_off)
    }
}

pub(crate) fn hit_counts_for(document: &Document) -> HashMap<SampleIdentity, usize> {
    let mut counts = HashMap::new();
    for id in document
        .composer
        .hitsounds()
        .moments()
        .iter()
        .flat_map(|m| m.hits())
    {
        *counts.entry(id.clone()).or_insert(0) += 1;
    }
    counts
}

pub(crate) fn visible_lanes(app: &Application) -> Vec<Lane> {
    let Some(document) = app.document() else {
        return Vec::new();
    };
    let composer = &document.composer;
    let model = composer.hitsounds();
    let definitions: HashMap<_, _> = model
        .lanes()
        .iter()
        .map(|lane| (&lane.identity, lane))
        .collect();
    composer
        .lanes
        .iter()
        .filter(|id| !model.is_lane_hidden(id))
        .filter_map(|id| definitions.get(id).copied())
        .cloned()
        .collect()
}

fn current_mapset<'a>(app: &'a Application, expected_map: &Path) -> Result<&'a Path, String> {
    if app.is_busy() {
        return Err("Wait for the current job before changing the drum view.".into());
    }
    let document = app.document().ok_or("Open a difficulty first.")?;
    if document.path != expected_map {
        return Err("The difficulty changed while choosing a drum map.".into());
    }
    document
        .path
        .parent()
        .ok_or_else(|| "The map folder is unavailable.".into())
}

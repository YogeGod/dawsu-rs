mod colors;
mod confirmed;
mod defaults;
mod kit;
mod layout_history;
mod mapping;
mod pieces;
mod rebuild;
mod rebuild_parts;
mod rebuild_sources;
mod velocity_zones;
mod window_edits;
pub(crate) use layout_history::KitSteps;
pub use layout_history::{RebuildChanges, RebuildMode};
pub(crate) use pieces::gather_pieces;
pub use pieces::{ShownPiece, piece_fold_key, shown_pieces};
pub use velocity_zones::{VelocityZone, VelocityZones};

use crate::drum_library::DrumMapLibrary;
pub use crate::drum_library::DrumMapListItem;
pub use crate::drum_view_snapshot::{AssignableLane, DecoratedDrumView, DrumRowGroups, DrumRowSnapshot, DrumSetupRow, DrumViewSnapshot};
use crate::{Application, Document};
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::{
    Lane,
    drums::{DrumMap, write_dawsudrum},
};
pub use rebuild::{RebuildKitGroup, RebuildKitItem, RebuildKitPreview, RebuildKitSource};
pub use rebuild_sources::instrument_groups;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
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
    /// Several rows at once: `(row, lane key)`.
    AssignRows {
        lanes: Vec<(usize, Option<String>)>,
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
    /// Several moves, each on the order the one before left, as one Undo step.
    MoveRows {
        moves: Vec<(usize, usize)>,
    },
    /// Puts the rows in one unfolding lane.
    GroupRows {
        rows: Vec<usize>,
    },
    UngroupRow {
        row_index: usize,
    },
    MakeMainRow {
        row_index: usize,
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
    RemoveRows {
        row_indexes: Vec<usize>,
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
    SetRowColor {
        row_index: usize,
        color: Option<String>,
    },
    Preset(crate::drum_view_presets::PresetAction),
}

pub type SceneLaneKeys<'a> = (&'a [usize], &'a [(String, String)]);

#[derive(Clone)]
pub(crate) struct Kit {
    pub(crate) preset: DrumMap,
    pub(crate) enabled: bool,
    pub(crate) auto_detected: bool,
}

pub struct DrumView {
    pub(super) mapsets: HashMap<PathBuf, Kit>,
    /// Per-difficulty auto-activated kits (e.g. Path 2 `Default osu! kit`, VST3 kits), kept
    /// separate from mapset-wide user presets so they never bleed into sibling gameplay diffs.
    pub(crate) per_diff: HashMap<PathBuf, Kit>,
    pub(super) library: DrumMapLibrary,
    pub(super) last_generation: u64,
    pub(super) last_history_version: u64,
    pub(super) last_drum_vst_id: Option<String>,
    pub(crate) last_default_hitsound_mode: bool,
    pub(crate) default_mode_saved_kit: HashMap<PathBuf, Option<Kit>>,
    pub(super) auto_detect: bool,
    pub(super) hide_unassigned: bool,
    pub(super) revision: u64,
    detection: Option<kit::Detection>,
    generated_lanes: HashMap<PathBuf, rebuild::GeneratedLanes>,
    pub(super) color_memory: colors::ColorMemory,
    picked_lanes: window_edits::PickedLanes,
    window_edits: Option<window_edits::WindowEdits>,
    /// The folded pieces the row groups were built for.
    last_folded: Vec<String>,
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
            last_default_hitsound_mode: false,
            default_mode_saved_kit: HashMap::new(),
            auto_detect: true,
            hide_unassigned: false,
            revision: 0,
            detection: None,
            generated_lanes: HashMap::new(),
            color_memory: Default::default(),
            picked_lanes: Default::default(),
            window_edits: None,
            last_folded: Vec::new(),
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
            last_default_hitsound_mode: false,
            default_mode_saved_kit: HashMap::new(),
            auto_detect: true,
            hide_unassigned: true,
            revision: 0,
            detection: None,
            generated_lanes: HashMap::new(),
            color_memory: HashMap::new(),
            picked_lanes: Default::default(),
            window_edits: None,
            last_folded: Vec::new(),
        }
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub(crate) fn bump_revision(&mut self) {
        // An edit, a different preset or a toggle supersedes any unfinished auto-detection.
        self.detection = None;
        self.revision = self.revision.wrapping_add(1);
    }

    pub(super) fn kit_for(&self, document: &Document) -> Option<&Kit> {
        self.per_diff.get(&document.path).or_else(|| document.path.parent().and_then(|folder| self.mapsets.get(folder)))
    }

    pub(super) fn kit_for_mut(&mut self, expected_map: &Path, folder: &Path) -> Option<&mut Kit> {
        if self.per_diff.contains_key(expected_map) { self.per_diff.get_mut(expected_map) } else { self.mapsets.get_mut(folder) }
    }

    /// Syncs Drum VST3 routing and choke groups from the active kit onto `app`.
    pub fn sync_vst(&self, app: &mut Application) {
        if app.drum_vst_attached_id().is_none() {
            return;
        }
        app.set_drum_vst_routing(self.routed_midi_notes(app));
        app.set_drum_vst_choke_groups(self.choke_groups(app));
    }

    /// Syncs Drum VST3 routing, choke groups, and `Application::drum_row_groups` from the active kit.
    pub fn sync_app(&mut self, app: &mut Application) {
        let generation = app.document_generation();
        let parts = app.document().and_then(|doc| Some(crate::midi_record::routing::Routes::parts(&doc.composer, &self.kit_for(doc)?.preset)));
        let old = std::mem::replace(&mut app.editor_view.drum_parts, (generation, parts.unwrap_or_default()));
        let known = if old.0 == generation { old.1 } else { HashMap::new() };
        self.sync_vst(app);
        // Hits without a velocity are scheduled at their part's.
        if known != app.editor_view.drum_parts.1 {
            app.sync_audio();
        }
        self.last_folded = pieces::folded_keys(app);
        let groups = if self.active_map(app).is_some() {
            self.build_view(app, true)
                .and_then(|view| view.drum_rows)
                .map(|rows| DrumRowGroups::from_folded_rows(&rows, |key| self.last_folded.iter().any(|f| f == key)))
        } else {
            None
        };
        app.set_drum_row_groups(groups);
        // A folded lane stands for its main sound, so the active lane is never a hidden one.
        let active = app.active_lane();
        let folded = app.drum_row_groups().filter(|g| g.is_folded_piece(active));
        if let Some(main) = folded.and_then(|g| g.members_for_row(active)?.first().copied()) {
            app.set_active_lane(main);
        }
        app.editor_view.drum_inputs = self
            .active_map(app)
            .zip(app.document())
            .map(|(map, doc)| (app.document_generation(), crate::midi_record::routing::Routes::new(&doc.composer, Some(map))));
        if let Some(doc) = app.document() {
            self.last_generation = app.document_generation();
            self.last_history_version = doc.composer.history.version();
            self.last_drum_vst_id = app.drum_vst_attached_id().map(str::to_owned);
        }
    }

    pub(super) fn persist_per_diff(&self, app: &mut Application) {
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

    pub(super) fn promote_to_per_diff(&mut self, expected_map: &Path, folder: &Path) {
        if !self.per_diff.contains_key(expected_map)
            && let Some(kit) = self.mapsets.get(folder)
        {
            self.per_diff.insert(expected_map.to_path_buf(), Kit { preset: kit.preset.clone(), enabled: kit.enabled, auto_detected: kit.auto_detected });
        }
    }

    pub(super) fn persist_edit(&mut self, app: &mut Application, expected_map: &Path) {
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

    pub fn active_map(&self, app: &Application) -> Option<&DrumMap> {
        let document = app.document()?;
        let kit = self.kit_for(document)?;
        kit.enabled.then_some(&kit.preset)
    }
}

pub(crate) fn hit_counts_for(document: &Document) -> HashMap<SampleIdentity, usize> {
    let mut counts = HashMap::new();
    for id in document.composer.hitsounds().moments().iter().flat_map(|m| m.hits()) {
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
    let definitions: HashMap<_, _> = model.lanes().iter().map(|lane| (&lane.identity, lane)).collect();
    composer.lanes.iter().filter(|id| !model.is_lane_hidden(id)).filter_map(|id| definitions.get(id).copied()).cloned().collect()
}

pub(super) fn current_mapset<'a>(app: &'a Application, expected_map: &Path) -> Result<&'a Path, String> {
    if app.is_busy() {
        return Err("Wait for the current job before changing the drum view.".into());
    }
    let document = app.document().ok_or("Open a difficulty first.")?;
    if document.path != expected_map {
        return Err("The difficulty changed while choosing a drum map.".into());
    }
    document.path.parent().ok_or_else(|| "The map folder is unavailable.".into())
}

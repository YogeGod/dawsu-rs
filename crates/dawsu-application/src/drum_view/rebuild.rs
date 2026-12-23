//! Structured kit-piece candidate preview and rebuild actions for [`crate::drum_view`].
//!
//! Source priority:
//! 1. Live VST3 `IUnitInfo::getProgramPitchName` (`NOTENAMES`), when non-empty.
//! 2. Live Cradle/GGD Lua snapshot extracted from `get_plugin_state` (`drum_vst_state_b64`).
//! 3. Bundled fallback instrument preset (`match_instrument_kit`).

use super::{BuiltKitSummary, DrumView, Kit, RebuildMode, current_mapset, visible_lanes};
use crate::{Application, HsStarterMode, drum_library};
use dawsu_hitsounding::drums::{
    Articulation, CradleArticulation, CradleKitGroup, DrumKind, DrumMap, DrumRow, carry_row_colors, classify_articulation, is_hihat_row, kit_from_note_names,
    label, match_instrument_kit, parse_cradle_state_b64,
};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

/// Only assignments made here in this session may follow a changed default.
#[derive(Default, Clone)]
pub(super) struct GeneratedLanes {
    choices: BTreeMap<String, String>,
    pub(super) rows: HashMap<String, (String, String)>,
}

const MAX_KIT_ROWS: usize = 4096;

/// Where a rebuild kit preview's articulations came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RebuildKitSource {
    Confirmed,
    /// Live VST3 `IUnitInfo::getProgramPitchName` (`NOTENAMES`).
    PluginNotes,
    /// Live Cradle/GGD Lua snapshot parsed from VST3 component state (`get_plugin_state`).
    CradleState,
    /// Bundled fallback instrument preset (`match_instrument_kit`).
    Preset,
}

impl RebuildKitSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Confirmed => "confirmed",
            Self::PluginNotes => "plugin_notes",
            Self::CradleState => "cradle_state",
            Self::Preset => "preset",
        }
    }
}

/// One candidate articulation inside a kit-piece group in the rebuild checklist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RebuildKitItem {
    pub id: usize,
    pub display_name: String,
    pub midi_note: u8,
    pub is_choke: bool,
    pub is_misc_snare: bool,
    pub is_flex: bool,
    pub included: bool,
    pub default_included: bool,
}

/// One kit-piece group (e.g. `"Kicks"`, `"Snare"`, `"Hats"`, `"Ride"`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RebuildKitGroup {
    pub name: String,
    pub items: Vec<RebuildKitItem>,
}

/// Candidate kit preview produced by live VST3 inspection or bundled preset fallback.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RebuildKitPreview {
    pub source: RebuildKitSource,
    pub plugin_name: String,
    pub source_label: String,
    pub suggested_preset_name: String,
    pub groups: Vec<RebuildKitGroup>,
}

impl RebuildKitPreview {
    pub fn selected_count(&self) -> usize {
        self.groups.iter().flat_map(|g| &g.items).filter(|i| i.included).count()
    }

    pub fn total_count(&self) -> usize {
        self.groups.iter().map(|g| g.items.len()).sum()
    }

    pub fn selected_group_count(&self) -> usize {
        self.groups.iter().filter(|g| g.items.iter().any(|i| i.included)).count()
    }

    pub fn has_chokes(&self) -> bool {
        self.groups.iter().flat_map(|g| &g.items).any(|i| i.is_choke)
    }

    pub fn all_chokes_included(&self) -> bool {
        let mut any = false;
        for item in self.groups.iter().flat_map(|g| &g.items) {
            if item.is_choke {
                any = true;
                if !item.included {
                    return false;
                }
            }
        }
        any
    }

    pub fn has_misc_snare(&self) -> bool {
        self.groups.iter().flat_map(|g| &g.items).any(|i| i.is_misc_snare)
    }

    pub fn all_misc_snare_included(&self) -> bool {
        let mut any = false;
        for item in self.groups.iter().flat_map(|g| &g.items) {
            if item.is_misc_snare {
                any = true;
                if !item.included {
                    return false;
                }
            }
        }
        any
    }

    pub fn set_all(&mut self, included: bool) {
        for item in self.groups.iter_mut().flat_map(|g| &mut g.items) {
            item.included = included;
        }
    }

    pub fn reset_defaults(&mut self) {
        for item in self.groups.iter_mut().flat_map(|g| &mut g.items) {
            item.included = item.default_included;
        }
    }

    pub fn set_chokes(&mut self, included: bool) {
        for item in self.groups.iter_mut().flat_map(|g| &mut g.items) {
            if item.is_choke {
                item.included = included;
            }
        }
    }

    pub fn set_misc_snare(&mut self, included: bool) {
        for item in self.groups.iter_mut().flat_map(|g| &mut g.items) {
            if item.is_misc_snare {
                item.included = included;
            }
        }
    }
}

impl DrumView {
    /// Inspects the loaded Drum VST3 (preferring live `NOTENAMES`, then live Cradle/GGD state
    /// snapshot, then bundled preset fallback) and returns a grouped checklist preview.
    pub fn preview_rebuild_from_instrument(
        &mut self,
        app: &mut Application,
        expected_map: &Path,
        plugin_name_override: Option<&str>,
        refresh_live: bool,
    ) -> Result<RebuildKitPreview, String> {
        current_mapset(app, expected_map)?;
        let plugin_name =
            plugin_name_override.map(str::trim).filter(|s| !s.is_empty()).or_else(|| app.drum_vst_plugin_name()).unwrap_or("Drum VST3").to_string();

        let fresh_state = if refresh_live { app.drum_vst_state_b64().ok() } else { app.cached_drum_vst_state_b64().map(str::to_owned) };
        if fresh_state.is_some()
            && let Some(map) = super::confirmed::load(app)
        {
            return Ok(super::confirmed::checklist(map, plugin_name));
        }
        // Tier 1: Live VST3 `NOTENAMES`.
        let note_names: Vec<(u8, String)> = if refresh_live {
            app.drum_vst_note_names().unwrap_or_else(|_| app.cached_drum_vst_note_names().to_vec())
        } else {
            app.cached_drum_vst_note_names().to_vec()
        };
        if !note_names.is_empty() {
            let groups = groups_from_note_names(&note_names);
            if !groups.is_empty() {
                return Ok(RebuildKitPreview {
                    source: RebuildKitSource::PluginNotes,
                    source_label: plugin_name.clone(),
                    suggested_preset_name: plugin_name.clone(),
                    plugin_name,
                    groups,
                });
            }
        }

        // Tier 2: Live Cradle/GGD VST3 component state snapshot.
        let state_b64 = fresh_state.or_else(|| app.cached_drum_vst_state_b64().map(str::to_owned));
        if let Some(b64) = state_b64.as_deref()
            && let Some(cradle) = parse_cradle_state_b64(b64)
            && !cradle.groups.is_empty()
        {
            let detected = cradle.plugin_name.as_deref().map(str::trim).filter(|s| !s.is_empty());
            let effective_plugin = if plugin_name == "Drum VST3" { detected.unwrap_or("Drum VST3").to_string() } else { plugin_name };
            let source_label = detected.unwrap_or(&effective_plugin).to_string();
            let groups = groups_from_cradle(cradle.groups);
            return Ok(RebuildKitPreview {
                source: RebuildKitSource::CradleState,
                suggested_preset_name: effective_plugin.clone(),
                plugin_name: effective_plugin,
                source_label,
                groups,
            });
        }

        // Tier 3: Bundled fallback preset (`match_instrument_kit`).
        let (matched_name, art) = match_instrument_kit(&plugin_name);
        let groups = groups_from_articulations(&art);
        let suggested_preset_name = if plugin_name == "Drum VST3" { matched_name.to_string() } else { plugin_name.clone() };
        Ok(RebuildKitPreview { source: RebuildKitSource::Preset, plugin_name, source_label: matched_name.to_string(), suggested_preset_name, groups })
    }

    /// Returns the stored name of an existing custom preset in `DrumMapLibrary` matching `name`
    /// (trimmed, case-insensitive), if one will be updated in place on save.
    pub fn existing_custom_preset_name(&mut self, app: &Application, name: &str) -> Option<String> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return None;
        }
        self.library.ensure_loaded(app.data_root());
        self.library.find_by_name_ci(trimmed).map(|m| m.name.clone())
    }

    /// Builds and activates a `DrumMap` from the user's checked items in `preview`, preserving
    /// exact kit-piece display names and MIDI notes, auto-linking Hats rows in Choke Group 1,
    /// assigning default osu! hitsound lanes, and optionally upserting into `DrumMapLibrary`.
    pub fn build_from_rebuild_selection(
        &mut self,
        app: &mut Application,
        expected_map: &Path,
        preview: &RebuildKitPreview,
        preset_name: &str,
        save_to_library: bool,
        create_virtual_lanes: Option<bool>,
    ) -> Result<BuiltKitSummary, String> {
        self.rebuild_with_mode(app, expected_map, preview, preset_name, save_to_library, create_virtual_lanes, RebuildMode::Merge)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn rebuild_with_mode(
        &mut self,
        app: &mut Application,
        expected_map: &Path,
        preview: &RebuildKitPreview,
        preset_name: &str,
        save_to_library: bool,
        create_virtual_lanes: Option<bool>,
        mode: RebuildMode,
    ) -> Result<BuiltKitSummary, String> {
        if app.is_stroke_open() {
            return Err("Finish the edit before rebuilding.".into());
        }
        let prior = app.document().and_then(|d| self.kit_for(d)).cloned();
        current_mapset(app, expected_map)?;
        self.library.ensure_loaded(app.data_root());

        let selected: Vec<&RebuildKitItem> = preview.groups.iter().flat_map(|g| &g.items).filter(|i| i.included).take(MAX_KIT_ROWS).collect();
        if selected.is_empty() {
            return Err("Select at least one kit piece to rebuild.".into());
        }

        let seed_name = if !preset_name.trim().is_empty() {
            preset_name.trim()
        } else if !preview.suggested_preset_name.trim().is_empty() {
            preview.suggested_preset_name.trim()
        } else {
            "Instrument kit"
        };
        let sanitized_name = drum_library::truncate_utf16(seed_name, 128);
        let sanitized_name = if sanitized_name.is_empty() { "Instrument kit".to_string() } else { sanitized_name };

        let mut used = HashSet::new();
        let (map_id, final_name) = if save_to_library && let Some(existing) = self.library.find_by_name_ci(&sanitized_name) {
            (existing.id.clone(), existing.name.clone())
        } else {
            (self.library.next_guid(&used), sanitized_name)
        };
        used.insert(map_id.clone());

        let confirmed =
            if preview.source == RebuildKitSource::Confirmed { Some(super::confirmed::load(app).ok_or("This preset changed. Reopen Rebuild.")?) } else { None };
        let mut rows = Vec::with_capacity(selected.len());
        for item in selected {
            let row_name = drum_library::truncate_utf16(item.display_name.trim(), 128);
            if row_name.is_empty() {
                continue;
            }
            if let Some(map) = &confirmed {
                let row = map
                    .rows
                    .get(item.id)
                    .filter(|r| r.name == item.display_name && r.midi_note == Some(item.midi_note))
                    .ok_or("The confirmed mapping changed. Reopen Rebuild.")?;
                rows.push(row.clone());
                continue;
            }
            let row_id = self.library.next_guid(&used);
            used.insert(row_id.clone());
            rows.push(DrumRow {
                id: row_id,
                kind: DrumKind::from_name(&row_name),
                color: None,
                choke_group: is_hihat_row(&row_name).then_some(1),
                name: row_name,
                lane: None,
                slot: None,
                midi_note: Some(item.midi_note.min(127)),
                input_note: None,
                midi_channel: None,
                strength: None,
                input_velocity: None,
                snap_divisor: None,
                muted: false,
                piece: None,
            });
        }
        if rows.is_empty() {
            return Err("Select at least one kit piece to rebuild.".into());
        }

        let mut preset = DrumMap { id: map_id, name: final_name, rows, audio: Vec::new() };
        preset.validate().map_err(|e| e.to_string())?;
        let should_create_lanes = create_virtual_lanes
            .unwrap_or_else(|| app.document().is_some_and(|d| d.starter_mode == Some(HsStarterMode::Vst3Kit) || visible_lanes(app).is_empty()));
        let mut generated = self.generated_lanes.get(expected_map).cloned().unwrap_or_default();
        let refresh_defaults = should_create_lanes && generated.choices != app.shell.preferences.drum_sound_defaults;
        if let Some(before) = self.map_before(app) {
            // The first detected layout is only a guess, not a confirmed kit.
            if !app.document().and_then(|doc| self.kit_for(doc)).is_some_and(|kit| kit.auto_detected) {
                merge_existing_rows(app, &before, &mut preset, preview, (refresh_defaults && mode == RebuildMode::Merge).then_some(&generated), mode)?;
            }
            if !save_to_library && before.name == preset.name {
                preset.id.clone_from(&before.id);
                if preset == before && self.active_map(app).is_some() {
                    return Ok(BuiltKitSummary { source: preview.source.as_str(), kit_name: preset.name, row_count: preset.rows.len() });
                }
            }
            preset.validate().map_err(|e| e.to_string())?;
            let old = self.remember_colors(expected_map, &before);
            carry_row_colors(&old, &mut preset);
        }

        if should_create_lanes {
            let new: HashSet<_> = preset.rows.iter().filter(|r| r.lane.is_none()).map(|r| r.id.clone()).collect();
            app.reroute_drum_rows(&mut preset, "Rebuild drum map", |row, _| row.lane.is_none() && row.midi_note.is_some());
            generated.choices.clone_from(&app.shell.preferences.drum_sound_defaults);
            generated.rows = preset
                .rows
                .iter()
                .filter_map(|row| {
                    let key = (row.name.clone(), row.lane.clone()?);
                    (new.contains(&row.id) || generated.rows.get(&row.id) == Some(&key)).then(|| (row.id.clone(), key))
                })
                .collect();
        }

        if save_to_library {
            self.library.save_map(app.data_root(), &preset)?;
        }

        let kit_name = preset.name.clone();
        let row_count = preset.rows.len();
        self.generated_lanes.insert(expected_map.to_path_buf(), generated);
        let next = Kit { preset, enabled: true, auto_detected: false };
        app.record_kit_step(prior, next.clone());
        self.per_diff.insert(expected_map.to_path_buf(), next);
        self.persist_per_diff(app);
        self.sync_app(app);
        self.bump_revision();
        Ok(BuiltKitSummary { source: preview.source.as_str(), kit_name, row_count })
    }

    /// Builds and activates a full per-diff `DrumMap` from the loaded VST3 drum instrument using
    /// the 3-tier source priority (live `NOTENAMES` -> live Cradle/GGD state -> bundled preset)
    /// and default exclusion filtering (omitting chokes unless requested, misc. snare, and flex).
    pub fn build_from_instrument(
        &mut self,
        app: &mut Application,
        expected_map: &Path,
        plugin_name_override: Option<&str>,
        include_chokes: bool,
        create_virtual_lanes: Option<bool>,
        refresh_notes: bool,
    ) -> Result<BuiltKitSummary, String> {
        let mut preview = self.preview_rebuild_from_instrument(app, expected_map, plugin_name_override, refresh_notes)?;
        if refresh_notes && preview.source == RebuildKitSource::Preset && preview.source_label == "General MIDI" {
            return Err("No kit names were reported. Load a named preset or use Drum Map Setup to import a map or assign notes.".into());
        }
        if include_chokes {
            preview.set_chokes(true);
        }
        let kit_name = match preview.source {
            RebuildKitSource::Preset => preview.source_label.clone(),
            RebuildKitSource::Confirmed | RebuildKitSource::PluginNotes | RebuildKitSource::CradleState => preview.suggested_preset_name.clone(),
        };
        self.build_from_rebuild_selection(app, expected_map, &preview, &kit_name, false, create_virtual_lanes)
    }
}

/// Keep the mapper's ordering and assignments. A unique pitch can identify
/// a renamed row within the same kit, but never choose between two aliases.
fn merge_existing_rows(
    app: &Application,
    before: &DrumMap,
    next: &mut DrumMap,
    preview: &RebuildKitPreview,
    refresh: Option<&GeneratedLanes>,
    mode: RebuildMode,
) -> Result<(), String> {
    let Some(doc) = app.document() else { return Ok(()) };
    let hits = doc.composer.hitsounds();
    let occupied: HashSet<_> = hits.moments().iter().flat_map(|m| m.hits()).collect();
    let matches = |a: &DrumRow, b: &DrumRow| a.midi_note == b.midi_note && a.name.eq_ignore_ascii_case(&b.name);
    let same_kit = before.name.eq_ignore_ascii_case(&next.name) || before.rows.iter().any(|a| next.rows.iter().any(|b| matches(a, b)));
    let mut merged = Vec::new();
    let mut consumed = HashSet::new();
    for row in &before.rows {
        let occupied_row = || {
            row.lane
                .as_deref()
                .and_then(|key| crate::drum_view_snapshot::resolve_row_lane_index(hits.lanes(), hits, key))
                .is_some_and(|i| occupied.contains(&hits.lanes()[i].identity))
        };
        let candidates: Vec<_> = next.rows.iter().enumerate().filter(|(_, r)| r.midi_note == row.midi_note).collect();
        let exact: Vec<_> = candidates.iter().filter(|(_, r)| matches(row, r)).collect();
        let found = match exact.as_slice() {
            [(index, _)] => Some(*index),
            [] if mode == RebuildMode::Merge
                && same_kit
                && candidates.len() == 1
                && before.rows.iter().filter(|r| r.midi_note == row.midi_note).count() == 1 =>
            {
                Some(candidates[0].0)
            }
            [] => None,
            _ => return Err(format!("Multiple articulations match {}. Select just one before rebuilding.", row.name)),
        };
        if let Some(index) = found {
            if !consumed.insert(index) {
                return Err(format!("Multiple rows match {}. Resolve the duplicate mapping before rebuilding.", row.name));
            }
            let mut kept = row.clone();
            if let Some((name, key)) = refresh.and_then(|g| g.rows.get(&row.id))
                && name == &row.name
                && Some(key) == row.lane.as_ref()
                && !occupied_row()
            {
                kept.lane = None;
            }
            merged.push(kept);
        } else {
            let unchecked = preview
                .groups
                .iter()
                .flat_map(|g| &g.items)
                .any(|item| !item.included && Some(item.midi_note) == row.midi_note && item.display_name.eq_ignore_ascii_case(&row.name));
            if occupied_row() || mode == RebuildMode::Append || (mode == RebuildMode::Merge && !unchecked) {
                merged.push(row.clone());
            }
        }
    }
    merged.extend(next.rows.drain(..).enumerate().filter_map(|(i, row)| (!consumed.contains(&i)).then_some(row)));
    next.rows = merged;
    Ok(())
}

/// Every articulation of the loaded Drum VST3 by kit piece, from its cached note names or settings,
/// else from the bundled kit its name matches.
pub fn instrument_groups(app: &Application) -> Vec<RebuildKitGroup> {
    let Some(vst) = app.drum_vst() else { return Vec::new() };
    let groups = groups_from_note_names(app.cached_drum_vst_note_names());
    if !groups.is_empty() {
        return groups;
    }
    match app.cached_drum_vst_state_b64().and_then(parse_cradle_state_b64).filter(|cradle| !cradle.groups.is_empty()) {
        Some(cradle) => groups_from_cradle(cradle.groups),
        None => groups_from_articulations(&match_instrument_kit(&vst.plugin_name).1),
    }
}

fn groups_from_cradle(groups: Vec<CradleKitGroup>) -> Vec<RebuildKitGroup> {
    let mut next_id = 0usize;
    let mut item = |item: CradleArticulation| {
        next_id += 1;
        RebuildKitItem {
            id: next_id - 1,
            display_name: item.display_name,
            midi_note: item.midi_note,
            is_choke: item.is_choke,
            is_misc_snare: item.is_misc_snare,
            is_flex: item.is_flex,
            included: item.default_included,
            default_included: item.default_included,
        }
    };
    groups.into_iter().map(|g| RebuildKitGroup { name: g.name, items: g.items.into_iter().map(&mut item).collect() }).collect()
}

fn groups_from_note_names(note_names: &[(u8, String)]) -> Vec<RebuildKitGroup> {
    let map: BTreeMap<i32, String> = note_names.iter().map(|(n, name)| (i32::from(*n), name.clone())).collect();
    let art = kit_from_note_names(&map);
    let mut groups: Vec<RebuildKitGroup> = Vec::new();
    let mut group_idx: HashMap<String, usize> = HashMap::new();
    let mut seen_names: HashSet<String> = HashSet::new();
    let mut next_id = 0usize;

    for a in art {
        let Some(note) = a.note.filter(|&n| n <= 127) else {
            continue;
        };
        let raw = a.item.trim();
        if raw.is_empty() {
            continue;
        }
        let (group_name, display_name) = split_note_group_and_display(raw);
        let display_name = drum_library::truncate_utf16(&display_name, 128);
        if display_name.is_empty() || !seen_names.insert(display_name.to_ascii_lowercase()) {
            continue;
        }
        let flags = classify_articulation(&group_name, &display_name);
        let item = RebuildKitItem {
            id: next_id,
            display_name,
            midi_note: note,
            is_choke: flags.is_choke,
            is_misc_snare: flags.is_misc_snare,
            is_flex: flags.is_flex,
            included: flags.default_included(),
            default_included: flags.default_included(),
        };
        next_id += 1;
        let key = group_name.to_ascii_lowercase();
        if let Some(&idx) = group_idx.get(&key) {
            groups[idx].items.push(item);
        } else {
            group_idx.insert(key, groups.len());
            groups.push(RebuildKitGroup { name: group_name, items: vec![item] });
        }
    }
    groups
}

fn split_note_group_and_display(raw: &str) -> (String, String) {
    if let Some((head, tail)) = raw.split_once(": ") {
        let (h, t) = (head.trim(), tail.trim());
        if !h.is_empty() && !t.is_empty() {
            let display = if t.eq_ignore_ascii_case("hit") { h.to_string() } else { format!("{h} {t}") };
            return (h.to_string(), display);
        }
    }
    if let Some((head, tail)) = raw.split_once(" - ") {
        let (h, t) = (head.trim(), tail.trim().replace(" - ", " "));
        if !h.is_empty() && !t.is_empty() {
            let display = if t.eq_ignore_ascii_case("hit") { h.to_string() } else { format!("{h} {t}") };
            return (h.to_string(), display);
        }
    }
    if let Some(head) = raw.strip_suffix(" Choke").or_else(|| raw.strip_suffix(" choke")) {
        let h = head.trim();
        if !h.is_empty() {
            return (h.to_string(), raw.to_string());
        }
    }
    (raw.to_string(), raw.to_string())
}

fn groups_from_articulations(art: &[Articulation]) -> Vec<RebuildKitGroup> {
    let mut groups: Vec<RebuildKitGroup> = Vec::new();
    let mut group_idx: HashMap<String, usize> = HashMap::new();
    let mut seen_names: HashSet<String> = HashSet::new();
    let mut next_id = 0usize;

    for a in art {
        let Some(note) = a.note.filter(|&n| n <= 127) else {
            continue;
        };
        let mut display_name = label(a);
        if display_name.is_empty() {
            continue;
        }
        let group_name = format_group_title(&a.group, &display_name);
        if !seen_names.insert(display_name.to_ascii_lowercase()) {
            if a.group.trim().is_empty() {
                continue;
            }
            display_name = format!("{group_name} {display_name}");
            if !seen_names.insert(display_name.to_ascii_lowercase()) {
                continue;
            }
        }
        let display_name = drum_library::truncate_utf16(&display_name, 128);
        if display_name.is_empty() {
            continue;
        }
        let flags = classify_articulation(&a.group, &display_name);
        let item = RebuildKitItem {
            id: next_id,
            display_name,
            midi_note: note,
            is_choke: flags.is_choke,
            is_misc_snare: flags.is_misc_snare,
            is_flex: flags.is_flex,
            included: flags.default_included(),
            default_included: flags.default_included(),
        };
        next_id += 1;
        let key = group_name.to_ascii_lowercase();
        if let Some(&idx) = group_idx.get(&key) {
            groups[idx].items.push(item);
        } else {
            group_idx.insert(key, groups.len());
            groups.push(RebuildKitGroup { name: group_name, items: vec![item] });
        }
    }
    groups
}

fn format_group_title(group: &str, fallback: &str) -> String {
    let trimmed = group.trim();
    if trimmed.is_empty() {
        return fallback.to_string();
    }
    let has_alpha = trimmed.chars().any(|c| c.is_ascii_alphabetic());
    let all_upper = has_alpha && !trimmed.chars().any(|c| c.is_ascii_lowercase());
    if !all_upper {
        return trimmed.to_string();
    }
    trimmed
        .split(' ')
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut chars = w.chars();
            match (chars.next(), w.chars().count()) {
                (Some(first), n) if n > 1 => first.to_uppercase().chain(chars.as_str().to_lowercase().chars()).collect::<String>(),
                _ => w.to_uppercase(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

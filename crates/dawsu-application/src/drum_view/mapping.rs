use super::{DrumMapAction, DrumView, Kit, colors, current_mapset, hit_counts_for, visible_lanes};
use crate::Application;
use crate::drum_library::{self, apply_persisted_mutes, bind_preset_lanes, parse_builtin_id};
use crate::presentation::scene_lane_key;
use dawsu_foundation::{Hitsound, SampleIdentity, SampleSet};
use dawsu_hitsounding::{
    Lane,
    drums::{DEFAULT_OSU_KIT_NAME, drum_map_from_kit, instrument_kit_by_name, lane_for_key, lane_key},
};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

/// The highest custom index the osu! lane picker offers.
pub(super) const MAX_OSU_INDEX: u32 = 99;

impl DrumView {
    pub fn move_row(&mut self, app: &Application, expected_map: &Path, from_index: usize, to_index: usize) -> Result<(), String> {
        let folder = current_mapset(app, expected_map)?.to_path_buf();
        let kit = self.kit_for_mut(expected_map, &folder).ok_or("Open a drum map first.")?;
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

    pub fn assign_row(&mut self, app: &Application, expected_map: &Path, row_index: usize, target_lane_key: Option<&str>) -> Result<(), String> {
        let folder = current_mapset(app, expected_map)?.to_path_buf();
        let document = app.document().ok_or("Open a difficulty first.")?;
        let model = document.composer.hitsounds();
        let resolved = match target_lane_key.map(str::trim).filter(|s| !s.is_empty()) {
            None => None,
            Some(key) => {
                if let Some(lane) = model.lanes().iter().find(|lane| lane_key(lane) == key || scene_lane_key(&lane.identity) == key) {
                    Some(lane_key(lane))
                } else {
                    Some(key.to_owned())
                }
            }
        };
        let kit = self.kit_for_mut(expected_map, &folder).ok_or("Open a drum map first.")?;
        let row = kit.preset.rows.get_mut(row_index).ok_or("That drum row does not exist.")?;
        let previous = row.lane.clone();
        row.lane = resolved;
        if let Err(error) = kit.preset.validate() {
            kit.preset.rows[row_index].lane = previous;
            return Err(error.to_string());
        }
        let id = kit.preset.rows[row_index].id.clone();
        if let Some(generated) = self.generated_lanes.get_mut(expected_map) {
            generated.rows.remove(&id);
        }
        self.bump_revision();
        Ok(())
    }

    /// Puts `rows`, in order, on one osu! hitsound with an index each: `first`, `first + 1` and so
    /// on. Lanes an earlier pick made that are still empty and no row plays are hidden again, so
    /// trying sounds leaves no lanes behind. The number of rows left as they were, past index 99.
    pub fn assign_osu_sounds(
        &mut self,
        app: &mut Application,
        expected_map: &Path,
        rows: &[usize],
        (set, sound, first): (SampleSet, Hitsound, u32),
    ) -> Result<usize, String> {
        current_mapset(app, expected_map)?;
        let lanes: Vec<_> = rows.iter().zip(first..=MAX_OSU_INDEX).map(|(&row, index)| (row, drum_library::drum_osu_target(set, sound, index))).collect();
        let left = rows.len() - lanes.len();
        self.assign_lanes(app, expected_map, lanes)?;
        Ok(left)
    }

    pub(super) fn hide_unused_picked_lanes(&mut self, app: &mut Application, expected_map: &Path) {
        let Some(document) = app.document() else { return };
        let Some(kit) = self.kit_for(document) else { return };
        let lanes = document.composer.hitsounds().lanes();
        let played: HashSet<&SampleIdentity> =
            kit.preset.rows.iter().filter_map(|row| lane_for_key(row.lane.as_deref()?, lanes)).map(|i| &lanes[i].identity).collect();
        // Undo or Redo can bring a note back: its lane stays.
        let has_hits = |id: &SampleIdentity| document.composer.history.states().any(|hits| hits.moments().iter().any(|m| m.has_hit(id)));
        // A lane whose key changed got a sample of its own since: it stays too.
        let unused = |(map, id, key): &(PathBuf, SampleIdentity, String)| {
            map == expected_map && !played.contains(id) && lanes.iter().any(|lane| lane.identity == *id && lane_key(lane) == *key) && !has_hits(id)
        };
        let hide: Vec<SampleIdentity> = self.picked_lanes.iter().filter(|lane| unused(lane)).map(|(_, id, _)| id.clone()).collect();
        if hide.is_empty() {
            return;
        }
        self.picked_lanes.retain(|(map, id, _)| map != expected_map || !hide.contains(id));
        if let Some(document) = app.doc_session.document.as_mut() {
            document.composer.history.update_external(|hits| hide.iter().for_each(|lane| hits.set_lane_hidden(lane, true)));
        }
        app.bump_view_revision();
        self.sync_app(app);
    }

    pub fn set_midi_note(&mut self, app: &Application, expected_map: &Path, row_index: usize, midi_note: Option<u8>) -> Result<(), String> {
        let folder = current_mapset(app, expected_map)?.to_path_buf();
        let kit = self.kit_for_mut(expected_map, &folder).ok_or("Open a drum map first.")?;
        let row = kit.preset.rows.get_mut(row_index).ok_or("That drum row does not exist.")?;
        row.midi_note = midi_note.map(|n| n.min(127));
        self.bump_revision();
        Ok(())
    }

    pub fn set_row_choke_group(&mut self, app: &Application, expected_map: &Path, row_index: usize, choke_group: Option<u8>) -> Result<(), String> {
        let folder = current_mapset(app, expected_map)?.to_path_buf();
        let kit = self.kit_for_mut(expected_map, &folder).ok_or("Open a drum map first.")?;
        let row = kit.preset.rows.get_mut(row_index).ok_or("That drum row does not exist.")?;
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

    /// Update the selected row without changing its lane, snap or osu! hit volume.
    pub fn set_row_dynamics(
        &mut self,
        app: &mut Application,
        expected_map: &Path,
        row_index: usize,
        strength: Option<u8>,
        input_velocity: Option<[u8; 2]>,
    ) -> Result<(), String> {
        let folder = current_mapset(app, expected_map)?.to_path_buf();
        if strength.is_some_and(|v| !(1..=127).contains(&v)) || input_velocity.is_some_and(|[lo, hi]| lo == 0 || hi > 127 || lo > hi) {
            return Err("Choose a MIDI strength and ordered input range between 1 and 127.".into());
        }
        self.promote_to_per_diff(expected_map, &folder);
        let row = self.per_diff.get_mut(expected_map).and_then(|kit| kit.preset.rows.get_mut(row_index)).ok_or("That drum row does not exist.")?;
        row.strength = strength;
        row.input_velocity = input_velocity;
        self.persist_edit(app, expected_map);
        self.sync_app(app);
        self.bump_revision();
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
        let (groups, group_of) = crate::sound_groups::group_lanes_by_sound(&lane_refs, &|id| app.lane_clip(id), &hit_counts, true);
        let resolve_lane_idx = |key: &str| crate::drum_view_snapshot::resolve_row_lane_index(&lanes, model, key);
        let explicit_idxs: HashSet<usize> = kit.preset.rows.iter().filter_map(|row| row.lane.as_deref().and_then(resolve_lane_idx)).collect();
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

    fn toggle_row_mute(&mut self, app: &mut Application, expected_map: &Path, row_index: usize) -> Result<(), String> {
        let folder = current_mapset(app, expected_map)?.to_path_buf();
        let lanes = visible_lanes(app);
        let member_ids: Vec<SampleIdentity> = {
            let kit = self.kit_for_mut(expected_map, &folder).ok_or("Open a drum map first.")?;
            if row_index >= kit.preset.rows.len() {
                return Err("That drum row does not exist.".into());
            }
            let members_by_row = drum_library::row_member_lane_indices(app, &kit.preset, &lanes);
            members_by_row[row_index].iter().map(|&idx| lanes[idx].identity.clone()).collect()
        };
        let kit = self.kit_for_mut(expected_map, &folder).ok_or("Open a drum map first.")?;
        let row = kit.preset.rows.get_mut(row_index).ok_or("That drum row does not exist.")?;
        let currently_muted = if member_ids.is_empty() { row.muted } else { member_ids.iter().all(|id| app.is_muted(id)) };
        let next = !currently_muted;
        row.muted = next;
        for id in &member_ids {
            app.set_lane_muted(id, next);
        }
        self.bump_revision();
        Ok(())
    }

    pub fn apply_action_and_sync(&mut self, app: &mut Application, expected_map: &Path, action: DrumMapAction) -> Result<(), String> {
        self.library.ensure_loaded(app.data_root());
        let is_row_edit = matches!(
            action,
            DrumMapAction::AssignRow { .. }
                | DrumMapAction::AssignRows { .. }
                | DrumMapAction::SetMidiNote { .. }
                | DrumMapAction::MoveRow { .. }
                | DrumMapAction::AddRow
                | DrumMapAction::RemoveRows { .. }
                | DrumMapAction::RenameRow { .. }
                | DrumMapAction::SetInputNote { .. }
                | DrumMapAction::SetMidiChannel { .. }
                | DrumMapAction::SetSnapDivisor { .. }
                | DrumMapAction::ToggleRowMute { .. }
                | DrumMapAction::SetRowColor { .. }
        );
        let before = if is_row_edit { None } else { self.map_before(app) };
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
                    self.per_diff.insert(expected_map.to_path_buf(), Kit { preset, enabled: true, auto_detected: false });
                    self.bump_revision();
                } else {
                    self.load_builtin(app, expected_map, &name)?;
                }
                Ok(false)
            }
            DrumMapAction::SelectMap { id } => {
                if let Some(builtin_name) = parse_builtin_id(&id) {
                    self.apply_action_and_sync(app, expected_map, DrumMapAction::LoadBuiltin { name: builtin_name.to_string() })?;
                    return Ok(false);
                }
                current_mapset(app, expected_map)?;
                let mut preset = self.library.get(&id).cloned().ok_or("That drum map is no longer in the library.")?;
                let lanes = visible_lanes(app);
                bind_preset_lanes(&mut preset, &lanes);
                apply_persisted_mutes(app, &preset, &lanes);
                let enabled = self.kit_for(app.document().ok_or("Open a difficulty first.")?).is_none_or(|k| k.enabled);
                self.per_diff.insert(expected_map.to_path_buf(), Kit { preset, enabled, auto_detected: false });
                self.bump_revision();
                Ok(false)
            }
            DrumMapAction::NewMap => {
                current_mapset(app, expected_map)?;
                let mut preset = self.library.create_new(app.data_root(), app.drum_sound_choices())?;
                let lanes = visible_lanes(app);
                bind_preset_lanes(&mut preset, &lanes);
                self.per_diff.insert(expected_map.to_path_buf(), Kit { preset, enabled: true, auto_detected: false });
                self.bump_revision();
                Ok(false)
            }
            DrumMapAction::CopyActiveMap => {
                let folder = current_mapset(app, expected_map)?.to_path_buf();
                let source = self.kit_for_mut(expected_map, &folder).ok_or("Open a drum map first.")?.preset.clone();
                let mut preset = self.library.duplicate(app.data_root(), &source)?;
                let lanes = visible_lanes(app);
                bind_preset_lanes(&mut preset, &lanes);
                self.per_diff.insert(expected_map.to_path_buf(), Kit { preset, enabled: true, auto_detected: false });
                self.bump_revision();
                Ok(false)
            }
            DrumMapAction::RemoveMap { id } => {
                let folder = current_mapset(app, expected_map)?.to_path_buf();
                let was_active = self.kit_for_mut(expected_map, &folder).is_some_and(|k| k.preset.id == id);
                self.library.remove(app.data_root(), &id)?;
                if was_active {
                    if let Some(next_id) = self.library.first_id().map(str::to_owned) {
                        self.apply_action_and_sync(app, expected_map, DrumMapAction::SelectMap { id: next_id })?;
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
            DrumMapAction::AssignRows { lanes } => {
                for (row_index, lane_key) in lanes {
                    self.assign_row(app, expected_map, row_index, lane_key.as_deref())?;
                }
                Ok(true)
            }
            DrumMapAction::SetMidiNote { row_index, midi_note } => {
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
            DrumMapAction::MoveRow { from_index, to_index } => {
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
            DrumMapAction::RemoveRows { .. }
            | DrumMapAction::RenameRow { .. }
            | DrumMapAction::SetInputNote { .. }
            | DrumMapAction::SetMidiChannel { .. }
            | DrumMapAction::SetSnapDivisor { .. }
            | DrumMapAction::SetRowColor { .. } => {
                let folder = current_mapset(app, expected_map)?.to_path_buf();
                let kit = self.kit_for_mut(expected_map, &folder).ok_or("Open a drum map first.")?;
                match action {
                    DrumMapAction::RemoveRows { row_indexes } => drum_library::remove_rows(&mut kit.preset, &row_indexes)?,
                    DrumMapAction::RenameRow { row_index, name } => drum_library::rename_row(&mut kit.preset, row_index, &name)?,
                    DrumMapAction::SetInputNote { row_index, note } => drum_library::set_input_note(&mut kit.preset, row_index, note)?,
                    DrumMapAction::SetMidiChannel { row_index, channel } => drum_library::set_midi_channel(&mut kit.preset, row_index, channel)?,
                    DrumMapAction::SetSnapDivisor { row_index, divisor } => drum_library::set_snap_divisor(&mut kit.preset, row_index, divisor)?,
                    DrumMapAction::SetRowColor { row_index, color } => colors::set_row_color(&mut kit.preset, row_index, color.as_deref())?,
                    _ => unreachable!(),
                }
                self.bump_revision();
                Ok(true)
            }
            DrumMapAction::ToggleRowMute { row_index } => {
                self.toggle_row_mute(app, expected_map, row_index)?;
                Ok(true)
            }
            DrumMapAction::Preset(action) => self.preset_action_with_groups(app, expected_map, action),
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
        self.carry_colors(app, expected_map, before.as_ref());
        if edited {
            if is_row_edit && let Some(kit) = self.per_diff.get_mut(expected_map) {
                kit.auto_detected = false;
            }
            self.persist_edit(app, expected_map);
        } else {
            self.persist_per_diff(app);
        }
        self.sync_app(app);
        Ok(())
    }
}

use super::lane_moves::LaneMove;
use super::lane_plan::LanePlan;
use super::rebuild_parts::{Restrike, restrike};
use super::{Application, DrumMap, DrumView, Kit, RebuildKitItem, RebuildKitPreview, write_dawsudrum};
use dawsu_hitsounding::{
    Hitsounds, LaneSource,
    drums::{DrumViewRow, drum_rows, read_dawsudrum},
};
use std::collections::{BTreeMap, BTreeSet, HashSet};

pub(crate) type KitSteps = BTreeMap<u64, KitStep>;

/// The drum map before and after one Undo step.
pub(crate) struct KitStep {
    label: &'static str,
    full: Option<Box<super::full_kit::FullStep>>,
    before: Option<Kit>,
    after: Kit,
    puts: Puts,
    /// The rows that moved together with their hits.
    moves: Vec<LaneMove>,
}

impl KitStep {
    /// The rows that a recovery copy brought back with its hits.
    pub(super) fn restored(before: DrumMap, after: DrumMap, enabled: bool) -> Self {
        let moves = LaneMove::between(&before, &after);
        let kit = |preset| Kit { preset, enabled, auto_detected: false };
        Self { full: None, label: RESTORED, before: Some(kit(before)), after: kit(after), puts: Puts::Lanes, moves }
    }
}

impl crate::Document {
    /// Cleanup must leave the physical samples of reachable kits in place, even
    /// after their last hit is erased. A new edit can discard the redo branch.
    pub(crate) fn kit_files_for_cleanup(&self) -> BTreeSet<String> {
        let mut files = self.kit_files();
        if self.kit_steps.is_empty() {
            return files;
        }
        let history = &self.composer.history;
        let labels = history.steps();
        // states() lists the current state, then past and future stacks. Put the
        // committed states in edit order so each side uses its own folder lanes.
        let mut states: Vec<_> = history.states().skip(1).take(labels.len()).collect();
        states[history.position()..].reverse();
        states.insert(history.position(), history.document());
        for (index, label) in labels.into_iter().enumerate() {
            let key = history.evicted() + index as u64 + 1;
            let Some(step) = self.kit_steps.get(&key).filter(|step| step.label == label) else { continue };
            for (kit, state) in [(step.before.as_ref(), states[index]), (Some(&step.after), states[index + 1])] {
                let Some(kit) = kit.filter(|kit| super::is_full_kit(&kit.preset)) else { continue };
                // A numbered skin key or an alternate extension can resolve to a file.
                // Match the row backing, never the slot it is routed to.
                for row in drum_rows(Some(&kit.preset), state.lanes()) {
                    if let DrumViewRow::Instrument { lane, .. } = row
                        && let LaneSource::File(name) = &lane.source
                    {
                        files.insert(name.to_ascii_lowercase());
                    }
                }
            }
        }
        files
    }
}

/// What Undo and Redo of a step put back.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Puts {
    Kit,
    /// Only the rows' order and pieces.
    Layout,
    /// Only the lanes of the rows whose lane changed.
    Lanes,
}

const STEP: &str = "Rebuild drum map";
/// The step that puts the hits of a recovery copy in the opened difficulty.
pub(crate) const RESTORED: &str = "Restore recovery copy";

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum RebuildMode {
    #[default]
    Merge,
    Append,
    Replace,
}

#[derive(Default)]
pub struct RebuildChanges {
    pub added: Vec<String>,
    pub matched: Vec<String>,
    pub missing: Vec<String>,
    pub occupied: Vec<String>,
    pub ambiguous: Vec<String>,
}

impl DrumView {
    /// The MIDI notes of the drum map rows that have hits in the open difficulty.
    pub fn notes_with_hits(&self, app: &Application) -> HashSet<u8> {
        let Some(doc) = app.document() else { return HashSet::new() };
        let model = doc.composer.hitsounds();
        let used: HashSet<_> = model.moments().iter().flat_map(|m| m.hits()).collect();
        let rows = self.kit_for(doc).map_or(&[][..], |k| k.preset.rows.as_slice());
        rows.iter()
            .filter(|row| {
                let lane = row.lane.as_deref().and_then(|key| crate::drum_view_snapshot::resolve_row_lane_index(model.lanes(), model, key));
                lane.is_some_and(|i| used.contains(&model.lanes()[i].identity))
            })
            .filter_map(|row| row.midi_note)
            .collect()
    }

    pub fn review_rebuild(&self, app: &Application, preview: &RebuildKitPreview) -> RebuildChanges {
        let mut result = RebuildChanges::default();
        let Some(doc) = app.document() else { return result };
        let model = doc.composer.hitsounds();
        let used: HashSet<_> = model.moments().iter().flat_map(|m| m.hits()).collect();
        let rows = self.kit_for(doc).filter(|k| !k.auto_detected).map_or(&[][..], |k| k.preset.rows.as_slice());
        let items: Vec<_> = preview.groups.iter().flat_map(|g| &g.items).filter(|i| i.included).collect();
        let is_row = |id: &Option<String>| rows.iter().any(|r| Some(&r.id) == id.as_ref());
        for item in &items {
            let parts = item.zones.zones();
            if parts.len() > 1 || parts.iter().any(|zone| is_row(&zone.row)) {
                for zone in parts {
                    if is_row(&zone.row) { &mut result.matched } else { &mut result.added }.push(zone.name.clone());
                }
                continue;
            }
            let peers = rows.iter().filter(|r| r.midi_note == Some(item.midi_note));
            let exact = peers.clone().filter(|r| r.name.eq_ignore_ascii_case(&item.display_name)).count();
            if exact == 1 {
                result.matched.push(item.display_name.clone());
            } else if exact > 1 || peers.count() > 0 {
                result.ambiguous.push(item.display_name.clone());
            } else {
                result.added.push(item.display_name.clone());
            }
        }
        for row in rows {
            let same_name = |i: &RebuildKitItem| row.midi_note == Some(i.midi_note) && row.name.eq_ignore_ascii_case(&i.display_name);
            if items.iter().any(|i| same_name(i) || i.zones.zones().iter().any(|z| z.row.as_ref() == Some(&row.id))) {
                continue;
            }
            if row
                .lane
                .as_deref()
                .and_then(|key| crate::drum_view_snapshot::resolve_row_lane_index(model.lanes(), model, key))
                .is_some_and(|i| used.contains(&model.lanes()[i].identity))
            {
                result.occupied.push(row.name.clone());
            } else {
                result.missing.push(row.name.clone());
            }
        }
        result
    }
}

impl Application {
    pub(super) fn record_full_kit(&mut self, before: Option<Kit>, after: Kit, full: super::full_kit::FullStep, staged: Hitsounds) -> Result<(), String> {
        let step = KitStep { label: super::LOAD_KIT, before, after, full: Some(Box::new(full)), puts: Puts::Kit, moves: Vec::new() };
        self.push_kit_step(step, true, |hits| {
            *hits = staged;
            Ok(())
        })
    }

    /// An Undo step for a rebuilt drum map, with the hits that change their velocity with it.
    pub(super) fn record_kit_step(&mut self, before: Option<Kit>, after: Kit, restrikes: &[Restrike]) {
        let edit = |hits: &mut Hitsounds| {
            restrike(hits, restrikes);
            Ok(())
        };
        let _ = self.push_kit_step(KitStep { full: None, label: STEP, before, after, puts: Puts::Kit, moves: Vec::new() }, !restrikes.is_empty(), edit);
    }

    /// An Undo step for a new order or grouping of the drum rows. Undo puts back only these, so a
    /// row renamed or reassigned since keeps that.
    pub(super) fn record_layout_step(&mut self, label: &'static str, before: Kit, after: Kit) {
        let _ = self.push_kit_step(KitStep { full: None, label, before: Some(before), after, puts: Puts::Layout, moves: Vec::new() }, false, |_| Ok(()));
    }

    /// One Undo step for rows that go to other osu! hitsounds, with their hits. Undo puts back only
    /// these rows' lanes. When the hits can't move, nothing changes.
    pub(super) fn record_lane_step(&mut self, label: &'static str, before: Kit, after: Kit, plan: &LanePlan) -> Result<(), String> {
        let Some(doc) = self.doc_session.document.as_mut() else { return Err("Open a difficulty first.".into()) };
        let new = plan.new_lanes();
        // Undo keeps the lane numbers of the editor, so every state has the lanes. They are hidden
        // where they were not there.
        doc.composer.history.update_external(|hits| {
            for lane in &new {
                if hits.lane(lane).is_none() {
                    hits.ensure_virtual_lane(lane);
                    hits.set_lane_hidden(lane, true);
                }
            }
        });
        for lane in new {
            if !doc.composer.lanes.contains(&lane) {
                doc.composer.lanes.push(lane);
            }
        }
        // Rows that take no hits along are right in the session file at once.
        let moves = if plan.changes_hits() { LaneMove::between(&before.preset, &after.preset) } else { Vec::new() };
        let step = KitStep { full: None, label, before: Some(before), after, puts: Puts::Lanes, moves: moves.clone() };
        self.push_kit_step(step, plan.changes_hits(), |hits| plan.apply(hits))?;
        if let Some(doc) = self.doc_session.document.as_mut() {
            doc.unsaved_lanes.add(moves);
        }
        self.drop_moved_selection();
        Ok(())
    }

    /// Hits that moved to another lane are no longer selected.
    pub(crate) fn drop_moved_selection(&mut self) {
        let Some(doc) = self.doc_session.document.as_mut() else { return };
        let moments = doc.composer.history.document().moments();
        doc.composer.selected.retain(|hit| moments.get(hit.moment).is_some_and(|moment| moment.has_hit(&hit.lane)));
    }

    fn push_kit_step(&mut self, step: KitStep, affects_save: bool, edit: impl FnOnce(&mut Hitsounds) -> Result<(), String>) -> Result<(), String> {
        let Some(doc) = self.doc_session.document.as_mut() else { return Ok(()) };
        if step.before.as_ref().is_some_and(|k| k.preset == step.after.preset && k.enabled == step.after.enabled) {
            return Ok(());
        }
        let h = &mut doc.composer.history;
        if h.apply(step.label, affects_save, edit).is_err() {
            return Err("The hits could not move, so nothing was changed.".into());
        }
        let key = h.evicted() + h.position() as u64;
        doc.kit_steps.retain(|&step, _| step > h.evicted() && step < key);
        doc.slot_overwrite_history.remove(&key);
        doc.drum_history.remove(&key);
        doc.kit_steps.insert(key, step);
        Ok(())
    }

    pub(crate) fn restore_kit_step(&mut self, key: u64, redo: bool) {
        let (map, enabled_now) = self.saved_drum_map();
        let current = map.and_then(|json| read_dawsudrum(json).ok());
        let Some(doc) = self.doc_session.document.as_mut() else { return };
        let Some(step) = doc.kit_steps.get(&key) else { return };
        let index = key.saturating_sub(doc.composer.history.evicted() + 1) as usize;
        if doc.composer.history.steps().get(index).copied() != Some(step.label) {
            return;
        }
        if let Some(full) = &step.full {
            let kit = if redo { Some(step.after.clone()) } else { step.before.clone() };
            let state = full.state(redo, &mut self.shell.preferences.drum_row_defaults, &doc.full_kit);
            self.restore_full_kit(state, kit);
            return;
        }
        // Moving hits tracks the kit id across renames. For an arrangement imported maps
        // can share an id, so the name still tells them apart.
        let other_map = |map: &DrumMap| match step.puts {
            Puts::Lanes => map.id != step.after.preset.id,
            _ => map.name != step.after.preset.name,
        };
        if step.puts != Puts::Kit && current.as_ref().is_some_and(other_map) {
            return;
        }
        let mut kit = if redo { Some(step.after.clone()) } else { step.before.clone() };
        if step.puts != Puts::Kit
            && let (Some(kit), Some(current)) = (&mut kit, current)
        {
            let left = if redo { step.before.as_ref() } else { Some(&step.after) };
            kit.preset = match left.filter(|_| step.puts == Puts::Lanes) {
                Some(left) => with_lanes_of(current, &kit.preset, &left.preset),
                None => arranged_as(current, &kit.preset),
            };
            kit.auto_detected = false;
            // Undoing an arrangement never switches between Hitsounds and Drums.
            kit.enabled = enabled_now.unwrap_or(kit.enabled);
        }
        let json = kit.as_ref().and_then(|k| write_dawsudrum(&k.preset).ok());
        let enabled = kit.as_ref().map(|k| k.enabled);
        let moves = step.moves.iter().map(|step| if redo { step.clone() } else { step.back() }).collect();
        doc.unsaved_lanes.add(moves);
        doc.restored_kit = Some(kit);
        self.set_saved_drum_map(json, enabled);
    }
}

/// `map` with the lanes `like` has, for the rows whose lane is another one in `left`.
fn with_lanes_of(mut map: DrumMap, like: &DrumMap, left: &DrumMap) -> DrumMap {
    for row in &mut map.rows {
        let lane_in = |map: &DrumMap| map.rows.iter().find(|r| r.id == row.id).map(|r| r.lane.clone());
        if let (Some(lane), Some(old)) = (lane_in(like), lane_in(left))
            && lane != old
        {
            row.lane = lane;
        }
    }
    map
}

/// `map` with its rows in the order and pieces `like` has them; rows `like` lacks go last.
fn arranged_as(mut map: DrumMap, like: &DrumMap) -> DrumMap {
    let place = |id: &str| like.rows.iter().position(|r| r.id == id);
    map.rows.sort_by_key(|row| place(&row.id).unwrap_or(usize::MAX));
    for row in &mut map.rows {
        if let Some(i) = place(&row.id) {
            row.piece.clone_from(&like.rows[i].piece);
        }
    }
    map
}

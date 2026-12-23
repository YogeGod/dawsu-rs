use super::rebuild_parts::{Restrike, restrike};
use super::{Application, DrumMap, DrumView, Kit, RebuildKitItem, RebuildKitPreview, write_dawsudrum};
use dawsu_hitsounding::drums::read_dawsudrum;
use std::collections::{BTreeMap, HashSet};

pub(crate) type KitSteps = BTreeMap<u64, KitStep>;

/// The drum map before and after one Undo step.
pub(crate) struct KitStep {
    label: &'static str,
    before: Option<Kit>,
    after: Kit,
    /// Only the rows' order and pieces changed.
    layout_only: bool,
}

const STEP: &str = "Rebuild drum map";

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
    /// Called when the selection changes, never during timeline painting.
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
    /// An Undo step for a rebuilt drum map, with the hits that change their velocity with it.
    pub(super) fn record_kit_step(&mut self, before: Option<Kit>, after: Kit, restrikes: &[Restrike]) {
        self.push_kit_step(KitStep { label: STEP, before, after, layout_only: false }, restrikes);
    }

    /// An Undo step for a new order or grouping of the drum rows. Undo puts back only these, so a
    /// row renamed or reassigned since keeps that.
    pub(super) fn record_layout_step(&mut self, label: &'static str, before: Kit, after: Kit) {
        self.push_kit_step(KitStep { label, before: Some(before), after, layout_only: true }, &[]);
    }

    fn push_kit_step(&mut self, step: KitStep, restrikes: &[Restrike]) {
        let Some(doc) = self.doc_session.document.as_mut() else { return };
        if step.before.as_ref().is_some_and(|k| k.preset == step.after.preset && k.enabled == step.after.enabled) {
            return;
        }
        let h = &mut doc.composer.history;
        let edit = |hits: &mut dawsu_hitsounding::Hitsounds| {
            restrike(hits, restrikes);
            Ok(())
        };
        if h.apply::<(), ()>(step.label, !restrikes.is_empty(), edit).is_err() {
            return;
        }
        let key = h.evicted() + h.position() as u64;
        doc.kit_steps.retain(|&step, _| step > h.evicted() && step < key);
        doc.slot_overwrite_history.remove(&key);
        doc.drum_history.remove(&key);
        doc.kit_steps.insert(key, step);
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
        // An arrangement belongs to its own drum map. Imported maps can have the same ids, so the
        // name tells them apart.
        let other_map = |map: &DrumMap| map.name != step.after.preset.name;
        if step.layout_only && current.as_ref().is_some_and(other_map) {
            return;
        }
        let mut kit = if redo { Some(step.after.clone()) } else { step.before.clone() };
        if step.layout_only
            && let (Some(kit), Some(current)) = (&mut kit, current)
        {
            kit.preset = arranged_as(current, &kit.preset);
            kit.auto_detected = false;
            // Undoing an arrangement never switches between Hitsounds and Drums.
            kit.enabled = enabled_now.unwrap_or(kit.enabled);
        }
        let json = kit.as_ref().and_then(|k| write_dawsudrum(&k.preset).ok());
        let enabled = kit.as_ref().map(|k| k.enabled);
        doc.restored_kit = Some(kit);
        self.set_saved_drum_map(json, enabled);
    }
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

use super::{Application, DrumView, Kit, RebuildKitPreview, write_dawsudrum};
use std::collections::{BTreeMap, HashSet};

pub(crate) type KitSteps = BTreeMap<u64, (Option<Kit>, Kit)>;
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
        for item in &items {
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
            if items.iter().any(|i| row.midi_note == Some(i.midi_note) && row.name.eq_ignore_ascii_case(&i.display_name)) {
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
    pub(super) fn record_kit_step(&mut self, before: Option<Kit>, after: Kit) {
        let Some(doc) = self.doc_session.document.as_mut() else { return };
        if before.as_ref().is_some_and(|k| k.preset == after.preset && k.enabled == after.enabled) {
            return;
        }
        let h = &mut doc.composer.history;
        if h.apply::<(), ()>(STEP, false, |_| Ok(())).is_err() {
            return;
        }
        let key = h.evicted() + h.position() as u64;
        doc.kit_steps.retain(|&step, _| step > h.evicted() && step < key);
        doc.slot_overwrite_history.remove(&key);
        doc.drum_history.remove(&key);
        doc.kit_steps.insert(key, (before, after));
    }

    pub(crate) fn restore_kit_step(&mut self, key: u64, redo: bool) {
        let Some(doc) = self.doc_session.document.as_mut() else { return };
        let Some((before, after)) = doc.kit_steps.get(&key) else { return };
        let index = key.saturating_sub(doc.composer.history.evicted() + 1) as usize;
        if doc.composer.history.steps().get(index).copied() != Some(STEP) {
            return;
        }
        let kit = if redo { Some(after.clone()) } else { before.clone() };
        let json = kit.as_ref().and_then(|k| write_dawsudrum(&k.preset).ok());
        let enabled = kit.as_ref().map(|k| k.enabled);
        doc.restored_kit = Some(kit);
        self.set_saved_drum_map(json, enabled);
    }
}

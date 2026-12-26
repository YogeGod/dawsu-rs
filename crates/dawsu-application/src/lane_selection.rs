//! The lanes picked on the lane headers with Click, Ctrl-click and Shift-click, independent of the
//! hit selection. "Selected lanes" volume edits use the overlap of the two.
//!
//! Lanes are kept by their slot identity (as `active_lane_slot` does), so a lane stays selected
//! when its sample is replaced. `selected_lanes` filters on read: a hidden (removed) lane drops
//! out, and comes back selected when an undo shows it again, with no hook on any history move.

use crate::Application;
use dawsu_foundation::SampleIdentity;

/// How a lane header was clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaneClick {
    /// Plain click: only these lanes, and the first becomes the active lane.
    Plain,
    /// Ctrl/Cmd-click: add these lanes (the first becomes active), or take them out when all are
    /// selected already (the active lane stays).
    Toggle,
    /// Shift-click: every shown lane from the anchor (the last plain or Ctrl click) to this one.
    Range,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct LaneSelection {
    slots: Vec<SampleIdentity>,
    /// The lanes of the row that was clicked last without Shift.
    anchor: Vec<SampleIdentity>,
}

impl Application {
    /// The slot a shown lane stands for: its logical lane when its sample was replaced.
    fn slot_of(&self, lane: &SampleIdentity) -> Option<SampleIdentity> {
        let hits = self.document()?.composer.hitsounds();
        Some(hits.lane_slot(lane).unwrap_or(lane).clone())
    }

    /// The lane shown for `slot` now, if it is shown (the test `restore_active_lane` uses).
    fn shown_lane(&self, slot: &SampleIdentity) -> Option<SampleIdentity> {
        let composer = &self.document()?.composer;
        let hits = composer.hitsounds();
        let lane = hits.lane_slots().find_map(|(source, logical)| (logical == slot).then_some(source)).unwrap_or(slot);
        let visible = !hits.is_lane_hidden(lane) && !hits.lane_slots().any(|(_, logical)| logical == lane) && !crate::sound_groups::is_slider_identity(lane);
        (visible && composer.lanes.contains(lane)).then(|| lane.clone())
    }

    fn activate_lane(&mut self, lane: &SampleIdentity) {
        if let Some(row) = self.document().and_then(|d| d.composer.lanes.iter().position(|l| l == lane)) {
            self.set_active_lane(row);
        }
    }

    /// Applies a header click on a row standing for `members` (one lane, or a folded family's or a
    /// drum's lanes). `shown` is every visible lane in header order, which Shift-click spans.
    pub fn select_lane(&mut self, members: &[SampleIdentity], click: LaneClick, shown: &[SampleIdentity]) {
        let slots: Vec<SampleIdentity> = members.iter().filter_map(|lane| self.slot_of(lane)).collect();
        let Some(first) = members.first() else { return };
        let anchor: Vec<_> = self.editor_view.lane_selection.anchor.iter().filter_map(|slot| self.shown_lane(slot)).collect();
        let mut selection = std::mem::take(&mut self.editor_view.lane_selection);
        match click {
            LaneClick::Range if !anchor.is_empty() => {
                let ends = members.iter().chain(&anchor).filter_map(|lane| shown.iter().position(|l| l == lane));
                if let (Some(lo), Some(hi)) = (ends.clone().min(), ends.max()) {
                    selection.slots = shown[lo..=hi].iter().filter_map(|lane| self.slot_of(lane)).collect();
                }
            }
            LaneClick::Toggle if slots.iter().all(|slot| selection.slots.contains(slot)) => {
                selection.slots.retain(|slot| !slots.contains(slot));
                self.editor_view.lane_selection = selection;
                self.bump_view_revision();
                return;
            }
            LaneClick::Toggle => {
                selection.slots.extend(slots.iter().filter(|slot| !selection.slots.contains(slot)).cloned().collect::<Vec<_>>());
                selection.anchor = slots;
            }
            // Plain, or Shift with no anchor yet.
            _ => {
                selection.slots = slots.clone();
                selection.anchor = slots;
            }
        }
        self.editor_view.lane_selection = selection;
        self.activate_lane(first);
        self.bump_view_revision();
    }

    /// The selected lanes shown now, in lane order. Hidden (removed) lanes are left out.
    pub fn selected_lanes(&self) -> Vec<SampleIdentity> {
        let Some(document) = self.document() else { return Vec::new() };
        let shown: Vec<SampleIdentity> = self.editor_view.lane_selection.slots.iter().filter_map(|slot| self.shown_lane(slot)).collect();
        document.composer.lanes.iter().filter(|lane| shown.contains(lane)).cloned().collect()
    }

    /// Whether `lane` (as shown) is one of the selected lanes.
    pub fn is_lane_selected(&self, lane: &SampleIdentity) -> bool {
        self.slot_of(lane).is_some_and(|slot| self.editor_view.lane_selection.slots.contains(&slot) && self.shown_lane(&slot).as_ref() == Some(lane))
    }

    /// The selected lanes' slots, as the "Selected lanes" volume scope takes them
    /// (`SelectionVolumeScope::SelectedLanes`). Empty when no lane is selected.
    pub fn selected_lane_slots(&self) -> std::collections::BTreeSet<SampleIdentity> {
        self.selected_lanes().iter().filter_map(|lane| self.slot_of(lane)).collect()
    }

    /// Drops lanes that no longer exist after an in-place reload and syncs `SelectionVolumeScope`.
    pub(crate) fn reconcile_selection_after_reload(&mut self) {
        let mut selection = std::mem::take(&mut self.editor_view.lane_selection);
        selection.slots.retain(|slot| self.shown_lane(slot).is_some());
        selection.anchor.retain(|slot| self.shown_lane(slot).is_some());
        if selection.anchor.is_empty() {
            selection.anchor.extend(selection.slots.first().cloned());
        }
        self.editor_view.lane_selection = selection;
        if matches!(self.editor_view.selection_volume_scope, crate::SelectionVolumeScope::SelectedLanes(_)) {
            let surviving = self.selected_lane_slots();
            self.editor_view.selection_volume_scope =
                if surviving.is_empty() { crate::SelectionVolumeScope::SelectedHits } else { crate::SelectionVolumeScope::SelectedLanes(surviving) };
        }
    }

    /// Forgets the lane selection (another map opened, or the map closed).
    pub(crate) fn clear_lane_selection(&mut self) {
        self.editor_view.lane_selection = LaneSelection::default();
    }
}

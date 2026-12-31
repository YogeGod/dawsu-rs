//! Which lanes wait in Add lane instead of showing a row.
use super::{Hitsounds, Moment, SampleIdentity};
use std::borrow::Borrow;
use std::cmp::Ordering;
use std::collections::BTreeSet;

/// A hidden lane by its visibility key. Only the key counts when two are compared: who hid the
/// lane makes no difference to what the hitsounds are.
#[derive(Debug, Clone)]
pub(crate) struct HiddenLane {
    key: SampleIdentity,
    /// The mapper deleted the row. False when dawsu! hid it, or when nothing tells.
    by_hand: bool,
}

impl PartialEq for HiddenLane {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
    }
}

impl Eq for HiddenLane {}

impl PartialOrd for HiddenLane {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for HiddenLane {
    fn cmp(&self, other: &Self) -> Ordering {
        self.key.cmp(&other.key)
    }
}

impl Borrow<SampleIdentity> for HiddenLane {
    fn borrow(&self) -> &SampleIdentity {
        &self.key
    }
}

/// How `hidden_lanes` names a lane that does not play in another one's place.
fn own_visibility_key(lane: &SampleIdentity) -> SampleIdentity {
    match lane {
        SampleIdentity::File(name) => SampleIdentity::File(name.replace('\\', "/").to_ascii_lowercase()),
        _ => lane.clone(),
    }
}

impl Hitsounds {
    pub(crate) fn visibility_key(&self, lane: &SampleIdentity) -> SampleIdentity {
        own_visibility_key(self.lane_slot(lane).unwrap_or(lane))
    }

    pub fn is_lane_hidden(&self, lane: &SampleIdentity) -> bool {
        !self.hidden_lanes.is_empty() && self.hidden_lanes.contains(&self.visibility_key(lane))
    }

    /// Whether the mapper chose to hide this lane. Undo and Redo carry it along.
    pub fn is_lane_hidden_by_hand(&self, lane: &SampleIdentity) -> bool {
        self.hidden_lanes.get(&self.visibility_key(lane)).is_some_and(|hidden| hidden.by_hand)
    }

    pub fn hidden_lanes(&self) -> impl Iterator<Item = &SampleIdentity> {
        self.hidden_lanes.iter().map(|hidden| &hidden.key)
    }

    /// Shows or hides a lane. One the mapper already hid stays hidden by hand.
    pub fn set_lane_hidden(&mut self, lane: &SampleIdentity, hidden: bool) {
        let key = self.visibility_key(lane);
        if hidden {
            self.hidden_lanes.insert(HiddenLane { key, by_hand: false });
        } else {
            self.hidden_lanes.remove(&key);
        }
    }

    /// Hides a lane because the mapper asked for it.
    pub fn hide_lane_by_hand(&mut self, lane: &SampleIdentity) {
        let key = self.visibility_key(lane);
        self.hidden_lanes.replace(HiddenLane { key, by_hand: true });
    }

    /// A saved hide only applies to empty lanes. Hits in the map may have come back by discarding
    /// an edit or from another mapper's changes. A sound that plays in the place of another lane
    /// stays marked: it hides again when that lane gets its next sound.
    pub fn restore_hidden_lanes(&mut self, lanes: impl IntoIterator<Item = SampleIdentity>) {
        let occupied: BTreeSet<_> = self.moments.iter().flat_map(Moment::hits).map(|lane| self.visibility_key(lane)).collect();
        let key = |lane: SampleIdentity| match self.lane_slot(&lane) {
            Some(_) => Some(own_visibility_key(&lane)),
            None => Some(self.visibility_key(&lane)).filter(|slot| !occupied.contains(slot)),
        };
        self.hidden_lanes = lanes
            .into_iter()
            .filter_map(key)
            .map(|key| HiddenLane { by_hand: self.hidden_lanes.get(&key).is_some_and(|hidden| hidden.by_hand), key })
            .collect();
    }
}

#[cfg(test)]
#[path = "../../../../tests/crates/dawsu-hitsounding/unit/model/visibility.rs"]
mod tests;

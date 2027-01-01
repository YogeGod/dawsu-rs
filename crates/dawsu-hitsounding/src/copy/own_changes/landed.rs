//! What stays the mapper's after an Export that keeps hits without a match.

use super::{OwnChanges, numbers, spot};
use crate::model::Place;
use dawsu_osu_format::OsuFile;
use std::collections::BTreeSet;

impl OwnChanges {
    /// Takes out the places of the difficulty `now` that a hit of the open difficulty landed on.
    pub fn forget_places(&mut self, now: &OsuFile, landed: impl Iterator<Item = Place>) {
        let numbers = numbers(now);
        let landed: BTreeSet<_> = landed.filter_map(|place| spot(&numbers, place)).collect();
        self.0.retain(|spot, _| !landed.contains(spot));
    }
}

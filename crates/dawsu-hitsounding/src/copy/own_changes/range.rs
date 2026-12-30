//! The changes of the mapper in and outside one section of the song (`CopyOptions::range`).

use super::super::range::{Section, body_in_range, in_range};
use super::{Change, OwnChanges, Parts, numbers, spot};
use crate::decompile::{Decompiled, decompile};
use dawsu_osu_format::OsuFile;
use std::collections::{BTreeMap, BTreeSet};

impl OwnChanges {
    /// The changes in `range` and the others, for the difficulty `now` that they are of. Each part of
    /// an object counts at the time it plays, and a slide only when all of it is in the range. A change
    /// of an object that is not in `now` is outside.
    pub fn split_range(self, now: &OsuFile, range: Section) -> (OwnChanges, OwnChanges) {
        if self.is_empty() {
            return (self, OwnChanges::default());
        }
        // Without the files of the folder: only the times count.
        let Decompiled::Done(hits) = decompile(now, &[], &|| false, &mut |_, _| {}) else { return (OwnChanges::default(), self) };
        let numbers = numbers(now);
        let inside: BTreeSet<_> = hits.moments().iter().filter(|m| in_range(range, m.time().ms())).filter_map(|m| spot(&numbers, m.place())).collect();
        let slides: BTreeMap<_, _> = hits.bodies().iter().filter_map(|b| Some((*numbers.get(&b.object())?, body_in_range(range, b)))).collect();
        let slide = Parts::BODY_SOUNDS.with(Parts::BODY_VOLUME);
        let (mut within, mut outside) = (OwnChanges::default(), OwnChanges::default());
        for (spot, change) in self.0 {
            let hit_inside = inside.contains(&spot);
            let slide_inside = slides.get(&spot.0).copied().unwrap_or(hit_inside);
            for (parts, is_inside) in [(Parts::HIT, hit_inside), (slide, slide_inside)] {
                let part = Change { parts: change.parts.and(parts), fresh: change.fresh.and(parts), new: change.new };
                if !part.parts.is_empty() {
                    (if is_inside { &mut within } else { &mut outside }).add(spot, part);
                }
            }
        }
        (within, outside)
    }

    /// Adds the changes that [`Self::split_range`] took out, to save all of them for the next Export.
    pub fn merge_outside(&mut self, outside: OwnChanges) {
        for (spot, change) in outside.0 {
            self.add(spot, change);
        }
    }

    pub(super) fn add(&mut self, spot: super::Spot, change: Change) {
        let both = self.0.entry(spot).or_default();
        *both = Change { parts: both.parts.with(change.parts), fresh: both.fresh.with(change.fresh), new: both.new || change.new };
    }
}

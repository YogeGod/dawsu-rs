//! Rows that went to another lane together with hits that are not saved yet. The session file is
//! written at once and the hits only with Save, so until then it has these rows on the lanes that
//! the hits in the map are on.

use super::layout_history::{KitStep, RESTORED};
use crate::Document;
use dawsu_hitsounding::drums::{DrumMap, read_dawsudrum, write_dawsudrum};
use serde::{Deserialize, Serialize};

/// One row that went from one lane to another. A recovery copy keeps it, too.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct LaneMove {
    /// The ids of the drum map and the row.
    kit: String,
    row: String,
    from: Option<String>,
    to: Option<String>,
}

impl LaneMove {
    pub(super) fn between(before: &DrumMap, after: &DrumMap) -> Vec<Self> {
        let moved = before.rows.iter().filter_map(|old| {
            let new = after.rows.iter().find(|new| new.id == old.id && new.lane != old.lane)?;
            Some(Self { kit: after.id.clone(), row: old.id.clone(), from: old.lane.clone(), to: new.lane.clone() })
        });
        moved.collect()
    }

    pub(super) fn back(&self) -> Self {
        Self { from: self.to.clone(), to: self.from.clone(), ..self.clone() }
    }

    /// False when the row is gone or was put on another lane by hand: that stays.
    fn carry_out(&self, map: &mut DrumMap) -> bool {
        if map.id != self.kit {
            return false;
        }
        let row = map.rows.iter_mut().find(|row| row.id == self.row && row.lane == self.from);
        row.map(|row| row.lane.clone_from(&self.to)).is_some()
    }
}

/// The moves since the last Save, oldest first.
#[derive(Default)]
pub(crate) struct UnsavedLanes {
    moves: Vec<LaneMove>,
    /// How many of them the running Save writes.
    sent: usize,
}

impl UnsavedLanes {
    pub(crate) fn moves(&self) -> &[LaneMove] {
        &self.moves
    }

    pub(super) fn add(&mut self, moves: Vec<LaneMove>) {
        // Undo of the last ones leaves nothing to remember.
        if let Some(start) = self.moves.len().checked_sub(moves.len()).filter(|start| *start >= self.sent)
            && self.moves[start..].iter().zip(&moves).all(|(last, new)| *last == new.back())
        {
            self.moves.truncate(start);
        } else {
            self.moves.extend(moves);
        }
    }

    pub(crate) fn save_starts(&mut self) {
        self.sent = self.moves.len();
    }

    /// A preview, cancellation or failed write leaves every move on the editor side of Save.
    pub(crate) fn save_stopped(&mut self) {
        let sent = std::mem::take(&mut self.sent);
        if sent > 0 && sent < self.moves.len() {
            let later = self.moves.split_off(sent);
            self.add(later);
        }
    }

    /// The saved hits still have their old lane keys. Keep their colours, while taking new
    /// colour edits on unrelated lanes from the editor as usual.
    pub(crate) fn keep_saved_colors(&self, colors: &mut Option<Vec<crate::project::ProjectHitColor>>, saved: Option<&[crate::project::ProjectHitColor]>) {
        if self.moves.is_empty() || (colors.is_none() && saved.is_none()) {
            return;
        }
        let keys = self.moves.iter().flat_map(|m| [m.from.as_deref(), m.to.as_deref()]).flatten();
        let mut affected = std::collections::BTreeSet::new();
        for key in keys {
            if let Some(lane) = dawsu_hitsounding::drums::DrumFamily::osu_lane_of_key(key) {
                affected.insert(crate::project::lane_key(&lane));
            } else if let Some(name) = key.strip_prefix("BeatmapFile|") {
                affected.insert(crate::project::lane_key(&dawsu_foundation::SampleIdentity::File(name.into())));
            }
        }
        let mut kept = colors.take().unwrap_or_default();
        kept.retain(|c| !affected.contains(&c.lane));
        kept.extend(saved.unwrap_or_default().iter().filter(|c| affected.contains(&c.lane)).cloned());
        *colors = crate::colors::sorted_hit_colors(kept);
    }

    /// The map has the hits that Save was given. What moved since then still waits.
    pub(crate) fn save_wrote(&mut self) {
        self.moves.drain(..self.sent.min(self.moves.len()));
        self.sent = 0;
    }

    /// The hits are those of the map on disk.
    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }

    /// The drum map `now` with the lanes that belong to the hits on disk.
    pub(crate) fn as_on_disk(&self, now: Option<&str>) -> Option<String> {
        let now = now?;
        let earlier = || {
            let mut map = (!self.moves.is_empty()).then(|| read_dawsudrum(now).ok()).flatten()?;
            let mut changed = false;
            for step in self.moves.iter().rev() {
                changed |= step.back().carry_out(&mut map);
            }
            changed.then(|| write_dawsudrum(&map).ok()).flatten()
        };
        Some(earlier().unwrap_or_else(|| now.to_owned()))
    }

    /// A recovery copy has put its hits in `document`: the rows go to their lanes. Undo of the
    /// restored hits takes the rows back, too.
    pub(crate) fn restore(document: &mut Document, moves: &[LaneMove]) {
        if moves.is_empty() {
            return;
        }
        let Some(before) = document.drum_map_json.as_deref().and_then(|json| read_dawsudrum(json).ok()) else { return };
        let mut after = before.clone();
        let done: Vec<LaneMove> = moves.iter().filter(|step| step.carry_out(&mut after)).cloned().collect();
        let Ok(json) = write_dawsudrum(&after) else { return };
        if done.is_empty() {
            return;
        }
        document.drum_map_json = Some(json);
        let history = &document.composer.history;
        if history.steps().last() == Some(&RESTORED) {
            let step = KitStep::restored(before, after, document.drum_view_enabled.unwrap_or(true));
            document.kit_steps.insert(history.evicted() + history.position() as u64, step);
        }
        document.unsaved_lanes.moves = done;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_hitsounding::drums::BUILTIN_DRUM_MAPS;

    fn map(lanes: [&str; 2]) -> DrumMap {
        let mut map = read_dawsudrum(BUILTIN_DRUM_MAPS[0].1).unwrap();
        map.rows.truncate(2);
        for (row, lane) in map.rows.iter_mut().zip(lanes) {
            row.lane = Some(lane.into());
        }
        map
    }

    fn lanes_on_disk(unsaved: &UnsavedLanes, now: &DrumMap) -> Vec<String> {
        let json = unsaved.as_on_disk(Some(&write_dawsudrum(now).unwrap())).unwrap();
        read_dawsudrum(&json).unwrap().rows.into_iter().map(|row| row.lane.unwrap()).collect()
    }

    const A: &str = "Skin|soft-hitclap";
    const B: &str = "Skin|drum-hitnormal";
    const C: &str = "Skin|soft-hitfinish";

    #[test]
    fn a_swap_goes_back_and_a_lane_picked_since_or_another_drum_map_stays() {
        let (before, after) = (map([A, B]), map([B, A]));
        let mut unsaved = UnsavedLanes::default();
        unsaved.add(LaneMove::between(&before, &after));
        assert_eq!(lanes_on_disk(&unsaved, &after), [A, B]);
        assert_eq!(lanes_on_disk(&unsaved, &map([C, A])), [C, B]);
        let other = DrumMap { id: "aaaaaaaa-0000-4000-8000-000000000009".into(), ..after.clone() };
        assert_eq!(lanes_on_disk(&unsaved, &other), [B, A]);
        assert_eq!(unsaved.as_on_disk(None), None);
        assert_eq!(unsaved.as_on_disk(Some("{")).as_deref(), Some("{"), "what can't be read stays as it is");
    }

    #[test]
    fn undo_while_a_save_runs_waits_for_the_next_save() {
        let (before, after) = (map([A, B]), map([C, B]));
        let there = LaneMove::between(&before, &after);
        let back: Vec<_> = there.iter().map(LaneMove::back).collect();
        let mut unsaved = UnsavedLanes::default();
        unsaved.add(there.clone());
        unsaved.save_starts();
        unsaved.add(back.clone());
        assert_eq!(lanes_on_disk(&unsaved, &before), [A, B], "the Save has not written yet");
        unsaved.save_wrote();
        assert_eq!(unsaved.moves(), back);
        assert_eq!(lanes_on_disk(&unsaved, &before), [C, B], "the map has the moved hits");
        unsaved.add(there);
        assert!(unsaved.moves().is_empty());
    }
}

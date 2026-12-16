//! A drag can replace every selected moment ID. Keep the two sides of just those
//! gestures, without adding selection changes to the document's undo history.
use super::{EditHistory, HitKey, Hitsounds, Selection};
use std::collections::BTreeMap;

type Picks = (Vec<HitKey>, Option<HitKey>);

#[derive(Default)]
pub(super) struct MoveSelection {
    start: Option<Picks>,
    moves: BTreeMap<u64, (Picks, Picks)>,
}

impl MoveSelection {
    pub fn begin(&mut self, label: &str, selected: &Selection<HitKey>) {
        self.start = (label == "Move").then(|| selected.snapshot());
    }

    pub fn cancel(&mut self) {
        self.start = None;
    }

    pub fn commit(&mut self, history: &EditHistory<Hitsounds>, previous: u64, selected: &Selection<HitKey>) {
        if history.is_transaction_open() {
            return;
        }
        let start = self.start.take();
        if previous == history.evicted() + history.position() as u64 {
            return;
        }
        // A new edit discards redo. Positions include evicted steps so an old move
        // can't be mistaken for another after the undo stack fills up.
        self.moves.retain(|&step, _| step >= history.evicted() && step < previous);
        if let Some(before) = start
            && !before.0.is_empty()
            && !selected.is_empty()
        {
            self.moves.insert(previous, (before, selected.snapshot()));
        }
    }

    pub fn follow(&self, history: &EditHistory<Hitsounds>, selected: &mut Selection<HitKey>, redo: bool) {
        let index = history.position() - usize::from(redo);
        let Some((before, after)) = self.moves.get(&(history.evicted() + index as u64)) else { return };
        // Non-tool edits can also replace a redo branch at this position.
        if history.steps()[index] != "Move" {
            return;
        }
        let (from, to) = if redo { (before, after) } else { (after, before) };
        // Respect a different selection or primary made after the drag.
        if selected.primary() == from.1.as_ref() && selected.len() == from.0.len() && from.0.iter().all(|key| selected.contains(key)) {
            selected.restore(to.clone());
        }
    }
}

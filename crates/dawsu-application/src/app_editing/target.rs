use crate::drum_editing::pass_to_composer;
use dawsu_editor::tools::{PointerInput, PointerSurface, ToolTarget};
use dawsu_editor_composer::{Composer, HitKey};
use dawsu_foundation::{SampleIdentity, SongTime};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ops::RangeInclusive;

pub(super) struct SamplesRowTarget<'a> {
    composer: &'a mut Composer,
    vis: Vec<usize>,
    row_to_coord: HashMap<usize, usize>,
}

impl<'a> SamplesRowTarget<'a> {
    /// Without visible rows nothing can be hit or drawn; hidden lanes never stand in.
    pub(super) fn new(composer: &'a mut Composer, visible_rows: &[usize]) -> Self {
        let mut seen = HashSet::new();
        let vis: Vec<usize> = visible_rows.iter().copied().filter(|&r| r < composer.lanes.len() && seen.insert(r)).collect();
        let row_to_coord = vis.iter().enumerate().map(|(coord, &raw)| (raw, coord)).collect();
        Self { composer, vis, row_to_coord }
    }

    pub(super) fn translate_pointer(&self, mut input: PointerInput) -> PointerInput {
        if input.surface == PointerSurface::Grid {
            input.row = usize::try_from(input.row).ok().and_then(|r| self.row_to_coord.get(&r).copied()).map_or(-1, |c| c as i32);
        }
        input
    }

    /// The lanes that the rows show: a folded layer is on the row of its main lane.
    fn lanes_on_rows(&self, rows: RangeInclusive<i32>) -> HashSet<SampleIdentity> {
        let composer = &*self.composer;
        let on = |lane: &&SampleIdentity| {
            let shown_on = composer.folded.get(*lane).unwrap_or(lane);
            let coord = composer.lanes.iter().position(|l| l == shown_on).and_then(|raw| self.row_to_coord.get(&raw));
            coord.is_some_and(|&coord| rows.contains(&(coord as i32)))
        };
        composer.lanes.iter().filter(on).cloned().collect()
    }
}

impl ToolTarget for SamplesRowTarget<'_> {
    type Item = HitKey;

    fn hit_test(&self, at: &PointerInput) -> Option<HitKey> {
        let coord = usize::try_from(at.row).ok()?;
        let raw = *self.vis.get(coord)?;
        let composer = &*self.composer;
        let main = composer.lanes.get(raw)?;
        // The row also shows the hits of its folded layers. Of two that are equally near, the main lane's counts.
        let layers = (0..composer.lanes.len()).filter(|&row| composer.folded.get(&composer.lanes[row]) == Some(main));
        let hits = std::iter::once(raw).chain(layers).filter_map(|row| ToolTarget::hit_test(composer, &PointerInput { row: row as i32, ..*at }));
        let distance = |hit: &HitKey| (composer.item_time(hit).ms() - at.time.ms()).abs();
        hits.min_by(|a, b| distance(a).total_cmp(&distance(b)))
    }

    fn in_range(&self, from: SongTime, to: SongTime, first: i32, last: i32) -> Vec<HitKey> {
        let lo = from.ms().min(to.ms());
        let hi = from.ms().max(to.ms());
        let all = first == i32::MIN && last == i32::MAX;
        let lanes = self.lanes_on_rows(first..=last);
        let mut keys = Vec::new();
        for (i, m) in self.composer.hitsounds().moments().iter().enumerate() {
            if m.time().ms() < lo || m.time().ms() > hi {
                continue;
            }
            for lane in m.hits() {
                if all || lanes.contains(lane) {
                    keys.push(HitKey { moment: i, lane: lane.clone() });
                }
            }
        }
        keys
    }

    pass_to_composer!();

    fn begin(&mut self, label: &str) {
        ToolTarget::begin(self.composer, label);
    }

    fn commit(&mut self) {
        ToolTarget::commit(self.composer);
    }

    fn cancel(&mut self) {
        ToolTarget::cancel(self.composer);
    }

    fn insert(&mut self, at: SongTime, row: i32) -> Option<HitKey> {
        let coord = usize::try_from(row).ok()?;
        let raw = *self.vis.get(coord)?;
        ToolTarget::insert(self.composer, at, raw as i32)
    }

    fn delete(&mut self, items: &[HitKey]) {
        ToolTarget::delete(self.composer, items);
    }

    fn move_by(&mut self, items: &[HitKey], delta_ms: f64, delta_rows: i32) {
        self.composer.move_by_in_view(items, delta_ms, delta_rows, Some(&self.vis));
    }

    fn move_items(&mut self, items: &[HitKey], delta_ms: f64, delta_rows: i32) -> Vec<HitKey> {
        self.composer.move_items_in_view(items, delta_ms, delta_rows, Some(&self.vis))
    }

    fn reset_move_anchor(&mut self) {
        self.composer.reset_move_anchor();
    }

    fn set_hit_values(&mut self, values: &[(HitKey, i32)]) {
        ToolTarget::set_hit_values(self.composer, values);
    }

    fn toggle_listen_mute(&mut self, item: &HitKey) {
        ToolTarget::toggle_listen_mute(self.composer, item);
    }
}

pub(super) fn resolve_volume_lanes(composer: &Composer, rows: &[usize]) -> BTreeSet<SampleIdentity> {
    let hits = composer.hitsounds();
    rows.iter().filter_map(|&row| composer.lanes.get(row)).map(|lane| hits.lane_slot(lane).unwrap_or(lane).clone()).collect()
}

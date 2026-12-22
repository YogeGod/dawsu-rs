use dawsu_editor::Selection;
use dawsu_editor::tools::{PointerInput, PointerSurface, TimeRange, ToolPreview, ToolTarget};
use dawsu_editor_composer::{Composer, HitKey};
use dawsu_foundation::{SampleIdentity, SongTime};
use std::collections::{BTreeSet, HashMap, HashSet};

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
}

impl ToolTarget for SamplesRowTarget<'_> {
    type Item = HitKey;

    fn hit_test(&self, at: &PointerInput) -> Option<HitKey> {
        let coord = usize::try_from(at.row).ok()?;
        let raw = *self.vis.get(coord)?;
        let mut mapped = *at;
        mapped.row = raw as i32;
        ToolTarget::hit_test(self.composer, &mapped)
    }

    fn in_range(&self, from: SongTime, to: SongTime, first: i32, last: i32) -> Vec<HitKey> {
        let lo = from.ms().min(to.ms());
        let hi = from.ms().max(to.ms());
        let mut keys = Vec::new();
        for (i, m) in self.composer.hitsounds().moments().iter().enumerate() {
            if m.time().ms() < lo || m.time().ms() > hi {
                continue;
            }
            for lane in m.hits() {
                if first == i32::MIN && last == i32::MAX {
                    keys.push(HitKey { moment: i, lane: lane.clone() });
                } else if let Some(raw) = self.composer.lanes.iter().position(|l| l == lane)
                    && let Some(&coord) = self.row_to_coord.get(&raw)
                    && (first..=last).contains(&(coord as i32))
                {
                    keys.push(HitKey { moment: i, lane: lane.clone() });
                }
            }
        }
        keys
    }

    fn item_time(&self, item: &HitKey) -> SongTime {
        ToolTarget::item_time(self.composer, item)
    }

    fn selection(&mut self) -> &mut Selection<HitKey> {
        ToolTarget::selection(self.composer)
    }

    fn snap(&self, time: SongTime) -> SongTime {
        ToolTarget::snap(self.composer, time)
    }

    fn snap_steps(&self, from: SongTime, to: SongTime) -> Vec<SongTime> {
        ToolTarget::snap_steps(self.composer, from, to)
    }

    fn snap_offset(&self, from: SongTime, raw_ms: f64) -> f64 {
        ToolTarget::snap_offset(self.composer, from, raw_ms)
    }

    fn snap_offset_relative(&self, from: SongTime, raw_ms: f64) -> f64 {
        ToolTarget::snap_offset_relative(self.composer, from, raw_ms)
    }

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

    fn set_values(&mut self, values: &[(HitKey, i32)]) {
        ToolTarget::set_values(self.composer, values);
    }

    fn set_hit_values(&mut self, values: &[(HitKey, i32)]) {
        ToolTarget::set_hit_values(self.composer, values);
    }

    fn insert_value(&self) -> i32 {
        ToolTarget::insert_value(self.composer)
    }

    fn toggle_listen_mute(&mut self, item: &HitKey) {
        ToolTarget::toggle_listen_mute(self.composer, item);
    }

    fn audition(&mut self, item: &HitKey) {
        ToolTarget::audition(self.composer, item);
    }

    fn pan(&mut self, delta_ms: f64, delta_rows: f64) {
        ToolTarget::pan(self.composer, delta_ms, delta_rows);
    }

    fn set_range(&mut self, range: Option<TimeRange>) {
        ToolTarget::set_range(self.composer, range);
    }

    fn open_tool_picker(&mut self, at: &PointerInput) {
        ToolTarget::open_tool_picker(self.composer, at);
    }

    fn show_preview(&mut self, preview: ToolPreview) {
        ToolTarget::show_preview(self.composer, preview);
    }
}

pub(super) fn resolve_volume_lanes(composer: &Composer, rows: &[usize]) -> BTreeSet<SampleIdentity> {
    let hits = composer.hitsounds();
    rows.iter().filter_map(|&row| composer.lanes.get(row)).map(|lane| hits.lane_slot(lane).unwrap_or(lane).clone()).collect()
}

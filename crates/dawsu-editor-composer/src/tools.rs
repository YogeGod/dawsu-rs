use super::*;

impl ToolTarget for Composer {
    type Item = HitKey;
    fn hit_test(&self, at: &PointerInput) -> Option<HitKey> {
        let lane = self.lanes.get(at.row.max(0) as usize)?;
        self.hitsounds()
            .moments()
            .iter()
            .enumerate()
            .filter(|(_, m)| m.has_hit(lane) && (m.time().ms() - at.time.ms()).abs() <= 10.0)
            .min_by(|(_, a), (_, b)| (a.time().ms() - at.time.ms()).abs().total_cmp(&(b.time().ms() - at.time.ms()).abs()))
            .map(|(moment, _)| HitKey { moment, lane: lane.clone() })
    }
    fn in_range(&self, from: SongTime, to: SongTime, first: i32, last: i32) -> Vec<HitKey> {
        let mut keys = Vec::new();
        for (i, m) in self.hitsounds().moments().iter().enumerate() {
            if m.time().ms() < from.ms().min(to.ms()) || m.time().ms() > from.ms().max(to.ms()) {
                continue;
            }
            for lane in m.hits() {
                if let Some(row) = self.lanes.iter().position(|l| l == lane)
                    && (first..=last).contains(&(row as i32))
                {
                    keys.push(HitKey { moment: i, lane: lane.clone() });
                }
            }
        }
        keys
    }
    fn item_time(&self, item: &HitKey) -> SongTime {
        self.hitsounds().moments()[item.moment].time()
    }
    fn selection(&mut self) -> &mut Selection<HitKey> {
        &mut self.selected
    }
    fn snap(&self, time: SongTime) -> SongTime {
        Snap { on: self.snap_enabled, mode: self.snap_mode, spacing: self.spacing }.time(&self.tempo, &self.object_times, time)
    }
    fn snap_steps(&self, from: SongTime, to: SongTime) -> Vec<SongTime> {
        let start = self.snap(from);
        let end = self.snap(to);
        if !self.snap_enabled || (end.ms() - start.ms()).abs() < 1e-6 {
            return vec![end];
        }
        let forward = end.ms() > start.ms();
        if self.snap_mode == SnapMode::Objects {
            let (lo, hi) = if forward { (start.ms(), end.ms()) } else { (end.ms(), start.ms()) };
            let mut steps: Vec<SongTime> = self.object_times.iter().copied().filter(|t| t.ms() >= lo - 1e-6 && t.ms() <= hi + 1e-6).collect();
            if !forward {
                steps.reverse();
            }
            steps.truncate(MAX_PAINT_STROKE_STEPS);
            if steps.is_empty() {
                steps.push(end);
            }
            return steps;
        }
        let dir = if forward { 1 } else { -1 };
        let mut steps = Vec::new();
        let mut cur = start;
        for _ in 0..MAX_PAINT_STROKE_STEPS {
            let next = self.tempo.grid_step(cur, dir, self.spacing);
            if (next.ms() - cur.ms()).abs() < 1e-6 {
                break;
            }
            if (forward && next.ms() > end.ms() + 1e-6) || (!forward && next.ms() < end.ms() - 1e-6) {
                break;
            }
            steps.push(next);
            cur = next;
            if (cur.ms() - end.ms()).abs() < 1e-6 {
                break;
            }
        }
        if steps.len() < MAX_PAINT_STROKE_STEPS && steps.last().is_none_or(|last| (last.ms() - end.ms()).abs() >= 1e-6) {
            steps.push(end);
        }
        steps
    }
    fn snap_offset(&self, from: SongTime, raw: f64) -> f64 {
        Snap { on: self.snap_enabled, mode: self.snap_mode, spacing: self.spacing }.offset(&self.tempo, &self.object_times, from, raw)
    }
    fn snap_offset_relative(&self, from: SongTime, raw: f64) -> f64 {
        Snap { on: self.snap_enabled, mode: self.snap_mode, spacing: self.spacing }.offset_with_relative_flip(&self.tempo, &self.object_times, from, raw, true)
    }
    fn begin(&mut self, label: &str) {
        self.move_stroke = None;
        if !self.history.is_transaction_open() {
            self.move_selection.begin(label, &self.selected);
        }
        self.history.begin(label);
    }
    fn commit(&mut self) {
        self.move_stroke = None;
        let previous = self.history.position() as u64 + self.history.evicted();
        self.history.commit();
        self.move_selection.commit(&self.history, previous, &self.selected);
    }
    fn cancel(&mut self) {
        self.move_stroke = None;
        self.move_selection.cancel();
        self.history.cancel();
        self.prune_selection();
    }
    fn insert(&mut self, at: SongTime, row: i32) -> Option<HitKey> {
        self.move_stroke = None;
        let lane = self.lanes.get(row.max(0) as usize)?.clone();
        let existing = nearest_moment(self.hitsounds(), at.ms(), 5.0);
        if let Some(id) = existing
            && self.hitsounds().moments()[id.0].has_hit(&lane)
        {
            return Some(HitKey { moment: id.0, lane });
        }
        let default_mode = self.default_hitsound_mode;
        if default_mode && !default_mode::is_default_skin_lane(self.hitsounds(), &lane) {
            return None;
        }
        let volume =
            if default_mode { default_mode::insert_volume_for(self.hitsounds(), existing, self.insert_volume) } else { self.effective_insert_volume(existing) };
        let mut placed_key = None;
        let _ = self.history.edit(true, |h| {
            let id = existing.unwrap_or_else(|| h.add_moment(at, volume));
            if let Some(placed) = default_mode::place_hit(h, id, lane.clone(), volume, None, default_mode) {
                placed_key = Some(HitKey { moment: id.0, lane: placed });
            }
            Ok::<_, Infallible>(())
        });
        if let Some(ref key) = placed_key {
            self.audition_requests.push(key.lane.clone());
        }
        placed_key
    }
    fn delete(&mut self, items: &[HitKey]) {
        let removable: Vec<_> = items.iter().filter(|key| self.can_remove_hit(key)).collect();
        if removable.is_empty() {
            return;
        }
        let _ = self.history.edit(true, |hits| {
            for key in removable {
                hits.remove_hit(MomentId(key.moment), &key.lane);
            }
            Ok::<_, Infallible>(())
        });
    }
    fn move_by(&mut self, items: &[HitKey], delta: f64, rows: i32) {
        self.move_by_in_view(items, delta, rows, None);
    }
    fn move_items(&mut self, items: &[HitKey], delta: f64, rows: i32) -> Vec<HitKey> {
        self.move_items_in_view(items, delta, rows, None)
    }
    fn reset_move_anchor(&mut self) {
        self.move_stroke = None;
    }
    fn set_values(&mut self, values: &[(HitKey, i32)]) {
        let default_mode = self.default_hitsound_mode;
        let floor = dawsu_hitsounding::rules::SAVED_VOLUME_FLOOR;
        let _ = self.history.edit(true, |h| {
            for (key, v) in values {
                if default_mode {
                    // A Ramp is a moment edit: the skin hits only, a kept hit keeps its volume.
                    default_mode::set_default_volume(h, MomentId(key.moment), None, (*v).clamp(floor, 100));
                } else {
                    // Each hit at a moment brings the same value, so moving to it again changes nothing.
                    h.move_volume(MomentId(key.moment), (*v).clamp(0, 100));
                }
            }
            Ok::<_, Infallible>(())
        });
    }

    fn set_hit_values(&mut self, values: &[(HitKey, i32)]) {
        self.move_stroke = None;
        let default_mode = self.default_hitsound_mode;
        let floor = dawsu_hitsounding::rules::SAVED_VOLUME_FLOOR;
        let _ = self.history.edit(true, |h| {
            let mut touched = BTreeSet::new();
            for (key, v) in values {
                if key.moment < h.moments().len() {
                    if default_mode {
                        default_mode::set_default_volume(h, MomentId(key.moment), Some(&key.lane), (*v).clamp(floor, 100));
                    } else {
                        h.set_hit_volume(MomentId(key.moment), &key.lane, (*v).clamp(floor, 100));
                        touched.insert(key.moment);
                    }
                }
            }
            for idx in touched {
                collapse_uniform_moment_volume(h, MomentId(idx));
            }
            Ok::<_, Infallible>(())
        });
    }
    fn insert_value(&self) -> i32 {
        self.insert_volume
    }
    fn toggle_listen_mute(&mut self, item: &HitKey) {
        if let Some(i) = self.listen_muted.iter().position(|k| k == item) {
            self.listen_muted.remove(i);
        } else {
            self.listen_muted.push(item.clone());
        }
        self.listen_version += 1;
    }
    fn audition(&mut self, item: &HitKey) {
        self.audition_requests.push(item.lane.clone());
    }
    fn pan(&mut self, ms: f64, rows: f64) {
        self.view_start = (self.view_start + ms).max(0.0);
        self.row_offset = (self.row_offset + rows).max(0.0);
    }
    fn set_range(&mut self, range: Option<TimeRange>) {
        let marked = |row: i32| range.is_some_and(|r| (r.from_row..=r.to_row).contains(&row));
        self.range_lanes = self.lanes.iter().zip(0..).filter(|&(_, row)| marked(row)).map(|(lane, _)| lane.clone()).collect();
        self.range = range;
    }
    fn open_tool_picker(&mut self, _at: &PointerInput) {
        self.picker_requested = true;
    }
    fn show_preview(&mut self, preview: ToolPreview) {
        self.preview = preview;
    }
}

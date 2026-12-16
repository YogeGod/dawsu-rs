use super::{Composer, default_mode, nearest_moment};
use dawsu_editor::tempo::SnapMode;
use dawsu_editor::tools::ToolTarget;
use dawsu_foundation::SongTime;
use std::convert::Infallible;

/// Maximum snapped steps a single Draw paint stroke can place at once, so an
/// accidental zoomed-out drag can never freeze the editor.
pub const MAX_PAINT_STROKE_STEPS: usize = 512;

impl Composer {
    pub(super) fn collect_object_times(hits: &dawsu_hitsounding::Hitsounds) -> Vec<SongTime> {
        let mut times: Vec<_> = hits.moments().iter().filter(|m| m.place() != dawsu_hitsounding::Place::NoObject).map(|m| m.time()).collect();
        times.sort_by(|a, b| a.ms().total_cmp(&b.ms()));
        times.dedup();
        times
    }

    /// Refresh the snap targets after all history states have been reanchored to a new map.
    pub fn refresh_object_times(&mut self) {
        self.object_times = Self::collect_object_times(self.hitsounds());
    }

    /// Computes every snapped step between `start_ms` and `end_ms` (inclusive of
    /// both endpoints, in drag order), respecting snap on/off, `snap_mode`
    /// (`Grid`, `GridRelative`, `Objects`), timing sections, and beat divisor.
    /// Capped at [`MAX_PAINT_STROKE_STEPS`] steps.
    pub fn paint_stroke_steps(&self, start_ms: f64, end_ms: f64) -> Vec<SongTime> {
        if !start_ms.is_finite() || !end_ms.is_finite() {
            return Vec::new();
        }
        let from = SongTime::from_ms(start_ms.max(0.0));
        let to = SongTime::from_ms(end_ms.max(0.0));
        let start = self.snap(from);
        let end = self.snap(to);
        if !self.snap_enabled || (end.ms() - start.ms()).abs() < 1e-6 {
            return vec![end];
        }
        let forward = end.ms() > start.ms();
        if self.snap_mode == SnapMode::Objects {
            let (lo, hi) = if forward { (start.ms(), end.ms()) } else { (end.ms(), start.ms()) };
            let mut raw: Vec<SongTime> = self.object_times.iter().copied().filter(|t| t.ms() >= lo - 1e-6 && t.ms() <= hi + 1e-6).collect();
            if !forward {
                raw.reverse();
            }
            let mut steps: Vec<SongTime> = Vec::with_capacity(raw.len().min(MAX_PAINT_STROKE_STEPS));
            for t in raw {
                if steps.len() >= MAX_PAINT_STROKE_STEPS {
                    break;
                }
                if steps.last().is_none_or(|prev| (t.ms() - prev.ms()).abs() >= 1.0) {
                    steps.push(t);
                }
            }
            if steps.is_empty() {
                steps.push(end);
            }
            return steps;
        }
        let dir = if forward { 1 } else { -1 };
        let mut steps = vec![start];
        let mut cur = start;
        while steps.len() < MAX_PAINT_STROKE_STEPS {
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

    /// Paints hits onto `row` at every snapped step between `start_ms` and
    /// `end_ms` that does not already have a hit on that lane, respecting
    /// `insert_volume` (and `default_hitsound_mode`) and recording a single Undo step.
    /// Returns the number of newly placed hits.
    pub fn paint_hits_on_lane(&mut self, row: usize, start_ms: f64, end_ms: f64) -> usize {
        let Some(lane) = self.lanes.get(row).cloned() else {
            return 0;
        };
        if self.default_hitsound_mode && !default_mode::is_default_skin_lane(self.hitsounds(), &lane) {
            return 0;
        }
        let steps = self.paint_stroke_steps(start_ms, end_ms);
        if steps.is_empty() {
            return 0;
        }
        let mut to_place: Vec<SongTime> = Vec::with_capacity(steps.len());
        for at in steps {
            if to_place.iter().any(|prev| (prev.ms() - at.ms()).abs() < 5.0) {
                continue;
            }
            if let Some(id) = nearest_moment(self.hitsounds(), at.ms(), 5.0)
                && self.hitsounds().moments()[id.0].has_hit(&lane)
            {
                continue;
            }
            to_place.push(at);
        }
        if to_place.is_empty() {
            return 0;
        }
        let (inherit, fallback, default_mode) = (self.inherit_moment_volume, self.insert_volume, self.default_hitsound_mode);
        let mut placed = 0usize;
        self.history.begin("Paint draw stroke");
        let _ = self.history.edit(true, |h| {
            for at in &to_place {
                let existing = nearest_moment(h, at.ms(), 5.0);
                if let Some(id) = existing
                    && h.moments()[id.0].has_hit(&lane)
                {
                    continue;
                }
                let volume = if default_mode {
                    default_mode::insert_volume_for(h, existing, fallback)
                } else {
                    Self::resolve_insert_volume(h, existing, inherit, fallback)
                };
                let id = existing.unwrap_or_else(|| h.add_moment(*at, volume));
                if default_mode::place_hit(h, id, lane.clone(), volume, None, default_mode).is_some() {
                    placed += 1;
                }
            }
            Ok::<_, Infallible>(())
        });
        self.history.commit();
        if placed > 0 {
            self.audition_requests.push(lane);
        }
        placed
    }

    /// Toggles a single hit on `row` near `ms` (within 4 ms) as one Undo step, regardless of which
    /// timeline tool is selected. Returns `true` if a hit was added or removed.
    pub fn toggle_step_hit(&mut self, row: usize, ms: f64) -> bool {
        if !ms.is_finite() || ms < 0.0 {
            return false;
        }
        let Some(lane) = self.lanes.get(row).cloned() else {
            return false;
        };
        let existing_id = nearest_moment(self.hitsounds(), ms, 4.0);
        if let Some(id) = existing_id
            && self.hitsounds().moments()[id.0].has_hit(&lane)
        {
            self.history.begin("Remove step hit");
            let _ = self.history.edit(true, |h| {
                h.remove_hit(id, &lane);
                Ok::<_, Infallible>(())
            });
            self.history.commit();
            return true;
        }
        // Every snap mode goes through `snap`: Objects lands on the closest object.
        let target = self.snap(SongTime::from_ms(ms));
        let (inherit, fallback, default_mode) = (self.inherit_moment_volume, self.insert_volume, self.default_hitsound_mode);
        if default_mode && !default_mode::is_default_skin_lane(self.hitsounds(), &lane) {
            return false;
        }
        let mut placed = false;
        self.history.begin("Add step hit");
        let _ = self.history.edit(true, |h| {
            let existing = nearest_moment(h, target.ms(), 4.0).or_else(|| nearest_moment(h, ms, 4.0));
            let volume =
                if default_mode { default_mode::insert_volume_for(h, existing, fallback) } else { Self::resolve_insert_volume(h, existing, inherit, fallback) };
            let id = existing.unwrap_or_else(|| h.add_moment(target, volume));
            placed = default_mode::place_hit(h, id, lane.clone(), volume, None, default_mode).is_some();
            Ok::<_, Infallible>(())
        });
        self.history.commit();
        if placed {
            self.audition_requests.push(lane);
        }
        placed
    }
}

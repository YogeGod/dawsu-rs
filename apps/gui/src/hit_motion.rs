//! Placement pop and drag follow for timeline hit diamonds (app redesign).
//!
//! - **Pop:** a hit appears at full size and opacity on the first frame, then pulses briefly.
//! - **Follow:** while a Select drag moves the selection, the selected diamonds glide the last
//!   snap step over [`FOLLOW_SECS`] (90 ms) instead of jumping.
//!
//! The state changes only when the scene changes (`observe`, called from the `scene_changed`
//! block), never per frame. Painting reads it per diamond without allocating, and the window
//! asks for repaints only while [`HitMotion::is_active`] (see `repaint.rs`). Reduce motion (or a
//! style with `animation_time == 0`) records nothing and clears what runs.

/// How long a placement pop runs, in seconds.
pub const POP_SECS: f64 = 0.12;
/// How long the drag follow glide runs, in seconds.
pub const FOLLOW_SECS: f64 = 0.09;
/// The most pops that run at once (a fast Draw stroke); older ones end early.
const MAX_POPS: usize = 32;
/// More hits than this added in one change is not a placement (paste, sound set, undo).
const BULK: usize = 24;
/// Two hit times closer than this are the same hit, in ms.
const SAME_MS: f64 = 0.5;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Pop {
    row: usize,
    ms: f64,
    t0: f64,
}

/// One row of the previous scene: its scene row, hit times and selection flags.
#[derive(Clone, Debug, Default, PartialEq)]
struct PrevRow {
    row: usize,
    hits: Vec<f64>,
    selected: Vec<bool>,
}

/// Running pops and the drag follow, plus the previous scene's hits to diff against.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HitMotion {
    pops: [Pop; MAX_POPS],
    len: usize,
    /// `(offset_ms, t0)`: selected diamonds draw `offset_ms` behind their real time, easing to 0.
    follow: Option<(f64, f64)>,
    now: f64,
    prev: Vec<PrevRow>,
    /// Rows of `prev` in use (the buffers past it are kept for reuse).
    prev_len: usize,
    /// The pointer stroke was open last frame (a click's Up can land in the frame it changed).
    was_stroke: bool,
    pub(crate) drum_drag: Option<(f64, i32)>,
    pub(crate) drag_source: crate::hit_paint::DragSource,
}

/// Once per frame, before the timeline paints: on a scene change (`lanes`) diffs the new rows,
/// animating only while a pointer stroke edits; then advances the clock.
pub fn update(view: &mut crate::timeline::View, lanes: Option<&crate::timeline::Lanes>, app: &dawsu_application::Application, ctx: &eframe::egui::Context) {
    let reduced = app.preferences().reduced_motion || ctx.global_style().animation_time == 0.0;
    let now = ctx.input(|i| i.time);
    let stroke = app.is_stroke_open();
    let motion = &mut view.motion;
    if let Some(lanes) = lanes {
        let animate = !reduced && motion.drum_drag.is_none() && (stroke || motion.was_stroke);
        motion.drag_source.update(lanes);
        motion.observe(lanes.rows.iter().map(|r| (r.scene_row, r.hits_ms.as_slice(), r.selected.as_slice())), now, animate);
    }
    motion.drum_drag = app.drum_drag_preview();
    motion.was_stroke = stroke;
    motion.tick(now, reduced);
}

/// Ease-out cubic on `t` in `[0, 1]`.
fn ease_out(t: f64) -> f64 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

impl HitMotion {
    /// True while a pop or the follow glide runs: the window keeps repainting only then.
    pub fn is_active(&self) -> bool {
        self.len > 0 || self.follow.is_some()
    }

    /// Advances the clock to `now` (seconds) and drops finished animations. With `reduced` set,
    /// everything stops at once. Returns [`Self::is_active`].
    pub fn tick(&mut self, now: f64, reduced: bool) -> bool {
        self.now = now;
        if reduced {
            self.len = 0;
            self.follow = None;
            return false;
        }
        let mut i = 0;
        while i < self.len {
            if now - self.pops[i].t0 >= POP_SECS - 1e-9 {
                self.len -= 1;
                self.pops[i] = self.pops[self.len];
            } else {
                i += 1;
            }
        }
        if self.follow.is_some_and(|(_, t0)| now - t0 >= FOLLOW_SECS - 1e-9) {
            self.follow = None;
        }
        self.is_active()
    }

    /// Diffs the new scene rows `(scene_row, hit times, selected)` against the last ones.
    /// `animate` is false for changes not made by the pointer (open, undo, mode switch) and under
    /// Reduce motion: the rows are then only remembered.
    pub fn observe<'a>(&mut self, rows: impl Iterator<Item = (usize, &'a [f64], &'a [bool])> + Clone, now: f64, animate: bool) {
        self.now = now;
        if animate {
            self.diff(rows.clone(), now);
        }
        self.prev_len = 0;
        for (row, hits, selected) in rows {
            if self.prev_len == self.prev.len() {
                self.prev.push(PrevRow::default());
            }
            let slot = &mut self.prev[self.prev_len];
            slot.row = row;
            slot.hits.clear();
            slot.hits.extend_from_slice(hits);
            slot.selected.clear();
            slot.selected.extend_from_slice(selected);
            self.prev_len += 1;
        }
    }

    fn diff<'a>(&mut self, rows: impl Iterator<Item = (usize, &'a [f64], &'a [bool])> + Clone, now: f64) {
        let prev_rows = std::mem::take(&mut self.prev);
        self.diff_against(&prev_rows[..self.prev_len], rows, now);
        self.prev = prev_rows;
    }

    fn diff_against<'a>(&mut self, prev: &[PrevRow], rows: impl Iterator<Item = (usize, &'a [f64], &'a [bool])> + Clone, now: f64) {
        let find = |row: usize| prev.iter().find(|p| p.row == row);
        let (mut added, mut removed) = (0usize, 0usize);
        let mut shift: Option<f64> = None;
        let mut uniform = true;
        for (row, hits, selected) in rows.clone() {
            let Some(old) = find(row) else { continue };
            let (a, r) = count_changes(&old.hits, hits);
            added += a;
            removed += r;
            // The selected hits, in order, moved by one shared offset?
            let old_sel = old.hits.iter().zip(&old.selected).filter(|(_, s)| **s).map(|(ms, _)| *ms);
            let new_sel = hits.iter().zip(selected).filter(|(_, s)| **s).map(|(ms, _)| *ms);
            if old_sel.clone().count() != new_sel.clone().count() {
                if old_sel.count() > 0 {
                    uniform = false;
                }
                continue;
            }
            for (o, n) in old_sel.zip(new_sel) {
                let d = n - o;
                match shift {
                    None => shift = Some(d),
                    Some(s) if (s - d).abs() > SAME_MS => uniform = false,
                    _ => {}
                }
            }
        }
        if added > 0 && removed == 0 && added <= BULK {
            for (row, hits, _) in rows {
                let Some(old) = find(row) else { continue };
                let mut j = 0;
                for &ms in hits {
                    while j < old.hits.len() && old.hits[j] < ms - SAME_MS {
                        j += 1;
                    }
                    if j < old.hits.len() && (old.hits[j] - ms).abs() <= SAME_MS {
                        continue;
                    }
                    if self.len == MAX_POPS {
                        // Drop the oldest pop to make room.
                        let oldest = (0..self.len).min_by(|&x, &y| self.pops[x].t0.total_cmp(&self.pops[y].t0)).unwrap_or(0);
                        self.pops[oldest] = self.pops[self.len - 1];
                        self.len -= 1;
                    }
                    self.pops[self.len] = Pop { row, ms, t0: now };
                    self.len += 1;
                }
            }
        } else if added > 0
            && added == removed
            && uniform
            && let Some(d) = shift.filter(|d| d.abs() > SAME_MS)
        {
            // Hits moved (as many left as arrived) and the selection shifted as one: glide.
            let carried = self.follow_offset_ms();
            self.follow = Some((carried + d, now));
        }
    }

    /// `(scale, alpha)` for a diamond of `row` at `ms` that pops now, or `None`.
    pub fn pop(&self, row: usize, ms: f64) -> Option<(f32, f32)> {
        let pop = self.pops[..self.len].iter().find(|p| p.row == row && (p.ms - ms).abs() <= SAME_MS)?;
        let t = ((self.now - pop.t0) / POP_SECS).clamp(0.0, 1.0);
        Some(((1. + 0.2 * t * (1. - t)) as f32, 1.))
    }

    /// How far behind their real time the selected diamonds draw now, in ms (0 when idle).
    pub fn follow_offset_ms(&self) -> f64 {
        self.follow.map_or(0.0, |(offset, t0)| offset * (1.0 - ease_out((self.now - t0) / FOLLOW_SECS)))
    }
}

/// `(added, removed)` between two ascending hit-time lists.
fn count_changes(old: &[f64], new: &[f64]) -> (usize, usize) {
    let (mut i, mut j, mut added, mut removed) = (0, 0, 0, 0);
    while i < old.len() || j < new.len() {
        match (old.get(i), new.get(j)) {
            (Some(o), Some(n)) if (o - n).abs() <= SAME_MS => {
                i += 1;
                j += 1;
            }
            (Some(o), Some(n)) if o < n => {
                removed += 1;
                i += 1;
            }
            (Some(_), None) => {
                removed += 1;
                i += 1;
            }
            _ => {
                added += 1;
                j += 1;
            }
        }
    }
    (added, removed)
}

#[cfg(test)]
#[path = "../../../tests/apps/gui/unit/hit_motion.rs"]
mod tests;

//! Placement pop and drag follow for timeline hit diamonds (app redesign).
//!
//! - **Pop:** a hit placed by the pointer grows from 70 % to full size with a slight overshoot
//!   and fades in over [`POP_SECS`] (120 ms).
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
}

/// Once per frame, before the timeline paints: on a scene change (`lanes`) diffs the new rows,
/// animating only while a pointer stroke edits; then advances the clock.
pub fn update(view: &mut crate::timeline::View, lanes: Option<&crate::timeline::Lanes>, app: &dawsu_application::Application, ctx: &eframe::egui::Context) {
    let reduced = app.preferences().reduced_motion || ctx.global_style().animation_time == 0.0;
    let now = ctx.input(|i| i.time);
    let stroke = app.is_stroke_open();
    let motion = &mut view.motion;
    if let Some(lanes) = lanes {
        let animate = !reduced && (stroke || motion.was_stroke);
        motion.observe(lanes.rows.iter().map(|r| (r.scene_row, r.hits_ms.as_slice(), r.selected.as_slice())), now, animate);
    }
    motion.was_stroke = stroke;
    motion.tick(now, reduced);
}

/// Ease-out cubic on `t` in `[0, 1]`.
fn ease_out(t: f64) -> f64 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// Ease-out with a slight (about 4 %) overshoot.
fn ease_out_back(t: f64) -> f64 {
    const C1: f64 = 0.9;
    let u = t.clamp(0.0, 1.0) - 1.0;
    1.0 + (C1 + 1.0) * u * u * u + C1 * u * u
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
        let scale = 0.7 + 0.3 * ease_out_back(t);
        let alpha = (0.35 + t * 1.6).min(1.0);
        Some((scale as f32, alpha as f32))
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
mod tests {
    use super::*;

    fn rows(r: &[(usize, Vec<f64>, Vec<bool>)]) -> impl Iterator<Item = (usize, &[f64], &[bool])> + Clone {
        r.iter().map(|(row, h, s)| (*row, h.as_slice(), s.as_slice()))
    }

    #[test]
    fn a_placed_hit_pops_for_120_ms_then_stops() {
        let mut m = HitMotion::default();
        let before = vec![(0, vec![100.0, 500.0], vec![false, false])];
        m.observe(rows(&before), 1.0, true);
        assert!(!m.is_active(), "the first scene only seeds the diff");
        let after = vec![(0, vec![100.0, 300.0, 500.0], vec![false, true, false])];
        m.observe(rows(&after), 1.0, true);
        assert!(m.tick(1.0, false), "the new hit pops");
        let (scale, alpha) = m.pop(0, 300.0).expect("pop at 300 ms");
        assert!(scale < 0.75 && alpha < 0.4, "starts small and faint: {scale} {alpha}");
        assert_eq!(m.pop(0, 100.0), None, "untouched hits do not pop");
        assert!(m.tick(1.06, false));
        let (mid, _) = m.pop(0, 300.0).unwrap();
        assert!(mid > scale && mid < 1.06, "grows with a slight overshoot at most: {mid}");
        assert!(!m.tick(1.0 + POP_SECS, false), "stops after 120 ms, so the repaints stop too");
        assert_eq!(m.pop(0, 300.0), None);
    }

    #[test]
    fn reduce_motion_records_nothing_and_clears_running_pops() {
        let mut m = HitMotion::default();
        let before = vec![(0, vec![100.0], vec![false])];
        let after = vec![(0, vec![100.0, 300.0], vec![false, false])];
        m.observe(rows(&before), 0.0, false);
        m.observe(rows(&after), 0.0, false);
        assert!(!m.tick(0.0, false), "animate=false (Reduce motion) records no pop");
        m.observe(rows(&before), 0.0, true);
        m.observe(rows(&after), 0.0, true);
        assert!(m.tick(0.01, false));
        assert!(!m.tick(0.02, true), "turning Reduce motion on stops it at once");
    }

    #[test]
    fn a_drag_glides_the_selection_and_does_not_pop() {
        let mut m = HitMotion::default();
        let a = vec![(0, vec![100.0, 400.0, 900.0], vec![false, true, true])];
        let b = vec![(0, vec![100.0, 525.0, 1025.0], vec![false, true, true])];
        m.observe(rows(&a), 2.0, true);
        m.observe(rows(&b), 2.0, true);
        assert_eq!(m.pop(0, 525.0), None, "a move is not a placement");
        assert!(m.tick(2.0, false));
        assert!((m.follow_offset_ms() - 125.0).abs() < 1e-6, "starts at the old place");
        m.tick(2.045, false);
        let mid = m.follow_offset_ms();
        assert!(mid > 0.0 && mid < 125.0, "{mid}");
        assert!(!m.tick(2.0 + FOLLOW_SECS, false));
        assert_eq!(m.follow_offset_ms(), 0.0);
    }

    #[test]
    fn selecting_another_hit_does_not_glide() {
        let mut m = HitMotion::default();
        m.observe(rows(&[(0, vec![100.0, 400.0], vec![true, false])]), 0.0, true);
        m.observe(rows(&[(0, vec![100.0, 400.0], vec![false, true])]), 0.0, true);
        assert!(!m.tick(0.0, false), "only a move glides, not a new selection");
    }

    #[test]
    fn bulk_changes_and_new_rows_do_not_pop() {
        let mut m = HitMotion::default();
        let a = vec![(0, vec![0.0], vec![false])];
        m.observe(rows(&a), 0.0, true);
        let many = vec![(0, (0..40).map(|i| i as f64 * 10.0).collect(), vec![false; 40]), (7, vec![5.0], vec![false])];
        m.observe(rows(&many), 0.0, true);
        assert!(!m.tick(0.0, false), "a paste of 39 hits and a new row stay still");
    }

    #[test]
    fn a_fast_stroke_keeps_at_most_32_pops_without_growing() {
        let mut m = HitMotion::default();
        let mut hits = vec![0.0];
        m.observe(rows(&[(0, hits.clone(), vec![false])]), 0.0, true);
        for i in 1..50 {
            hits.push(i as f64 * 10.0);
            let r = vec![(0, hits.clone(), vec![false; hits.len()])];
            m.observe(rows(&r), i as f64 * 0.001, true);
        }
        assert_eq!(m.len, MAX_POPS);
        assert!(m.pop(0, 490.0).is_some(), "the newest pop survives");
    }
}

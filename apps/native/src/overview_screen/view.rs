//! The Overview's time view (P3-02b SCR-1b): zoom (1x to 8x), horizontal scroll, follow, and the
//! one mapping from song time to lane x that the textures, diamonds, playhead, ruler, hover and
//! clicks all share. Plus the sorted-hit lookups (`partition_point`) for hover, the visible-hit
//! overdraw and the info strip. Pure: nothing here draws or edits.

use dawsu_application::mapset_overview::DiffSummary;
use eframe::egui::{Rect, pos2};
use std::collections::HashMap;
use std::path::PathBuf;

pub(crate) const MIN_ZOOM: f32 = 1.0;
pub(crate) const MAX_ZOOM: f32 = 8.0;
/// One press of the editor's zoom keys (`zoomIn` / `zoomOut`), the editor's own 1.3 step.
pub(crate) const ZOOM_STEP: f32 = 1.3;
/// Above this zoom the visible hits are drawn as shapes over the texture (plan § 8.2 M7).
pub(crate) const SHAPES_ABOVE: f32 = 2.0;
/// Seconds after a manual scroll during which the view does not follow the playhead.
pub(crate) const FOLLOW_HOLD_S: f64 = 2.0;
/// Hover finds the nearest hit within this many pixels.
pub(crate) const HOVER_PX: f32 = 6.0;
/// Bar labels on the ruler stay at least this far apart.
pub(crate) const LABEL_GAP: f32 = 48.0;

/// The visible part of the song: `zoom` times the whole song, starting `scroll` (a fraction of the
/// song) in. `user_at` is the input time of the last manual scroll.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct View {
    pub(crate) zoom: f32,
    pub(crate) scroll: f64,
    pub(crate) user_at: Option<f64>,
}

impl Default for View {
    fn default() -> Self {
        View { zoom: MIN_ZOOM, scroll: 0.0, user_at: None }
    }
}

impl View {
    /// The visible fraction of the song.
    pub(crate) fn span(&self) -> f64 {
        1.0 / f64::from(self.zoom.clamp(MIN_ZOOM, MAX_ZOOM))
    }

    fn clamp(&mut self) {
        self.zoom = if self.zoom.is_finite() { self.zoom.clamp(MIN_ZOOM, MAX_ZOOM) } else { MIN_ZOOM };
        let max = 1.0 - self.span();
        self.scroll = if self.scroll.is_finite() { self.scroll.clamp(0.0, max) } else { 0.0 };
    }

    /// Sets the zoom and keeps the centre of the view where it was.
    pub(crate) fn set_zoom(&mut self, zoom: f32) {
        let centre = self.scroll + self.span() / 2.0;
        self.zoom = zoom;
        self.clamp();
        self.scroll = centre - self.span() / 2.0;
        self.clamp();
    }

    /// A manual scroll by `dx` pixels on a lane `width` px wide (positive: later in the song).
    pub(crate) fn scroll_by(&mut self, dx: f32, width: f32, now: f64) {
        if width > 0.0 && dx != 0.0 {
            self.scroll += f64::from(dx) / (f64::from(width) * f64::from(self.zoom));
            self.clamp();
            self.user_at = Some(now);
        }
    }

    /// While playing, scrolls so `fraction` (the playhead) is in view, unless the user scrolled in
    /// the last `FOLLOW_HOLD_S` seconds.
    pub(crate) fn follow(&mut self, fraction: f64, now: f64) {
        if self.user_at.is_some_and(|at| now - at < FOLLOW_HOLD_S) || !fraction.is_finite() {
            return;
        }
        let span = self.span();
        if fraction < self.scroll || fraction > self.scroll + span {
            self.scroll = fraction - span * 0.05;
            self.clamp();
        }
    }

    /// The texture's sub-rectangle for this view (one quad per row, zoomed by UV).
    pub(crate) fn uv(&self) -> Rect {
        Rect::from_min_max(pos2(self.scroll as f32, 0.0), pos2((self.scroll + self.span()) as f32, 1.0))
    }

    pub(crate) fn mapping(&self, left: f32, width: f32, duration: f64) -> Mapping {
        Mapping { left, width, duration, scroll: self.scroll, zoom: f64::from(self.zoom) }
    }
}

/// Song time to lane x for one frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Mapping {
    pub(crate) left: f32,
    pub(crate) width: f32,
    pub(crate) duration: f64,
    scroll: f64,
    zoom: f64,
}

impl Mapping {
    pub(crate) fn valid(&self) -> bool {
        self.duration > 0.0 && self.duration.is_finite() && self.width > 0.0
    }

    pub(crate) fn x_of(&self, ms: f64) -> f32 {
        self.left + ((ms / self.duration - self.scroll) * self.zoom * f64::from(self.width)) as f32
    }

    /// The song time at lane `x`, clamped to the song.
    pub(crate) fn ms_at(&self, x: f32) -> f64 {
        let fraction = self.scroll + f64::from(x - self.left) / (f64::from(self.width) * self.zoom);
        (fraction * self.duration).clamp(0.0, self.duration)
    }

    /// Milliseconds per pixel.
    pub(crate) fn ms_per_px(&self) -> f64 {
        self.duration / (f64::from(self.width) * self.zoom)
    }

    /// The visible time window `(start, end)`.
    pub(crate) fn window(&self) -> (f64, f64) {
        (self.scroll * self.duration, (self.scroll + 1.0 / self.zoom) * self.duration)
    }

    /// `ms` is inside the visible window.
    pub(crate) fn shows(&self, ms: f64) -> bool {
        let (start, end) = self.window();
        (start..=end).contains(&ms)
    }
}

/// Each row's hits sorted by time, rebuilt only when the row's revision changes (`moments()` is
/// in decompile order, then additions): `(time, volume)` and, side by side, each hit's lane mask.
#[derive(Debug, Default)]
pub(crate) struct HitIndex {
    rows: HashMap<PathBuf, SortedRow>,
}

/// One row's sorted hits: key `(revision, hit count)`, `(time, volume)` and the lane masks.
type SortedRow = ((u64, usize), Vec<(f64, u8)>, Vec<u64>);

impl HitIndex {
    pub(crate) fn sorted(&mut self, row: &DiffSummary) -> &[(f64, u8)] {
        self.sorted_with_lanes(row).0
    }

    /// The sorted hits and their lane masks (same order, same length).
    pub(crate) fn sorted_with_lanes(&mut self, row: &DiffSummary) -> (&[(f64, u8)], &[u64]) {
        let entry = self.rows.entry(row.path.clone()).or_insert_with(|| ((u64::MAX, 0), Vec::new(), Vec::new()));
        if entry.0 != (row.revision, row.hits.len()) {
            let mut hits: Vec<_> = row.hits.iter().copied().filter(|h| h.0.is_finite()).collect();
            hits.sort_by(|a, b| a.0.total_cmp(&b.0));
            *entry = ((row.revision, row.hits.len()), hits.iter().map(|h| (h.0, h.1)).collect(), hits.iter().map(|h| h.2).collect());
        }
        (&entry.1, &entry.2)
    }

    /// Drops the rows that left the overview.
    pub(crate) fn retain(&mut self, keep: impl Fn(&PathBuf) -> bool) {
        self.rows.retain(|path, _| keep(path));
    }
}

/// The indices of the hits between `start` and `end` (inclusive) of time-sorted `hits`.
pub(crate) fn visible(hits: &[(f64, u8)], start: f64, end: f64) -> std::ops::Range<usize> {
    let a = hits.partition_point(|h| h.0 < start);
    let b = hits.partition_point(|h| h.0 <= end).max(a);
    a..b
}

/// The hit nearest `ms` within `radius` ms, in time-sorted `hits`.
pub(crate) fn nearest(hits: &[(f64, u8)], ms: f64, radius: f64) -> Option<(f64, u8)> {
    let at = hits.partition_point(|h| h.0 < ms);
    [at.checked_sub(1), Some(at)]
        .into_iter()
        .flatten()
        .filter_map(|i| hits.get(i).copied())
        .filter(|h| (h.0 - ms).abs() <= radius)
        .min_by(|a, b| (a.0 - ms).abs().total_cmp(&(b.0 - ms).abs()))
}

/// The volume of the last hit at or before `ms` (plan § 8.3 m1).
pub(crate) fn volume_at(hits: &[(f64, u8)], ms: f64) -> Option<u8> {
    hits.partition_point(|h| h.0 <= ms).checked_sub(1).map(|i| hits[i].1)
}

/// The average volume, rounded.
pub(crate) fn average_volume(hits: &[(f64, u8)]) -> Option<u32> {
    let n = u32::try_from(hits.len()).ok().filter(|n| *n > 0)?;
    let sum: u32 = hits.iter().map(|h| u32::from(h.1)).sum();
    Some((f64::from(sum) / f64::from(n)).round() as u32)
}

/// Keeps labels (x, bar) at least `LABEL_GAP` apart, left to right.
pub(crate) fn thin_labels(labels: impl IntoIterator<Item = (f32, i64)>) -> Vec<(f32, i64)> {
    let mut out: Vec<(f32, i64)> = Vec::new();
    for (x, bar) in labels {
        if out.last().is_none_or(|last| x - last.0 >= LABEL_GAP) {
            out.push((x, bar));
        }
    }
    out
}

/// The first bar number of each tempo section, as `grid` counts them (bars restart at a red line).
fn section_bars(sections: &[(f64, f64, u32)]) -> Vec<i64> {
    let mut bars = Vec::with_capacity(sections.len());
    let mut bar = 1i64;
    for (i, &(origin, beat, meter)) in sections.iter().enumerate() {
        bars.push(bar);
        if let Some(&(next, _, _)) = sections.get(i + 1)
            && beat > 0.0
            && meter > 0
        {
            bar += (((next - origin) / (beat * f64::from(meter))) - 1e-9).ceil().max(0.0) as i64;
        }
    }
    bars
}

/// The `(bar, beat)` (both from 1) at `ms` over tempo sections `(start, beat ms, beats per bar)`.
pub(crate) fn bar_beat(sections: &[(f64, f64, u32)], ms: f64) -> Option<(i64, u32)> {
    let i = sections.partition_point(|s| s.0 <= ms).saturating_sub(1);
    let &(origin, beat, meter) = sections.get(i)?;
    if beat <= 0.0 || meter == 0 || !ms.is_finite() {
        return None;
    }
    let beats = ((ms - origin) / beat + 1e-9).floor() as i64;
    let meter_i = i64::from(meter);
    let bar = section_bars(sections)[i] + beats.div_euclid(meter_i);
    Some((bar, beats.rem_euclid(meter_i) as u32 + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mapping_round_trips_and_zoom_keeps_the_centre() {
        let mut view = View::default();
        view.set_zoom(8.0);
        assert!((view.scroll - (0.5 - 1.0 / 16.0)).abs() < 1e-9, "zoom keeps the centre: {view:?}");
        let m = view.mapping(100.0, 1024.0, 10_000.0);
        for ms in [4400.0, 5000.0, 5600.0] {
            assert!((m.ms_at(m.x_of(ms)) - ms).abs() < 0.01, "{ms}");
        }
        assert!((m.x_of(5000.0) - (100.0 + 512.0)).abs() < 1e-3);
        assert!(!m.shows(1000.0));
        let uv = view.uv();
        assert!((uv.width() - 0.125).abs() < 1e-6);
    }

    #[test]
    fn follow_waits_two_seconds_after_a_manual_scroll() {
        let mut view = View { zoom: 4.0, ..View::default() };
        view.follow(0.9, 0.0);
        assert!(view.scroll <= 0.9 && 0.9 <= view.scroll + view.span(), "{view:?}");
        view.scroll_by(-10_000.0, 1000.0, 10.0);
        assert_eq!(view.scroll, 0.0);
        view.follow(0.9, 11.9);
        assert_eq!(view.scroll, 0.0, "held for 2 s");
        view.follow(0.9, 12.0);
        assert!(view.scroll > 0.0);
    }

    #[test]
    fn nearest_visible_and_volume_use_sorted_hits() {
        let hits = [(1000.0, 30), (1500.0, 60), (2000.0, 90)];
        assert_eq!(nearest(&hits, 1490.0, 20.0), Some((1500.0, 60)));
        assert_eq!(nearest(&hits, 1250.0, 20.0), None);
        assert_eq!(visible(&hits, 1000.0, 1500.0).len(), 2);
        assert_eq!(visible(&hits, 2100.0, 3000.0).len(), 0);
        assert_eq!(volume_at(&hits, 999.0), None);
        assert_eq!(volume_at(&hits, 1700.0), Some(60));
        assert_eq!(average_volume(&hits), Some(60));
        assert_eq!(average_volume(&[]), None);
    }

    #[test]
    fn bar_beat_counts_bars_across_red_lines() {
        let sections = [(0.0, 500.0, 4), (3000.0, 400.0, 3)];
        assert_eq!(bar_beat(&sections, 0.0), Some((1, 1)));
        assert_eq!(bar_beat(&sections, 2600.0), Some((2, 2)));
        // 3000 ms is 1.5 bars in: the red line starts bar 3.
        assert_eq!(bar_beat(&sections, 3000.0), Some((3, 1)));
        assert_eq!(bar_beat(&sections, 4300.0), Some((4, 1)));
    }

    #[test]
    fn thinned_labels_keep_their_gap() {
        let labels = thin_labels([(0.0, 1), (20.0, 2), (48.0, 3), (90.0, 4), (97.0, 5), (200.0, 6)]);
        assert_eq!(labels, vec![(0.0, 1), (48.0, 3), (97.0, 5), (200.0, 6)]);
        assert!(labels.windows(2).all(|w| w[1].0 - w[0].0 >= LABEL_GAP));
    }
}

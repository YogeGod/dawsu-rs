//! The Overview's time view (P3-02b SCR-1b): zoom (1x to 8x), horizontal scroll, and the one
//! mapping from song time to lane x that the lane marks, hover and clicks share. The ruler, grid,
//! playhead and cycle draw with the editor's code through `editor_view`, the same mapping in the
//! editor's `timeline::View` form (R-OVX-SHARED-RULER). Plus the sorted-hit lookups (`partition_point`) for hover, the visible marks and the info
//! strip. Pure: nothing here draws or edits.

use dawsu_application::mapset_overview::DiffSummary;
use std::collections::HashMap;
use std::path::PathBuf;

pub(crate) const MIN_ZOOM: f32 = 1.0;
pub(crate) const MAX_ZOOM: f32 = 8.0;
/// One press of the editor's zoom keys (`zoomIn` / `zoomOut`), the editor's own 1.3 step.
pub(crate) const ZOOM_STEP: f32 = 1.3;
/// Hover finds the nearest hit within this many pixels.
pub(crate) const HOVER_PX: f32 = 6.0;

/// The visible part of the song: `zoom` times the whole song, starting `scroll` (a fraction of the
/// song) in. Follow is the editor's (`follow_ui::FollowState`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct View {
    pub(crate) zoom: f32,
    pub(crate) scroll: f64,
}

impl Default for View {
    fn default() -> Self {
        View { zoom: MIN_ZOOM, scroll: 0.0 }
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
    pub(crate) fn scroll_by(&mut self, dx: f32, width: f32) {
        if width > 0.0 && dx != 0.0 {
            self.scroll += f64::from(dx) / (f64::from(width) * f64::from(self.zoom));
            self.clamp();
        }
    }

    /// Scrolls so the visible window starts at `start_ms` (the editor's follow), within the song.
    pub(crate) fn scroll_to_ms(&mut self, start_ms: f64, duration: f64) {
        if duration > 0.0 && duration.is_finite() && start_ms.is_finite() {
            self.scroll = start_ms / duration;
            self.clamp();
        }
    }

    /// Takes the zoom from the editor ruler's vertical drag: `ms_per_px` on a lane `width` px wide,
    /// keeping `anchor_ms` at `anchor_x` px from the lane's left, within 1x to 8x.
    pub(crate) fn zoom_to(&mut self, ms_per_px: f64, anchor_ms: f64, anchor_x: f32, width: f32, duration: f64) {
        if !(ms_per_px > 0.0 && width > 0.0 && duration > 0.0 && duration.is_finite() && anchor_ms.is_finite()) {
            return;
        }
        self.zoom = (duration / (f64::from(width) * ms_per_px)) as f32;
        self.clamp();
        self.scroll = anchor_ms / duration - self.span() * f64::from(anchor_x / width);
        self.clamp();
    }

    pub(crate) fn mapping(&self, left: f32, width: f32, duration: f64) -> Mapping {
        Mapping { left, width, duration, scroll: self.scroll, zoom: f64::from(self.zoom) }
    }
}

/// Puts the mapping into the editor's `timeline::View` form, x from the lane's left, so the
/// editor's ruler, grid, playhead and cycle code draw the Overview's window.
pub(crate) fn editor_view(m: &Mapping, into: &mut crate::timeline::View) {
    if m.valid() {
        into.start_ms = m.window().0;
        into.ms_per_px = m.ms_per_px();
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
/// in decompile order, then additions).
#[derive(Debug, Default)]
pub(crate) struct HitIndex {
    rows: HashMap<PathBuf, (u64, Vec<(f64, u8)>)>,
}

impl HitIndex {
    pub(crate) fn sorted(&mut self, row: &DiffSummary) -> &[(f64, u8)] {
        let entry = self.rows.entry(row.path.clone()).or_insert_with(|| (u64::MAX, Vec::new()));
        if entry.0 != row.revision || entry.1.len() != row.hits.len() {
            let mut hits: Vec<(f64, u8)> = row.hits.iter().map(|h| (h.0, h.1)).filter(|h| h.0.is_finite()).collect();
            hits.sort_by(|a, b| a.0.total_cmp(&b.0));
            *entry = (row.revision, hits);
        }
        &entry.1
    }

    /// Drops the rows that left the overview.
    pub(crate) fn retain(&mut self, keep: impl Fn(&PathBuf) -> bool) {
        self.rows.retain(|path, _| keep(path));
    }
}

/// The hits between `start` and `end` (inclusive) of time-sorted `hits`.
pub(crate) fn visible(hits: &[(f64, u8)], start: f64, end: f64) -> &[(f64, u8)] {
    let a = hits.partition_point(|h| h.0 < start);
    let b = hits.partition_point(|h| h.0 <= end).max(a);
    &hits[a..b]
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
        assert!((view.span() - 0.125).abs() < 1e-9);
    }

    #[test]
    fn editor_view_is_the_same_mapping_at_every_zoom_and_scroll() {
        let mut proxy = crate::timeline::View::default();
        for tenth in 10..=80 {
            for step in 0..=10 {
                let zoom = tenth as f32 / 10.0;
                let view = View { zoom, scroll: f64::from(step) / 10.0 * (1.0 - 1.0 / f64::from(zoom)) };
                let m = view.mapping(220.0, 1000.0, 120_000.0);
                editor_view(&m, &mut proxy);
                for ms in [0.0, 1234.5, 60_000.0, 119_999.0] {
                    assert!((220.0 + proxy.x_of(ms) - m.x_of(ms)).abs() < 0.01, "zoom {zoom} step {step} at {ms}");
                }
            }
        }
    }

    #[test]
    fn zoom_to_keeps_the_anchor_and_the_limits() {
        let mut view = View::default();
        // 4x around 30 s at 250 px of a 1000 px lane of a 120 s song.
        view.zoom_to(30.0, 30_000.0, 250.0, 1000.0, 120_000.0);
        assert!((view.zoom - 4.0).abs() < 1e-4);
        assert!((view.mapping(0.0, 1000.0, 120_000.0).x_of(30_000.0) - 250.0).abs() < 0.01);
        view.zoom_to(1.0, 30_000.0, 250.0, 1000.0, 120_000.0);
        assert_eq!(view.zoom, MAX_ZOOM);
        assert!((view.mapping(0.0, 1000.0, 120_000.0).x_of(30_000.0) - 250.0).abs() < 0.01, "the anchor stays at the 8x limit");
        view.zoom_to(1000.0, 30_000.0, 250.0, 1000.0, 120_000.0);
        assert_eq!((view.zoom, view.scroll), (MIN_ZOOM, 0.0));
        view.scroll_to_ms(1e9, 120_000.0);
        assert_eq!(view.scroll, 0.0, "at 1x nothing scrolls");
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
}

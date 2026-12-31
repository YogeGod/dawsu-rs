//! The Overview's time view: zoom (1x to 8x), horizontal scroll, and the one mapping from song time
//! to lane x that the lane marks, hover and clicks share. `editor_view` is the same mapping in the
//! editor's `timeline::View` form, for the ruler, grid, playhead and cycle. The hit lookups for
//! hover, the visible marks and the info strip need sorted hits. Pure: nothing here draws or edits.

use crate::map_scene::layout::Window;
use dawsu_application::mapset_overview::DiffSummary;
use std::collections::HashMap;
use std::path::PathBuf;

pub(crate) const MIN_ZOOM: f32 = 1.0;
pub(crate) const MAX_ZOOM: f32 = 8.0;
/// One press of the editor's zoom keys (`zoomIn` / `zoomOut`), the editor's own 1.3 step.
pub(crate) const ZOOM_STEP: f32 = 1.3;
/// The song shown on each side of a section or a difference, as a share of it.
const MARGIN: f64 = 0.06;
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

    /// Zooms by `factor` and keeps the time at `at` (0 to 1 across the lanes) where it is.
    pub(crate) fn zoom_at(&mut self, factor: f32, at: f64) {
        let time = self.scroll + self.span() * at;
        self.zoom *= factor;
        self.clamp();
        self.scroll = time - self.span() * at;
        self.clamp();
    }

    /// The view that shows `start..end` (ms) with a little of the song on both sides, within 1x
    /// to 8x.
    pub(crate) fn around(start: f64, end: f64, duration: f64) -> Self {
        let part = ((end - start) / duration).max(1e-6);
        let mut view = Self { zoom: (1.0 / (part * (1.0 + 2.0 * MARGIN))) as f32, scroll: 0.0 };
        view.clamp();
        view.scroll = (start + end) / (2.0 * duration) - view.span() / 2.0;
        view.clamp();
        view
    }

    /// The same zoom with `ms` in the middle, or as near to it as the song allows.
    pub(crate) fn centred(mut self, ms: f64, duration: f64) -> Self {
        self.scroll_to_ms(ms - self.span() * duration / 2.0, duration);
        self
    }

    pub(crate) fn window(&self, duration: f64) -> Window {
        Window { start_ms: self.scroll * duration, span_ms: self.span() * duration }
    }

    fn of_window(w: Window, duration: f64) -> Self {
        let mut view = Self { zoom: (duration / w.span_ms) as f32, scroll: w.start_ms / duration };
        view.clamp();
        view
    }

    pub(crate) fn mapping(&self, left: f32, width: f32, duration: f64) -> Mapping {
        Mapping { left, width, duration, scroll: self.scroll, zoom: f64::from(self.zoom) }
    }
}

/// A view change that plays out over a moment: a click on a section, a difference or a zoom button.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Glide {
    from: View,
    to: View,
    started: f64,
}

/// How long a glide takes, in seconds.
const GLIDE_S: f64 = 0.22;

impl Glide {
    /// Starts at `now` (egui's clock).
    pub(crate) fn new(from: View, to: View, now: f64) -> Self {
        Self { from, to, started: now }
    }

    pub(crate) fn target(&self) -> View {
        self.to
    }

    /// The view at `now`, and whether it has arrived.
    pub(crate) fn at(&self, now: f64, duration: f64) -> (View, bool) {
        let t = ((now - self.started) / GLIDE_S).clamp(0.0, 1.0);
        if t >= 1.0 || !(duration > 0.0 && duration.is_finite()) {
            return (self.to, true);
        }
        let eased = eframe::egui::emath::easing::cubic_in_out(t as f32);
        (View::of_window(self.from.window(duration).towards(self.to.window(duration), eased), duration), false)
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
    /// The mapping that shows `window` across `width` from `left`, also one the Overview's own zoom
    /// does not reach.
    pub(crate) fn of_window(window: Window, left: f32, width: f32, duration: f64) -> Self {
        let zoom = if window.span_ms > 0.0 { duration / window.span_ms } else { 1.0 };
        Self { left, width, duration, scroll: if duration > 0.0 { window.start_ms / duration } else { 0.0 }, zoom }
    }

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

/// The volume of the last hit at or before `ms`.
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
#[path = "../../../../tests/apps/gui/unit/overview_screen/view.rs"]
mod tests;

//! The overview and every stacked row share one sound-time transform.
mod detail;
#[cfg(test)]
mod interaction_tests;
mod paint;
mod rows;
#[cfg(test)]
mod tests;
mod wave;
mod zoom;
pub(crate) use zoom::View;

use dawsu_timing_session::{Beat, Document, Edit, SNAP_DIVISORS, Session, SnapGrid, Source};
pub(crate) use detail::{edit_beat, edit_time};
use eframe::egui::{self, Pos2, Rect, pos2};
use rows::{Grid, Row};
use std::sync::{Arc, Weak};

const HEIGHT: f32 = 28.;
const MAX_ZOOM: usize = 16;

#[derive(Default)]
pub(crate) struct Timeline {
    pub(crate) selection: Option<(f64, f64)>,
    pub(crate) plain_waves: bool,
    pub(crate) snap_enabled: bool,
    snap_divisor: Option<u8>,
    detail_zoom: u8,
    detail_scroll: f32,
    section_drag: bool,
    source: Weak<Source>,
    revision: Option<u64>,
    grid: Grid,
    top: usize,
    manual: bool,
    playing: bool,
    zoom: zoom::Zoom,
    requested: Option<usize>,
    gesture: Option<Gesture>,
    detail_drag: Option<detail::Drag>,
    detail_height: Option<f32>,
    resize: Option<Resize>,
    cache: paint::Cache,
}

struct Resize {
    start_y: f32,
    height: f32,
}

const EXPANDED: f32 = 232.;

fn divider(strip: Rect) -> Rect {
    Rect::from_min_size(strip.min, egui::vec2(strip.width(), 7.))
}

#[derive(Clone, Copy)]
struct Gesture {
    origin: Pos2,
    hit: Hit,
    select: bool,
    lock: bool,
}

#[derive(Clone, Copy)]
struct Hit {
    time: f64,
    beat: Option<Beat>,
    lane: Option<usize>,
}

#[derive(Clone, Copy)]
struct Area {
    rect: Rect,
    overview: Rect,
    rows: Rect,
    detail: Option<Rect>,
    count: usize,
    height: f32,
}

impl Area {
    #[cfg(test)]
    fn new(rect: Rect) -> Self {
        Self::with_height(rect, HEIGHT)
    }

    fn with_height(rect: Rect, height: f32) -> Self {
        let overview = Rect::from_min_max(rect.min + egui::vec2(12., 3.), pos2(rect.right() - 12., rect.top() + (rect.height() * 0.14).clamp(54., 88.)));
        let mut rows = Rect::from_min_max(pos2(rect.left() + 112., overview.bottom() + 30.), rect.max - egui::vec2(12., 0.));
        // Use the fractional row at the bottom as part of the detail view.
        // Move the header up one row for scope controls without moving the waveform.
        let detail = (rect.width() >= 540. && rows.height() >= 5. * HEIGHT + 132.).then(|| {
            let n = ((rows.height() - 132.) / HEIGHT).floor();
            rows.max.y = rows.top() + n * HEIGHT;
            Rect::from_min_max(pos2(rect.left(), rows.bottom()), rect.max)
        });
        let height = height.min(rows.height()).max(1.);
        let count = ((rows.height() + 0.001) / height).floor().max(1.) as usize;
        rows.max.y = rows.top() + count as f32 * height;
        Self { rect, overview, rows, detail, count, height }
    }

    fn resized(mut self, requested: Option<f32>) -> Self {
        if let (Some(strip), Some(height)) = (&mut self.detail, requested) {
            let limit = self.rect.bottom() - self.rows.top() - self.height * 2.;
            let target = height.min(limit).max(strip.height());
            strip.min.y = self.rect.bottom() - target;
            self.count = ((strip.top() - self.rows.top() + 0.001) / self.height).floor().max(1.) as usize;
            self.rows.max.y = self.rows.top() + self.count as f32 * self.height;
        }
        self
    }

    fn lane(self, i: usize) -> Rect {
        let y = self.rows.top() + i as f32 * self.height;
        Rect::from_min_max(pos2(self.rows.left(), y), pos2(self.rows.right(), y + self.height))
    }
}

fn fraction(rect: Rect, x: f32) -> f64 {
    f64::from((x - rect.left()) / rect.width())
}

fn x_at(rect: Rect, row: Row, ms: f64) -> f32 {
    rect.left() + rect.width() * row.fraction(ms) as f32
}

impl Timeline {
    pub(crate) fn divisor(&self) -> u8 {
        self.snap_divisor.unwrap_or(4)
    }

    pub(crate) fn set_divisor(&mut self, value: u8) {
        if SNAP_DIVISORS.contains(&value) {
            self.snap_divisor = Some(value);
            self.snap_enabled = true;
        }
    }

    pub(crate) fn reset_song(&mut self) {
        *self = Self {
            zoom: self.zoom.preferences(),
            requested: Some(self.time_zoom(View::Rows) as usize),
            plain_waves: self.plain_waves,
            detail_zoom: self.detail_zoom,
            detail_height: self.detail_height,
            snap_enabled: self.snap_enabled,
            snap_divisor: self.snap_divisor,
            ..Self::default()
        };
    }

    pub(crate) fn zoom_in(&mut self) {
        self.zoom_time(View::Rows, 1);
    }
    pub(crate) fn zoom_out(&mut self) {
        self.zoom_time(View::Rows, -1);
    }
    pub(crate) fn reset_zoom(&mut self) {
        self.requested = Some(1);
    }
    pub(crate) fn follow(&mut self) {
        self.manual = false;
    }

    fn refresh(&mut self, doc: &Document) {
        if self.revision == Some(doc.revision) && self.source.as_ptr() == Arc::as_ptr(&doc.source) {
            return;
        }
        let changed = self.source.as_ptr() != Arc::as_ptr(&doc.source);
        if changed {
            self.reset_song();
            self.source = Arc::downgrade(&doc.source);
        }
        let anchor = if changed { 0. } else { self.grid.row(self.top).time(0.5) };
        let scale = self.grid.scale.max(1);
        let bars = &doc.count.bars;
        self.grid = if let Some(last) = bars.last() {
            Grid::new(bars.iter().map(|bar| bar.start_ms).chain([last.end_ms]), doc.duration_ms)
        } else {
            Grid::new(doc.beats.iter().filter(|b| b.index == 0).map(|b| b.time_ms), doc.duration_ms)
        };
        if !changed {
            self.grid.zoom(scale, anchor, 0.5);
            self.top = self.grid.index(anchor);
        }
        self.revision = Some(doc.revision);
        self.cache = paint::Cache::default();
        self.resize = None;
        self.gesture = None;
        self.detail_drag = None;
    }

    fn hit(&self, area: Area, doc: &Document, p: Pos2, overview: bool) -> Option<Hit> {
        if overview {
            let (start, end) = self.overview_span(doc.duration_ms);
            return Some(Hit { time: start + fraction(area.overview, p.x).clamp(0., 1.) * (end - start), beat: None, lane: None });
        }
        let lane = (((p.y - area.rows.top()) / area.height).floor() as usize).min(area.count - 1);
        let last = self.grid.len() - 1 - self.top;
        if lane > last && self.gesture.is_none() {
            return None;
        }
        let lane = lane.min(last);
        let row = self.grid.row(self.top + lane);
        let time = row.time(fraction(area.rows, p.x)).clamp(0., doc.duration_ms);
        let j = doc.beats.partition_point(|b| b.time_ms < time);
        let beat = doc.beats[j.saturating_sub(1)..(j + 1).min(doc.beats.len())]
            .iter()
            .filter(|b| (0. ..=doc.duration_ms).contains(&b.time_ms) && (x_at(area.rows, row, b.time_ms) - p.x).abs() <= 6.)
            .min_by(|a, b| (a.time_ms - time).abs().total_cmp(&(b.time_ms - time).abs()))
            .copied();
        Some(Hit { time, beat, lane: Some(lane) })
    }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
        let Some(doc) = session.song.as_ref() else {
            self.reset_song();
            return;
        };
        if rect.width() < 160. || rect.height() < 120. || doc.duration_ms <= 0. {
            self.resize = None;
            self.gesture = None;
            self.detail_drag = None;
            return;
        }
        self.refresh(doc);
        let base = Area::with_height(rect, self.row_height() as f32);
        let mut area = base.resized(self.detail_height);
        let now = session.player.position_ms();
        let (pointer, pressed, down, released, mods, escape) = ui.input(|s| {
            (
                s.pointer.interact_pos(),
                s.pointer.primary_pressed(),
                s.pointer.primary_down(),
                s.pointer.primary_released(),
                s.modifiers,
                s.key_pressed(egui::Key::Escape),
            )
        });
        let blocked = !ui.is_enabled() || egui::Popup::is_any_open(ui.ctx());
        if blocked {
            self.gesture = None;
            self.detail_drag = None;
        }
        let mut hover = pointer.filter(|_| response.contains_pointer() && !blocked);
        let grip = area.detail.filter(|r| self.gesture.is_none() && self.detail_drag.is_none() && hover.is_some_and(|p| divider(*r).contains(p)));
        if pressed && let (Some(strip), Some(p)) = (grip, hover) {
            self.resize = Some(Resize { start_y: p.y, height: strip.height() });
        }
        if self.resize.is_some() || grip.is_some() {
            hover = None;
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
        }
        let mut keep_resize = false;
        if let Some(drag) = &self.resize
            && !blocked
            && !escape
            && (down || released)
            && let Some(p) = ui.input(|s| s.pointer.hover_pos())
            && let Some(strip) = base.detail
        {
            keep_resize = down && !released;
            let delta = drag.start_y - p.y;
            if delta.abs() >= 1. {
                let height = (drag.height + delta).min(EXPANDED);
                let requested = (height > strip.height()).then_some(height);
                area = base.resized(requested);
                if released {
                    self.detail_height = requested;
                }
            }
        }
        let timeline_hover = hover.filter(|p| area.detail.is_none_or(|r| !r.contains(*p)));
        self.navigate(ui, area, hover, now, doc.duration_ms, session.player.is_playing());
        let divisor = self.divisor();
        let enabled = self.snap_enabled;
        let snap = enabled.then(|| SnapGrid::new(&doc.sheet.lines, doc.duration_ms, divisor));
        let tick = |time| snap.and_then(|grid| grid.nearest(time)).map(|t| t.time_ms);
        let raw = timeline_hover.and_then(|p| {
            if !area.overview.contains(p) && !area.rows.contains(p) {
                return None;
            }
            self.hit(area, doc, p, area.overview.contains(p))
        });
        let hit = raw.map(|mut h| {
            if !mods.alt
                && self.gesture.is_none_or(|g| !g.lock)
                && let Some(time) = tick(h.time)
            {
                h.time = time;
                h.beat = h.beat.filter(|b| (b.time_ms - time).abs() < 1e-5);
            }
            h
        });
        if let Some(h) = hit {
            ui.ctx().set_cursor_icon(if h.beat.is_some() && !mods.shift { egui::CursorIcon::ResizeHorizontal } else { egui::CursorIcon::Crosshair });
            if pressed && let (Some(origin), Some(start)) = (hover, raw) {
                // Keep both endpoints raw so Alt can bypass snap mid-gesture.
                self.gesture = Some(Gesture { origin, hit: Hit { beat: h.beat, ..start }, select: mods.shift, lock: mods.alt });
            }
        }
        if escape || !ui.is_enabled() || !(down || released) {
            self.gesture = None;
        }
        let mut seek = None;
        let mut edit = None;
        let mut preview = None;
        if let (Some(g), Some(p)) = (self.gesture, pointer)
            && let Some(target) = self.hit(area, doc, p, g.hit.lane.is_none())
        {
            let lock = g.lock || mods.alt;
            let grid_time = |time| if lock { None } else { tick(time) };
            let grid = grid_time(target.time);
            if g.select {
                let (a, b) = (grid_time(g.hit.time).unwrap_or(g.hit.time), grid.unwrap_or(target.time));
                self.selection = (a != b).then_some((a.min(b), a.max(b)));
            } else if let Some(beat) = g.hit.beat.filter(|_| g.origin.distance(p) >= 2.) {
                let snap = if lock || enabled { grid } else { doc.snap(target.time) };
                let to_ms = snap.unwrap_or(target.time).clamp(0., doc.duration_ms);
                preview = Some(paint::Preview { beat, to_ms, lane: target.lane.unwrap_or(0), lock, snapped: snap.is_some(), grid: grid.is_some() });
                if released {
                    edit = if grid.is_some() {
                        Some(Edit::DragGrid { from_ms: beat.time_ms, to_ms, divisor })
                    } else if lock || !enabled {
                        Some(Edit::Drag { from_ms: beat.time_ms, to_ms, lock })
                    } else {
                        None
                    };
                }
            } else if g.hit.beat.is_none() || released {
                let time = if enabled { grid.unwrap_or(target.time) } else { g.hit.beat.map_or(target.time, |beat| beat.time_ms) };
                seek = Some(time);
                if g.hit.lane.is_none() {
                    self.top = self.grid.index(time).saturating_sub(area.count / 3).min(self.grid.len().saturating_sub(area.count));
                    self.follow();
                }
            }
        }
        if released {
            self.gesture = None;
        }
        let shown_time = seek.unwrap_or(now);
        self.paint(ui, area, doc, shown_time, hit, preview);
        if let Some(strip) = area.detail {
            if let Some(change) = self.detail(ui, strip, doc, shown_time, hover) {
                edit = Some(change);
            }
        } else {
            self.detail_drag = None;
        }
        if !keep_resize {
            self.resize = None;
        }
        if let Some(t) = seek {
            session.seek(t);
        }
        if let Some(edit) = edit {
            session.edit(edit);
            ui.ctx().request_repaint();
        }
    }
}

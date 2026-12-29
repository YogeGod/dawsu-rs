//! The overview and every stacked row share one sound-time transform.
mod paint;
mod rows;
#[cfg(test)]
mod tests;

use dawsu_timing_session::{Beat, Document, Edit, Session, Source};
use eframe::egui::{self, Pos2, Rect, pos2};
use rows::{Grid, Row};
use std::sync::{Arc, Weak};

const HEIGHT: f32 = 28.;
const MAX_ZOOM: usize = 16;

#[derive(Default)]
pub(crate) struct Timeline {
    pub(crate) selection: Option<(f64, f64)>,
    source: Weak<Source>,
    revision: Option<u64>,
    grid: Grid,
    top: usize,
    manual: bool,
    playing: bool,
    wheel: f32,
    zoom_delta: f32,
    requested: Option<usize>,
    gesture: Option<Gesture>,
    cache: paint::Cache,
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
    count: usize,
}

impl Area {
    fn new(rect: Rect) -> Self {
        let overview = Rect::from_min_max(rect.min + egui::vec2(12., 3.), pos2(rect.right() - 12., rect.top() + (rect.height() * 0.14).clamp(54., 88.)));
        let rows = Rect::from_min_max(pos2(rect.left() + 112., overview.bottom() + 30.), rect.max - egui::vec2(12., 0.));
        let count = (rows.height() / HEIGHT).floor().max(1.) as usize;
        Self { rect, overview, rows, count }
    }

    fn lane(self, i: usize) -> Rect {
        let y = self.rows.top() + i as f32 * HEIGHT;
        Rect::from_min_max(pos2(self.rows.left(), y), pos2(self.rows.right(), y + HEIGHT))
    }
}

fn fraction(rect: Rect, x: f32) -> f64 {
    f64::from((x - rect.left()) / rect.width())
}

fn x_at(rect: Rect, row: Row, ms: f64) -> f32 {
    rect.left() + rect.width() * row.fraction(ms) as f32
}

impl Timeline {
    pub(crate) fn zoom_in(&mut self) {
        self.requested = Some((self.grid.scale.max(1) * 2).min(MAX_ZOOM));
    }
    pub(crate) fn zoom_out(&mut self) {
        self.requested = Some((self.grid.scale / 2).max(1));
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
            *self = Self::default();
            self.source = Arc::downgrade(&doc.source);
        }
        let anchor = if changed { 0. } else { self.grid.row(self.top).time(0.5) };
        let scale = self.grid.scale.max(1);
        self.grid = Grid::new(doc.beats.iter().filter(|b| b.index == 0).map(|b| b.time_ms), doc.duration_ms);
        if !changed {
            self.grid.zoom(scale, anchor, 0.5);
            self.top = self.grid.index(anchor);
        }
        self.revision = Some(doc.revision);
        self.cache = paint::Cache::default();
        self.gesture = None;
    }

    fn hit(&self, area: Area, doc: &Document, p: Pos2, overview: bool) -> Option<Hit> {
        if overview {
            return Some(Hit { time: fraction(area.overview, p.x).clamp(0., 1.) * doc.duration_ms, beat: None, lane: None });
        }
        let lane = (((p.y - area.rows.top()) / HEIGHT).floor() as usize).min(area.count - 1);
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

    fn navigate(&mut self, ui: &egui::Ui, area: Area, hover: Option<Pos2>, now: f64, playing: bool) {
        if playing && !self.playing {
            self.follow();
        }
        self.playing = playing;
        if self.gesture.is_some() {
            return;
        }
        if hover.is_some() {
            let (scroll, zoom) = ui.input(|s| (s.smooth_scroll_delta().y, s.zoom_delta()));
            self.wheel -= scroll / HEIGHT;
            let steps = self.wheel.trunc() as isize;
            if steps != 0 {
                self.wheel -= steps as f32;
                self.top = self.top.saturating_add_signed(steps);
                self.manual = true;
            }
            self.zoom_delta += zoom.ln();
            if self.zoom_delta.abs() > 0.12 {
                if self.zoom_delta > 0. {
                    self.zoom_in();
                } else {
                    self.zoom_out();
                }
                self.zoom_delta = 0.;
            }
        }
        self.top = self.top.min(self.grid.len().saturating_sub(area.count));
        if let Some(scale) = self.requested.take().filter(|&s| s != self.grid.scale) {
            let (anchor, f, y) = if let Some(p) = hover.filter(|p| area.rows.contains(*p)) {
                self.manual = true;
                let y = (((p.y - area.rows.top()) / HEIGHT) as usize).min(area.count - 1).min(self.grid.len() - 1 - self.top);
                let f = fraction(area.rows, p.x);
                (self.grid.row(self.top + y).time(f), f, y)
            } else {
                let i = self.grid.index(now);
                if (self.top..self.top + area.count).contains(&i) {
                    (now, 0.5, i - self.top)
                } else {
                    let y = (area.count / 2).min(self.grid.len() - 1 - self.top);
                    (self.grid.row(self.top + y).time(0.5), 0.5, y)
                }
            };
            self.grid.zoom(scale, anchor, f);
            self.top = self.grid.index(anchor).saturating_sub(y);
            self.cache = paint::Cache::default();
        }
        let current = self.grid.index(now);
        if !self.manual && !(self.top..self.top + area.count).contains(&current) {
            self.top = current.saturating_sub(area.count / 3);
        }
        self.top = self.top.min(self.grid.len().saturating_sub(area.count));
    }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
        let Some(doc) = session.song.as_ref() else {
            *self = Self::default();
            return;
        };
        if rect.width() < 160. || rect.height() < 120. || doc.duration_ms <= 0. {
            return;
        }
        self.refresh(doc);
        let area = Area::new(rect);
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
        let hover = pointer.filter(|_| response.contains_pointer() && ui.is_enabled());
        self.navigate(ui, area, hover, now, session.player.is_playing());
        let hit = hover.and_then(|p| {
            if !area.overview.contains(p) && !area.rows.contains(p) {
                return None;
            }
            self.hit(area, doc, p, area.overview.contains(p))
        });
        if let Some(h) = hit {
            ui.ctx().set_cursor_icon(if h.beat.is_some() && !mods.shift { egui::CursorIcon::ResizeHorizontal } else { egui::CursorIcon::Crosshair });
            if pressed && let Some(origin) = hover {
                self.gesture = Some(Gesture { origin, hit: h, select: mods.shift, lock: mods.alt });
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
            if g.select {
                let (a, b) = (g.hit.time, target.time);
                self.selection = (a != b).then_some((a.min(b), a.max(b)));
            } else if let Some(beat) = g.hit.beat.filter(|_| g.origin.distance(p) >= 2.) {
                let lock = g.lock || mods.alt;
                let snap = if lock { None } else { doc.snap(target.time) };
                let to_ms = snap.unwrap_or(target.time).clamp(0., doc.duration_ms);
                preview = Some(paint::Preview { beat, to_ms, lane: target.lane.unwrap_or(0), lock, snapped: snap.is_some() });
                if released {
                    edit = Some(Edit::Drag { from_ms: beat.time_ms, to_ms, lock });
                }
            } else if g.hit.beat.is_none() || released {
                seek = Some(target.time);
                if g.hit.lane.is_none() {
                    self.top = self.grid.index(target.time).saturating_sub(area.count / 3).min(self.grid.len().saturating_sub(area.count));
                    self.follow();
                }
            }
        }
        if released {
            self.gesture = None;
        }
        self.paint(ui, area, doc, seek.unwrap_or(now), hit, preview);
        if let Some(t) = seek {
            session.seek(t);
        }
        if let Some(edit) = edit {
            session.edit(edit);
            ui.ctx().request_repaint();
        }
    }
}

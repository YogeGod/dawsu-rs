use super::*;
use egui::{Event, Key, MouseWheelUnit};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum View {
    Overview,
    Rows,
    Detail,
}

#[derive(Default)]
pub(super) struct Zoom {
    gain: [i8; 3],
    height: Option<u32>,
    // Fractions of the song, independent of the current UI width.
    start: f64,
    power: u8,
    playhead: f64,
    scroll: f32,
    time_scroll: [f32; 2],
    gain_scroll: [f32; 3],
    row_step: bool,
    was_manual: bool,
    visible_rows: usize,
}

impl Zoom {
    pub(super) fn preferences(&self) -> Self {
        Self { gain: self.gain, height: self.height, ..Self::default() }
    }

    fn width(&self) -> f64 {
        1. / f64::from(1u32 << self.power)
    }

    fn place(&mut self, start: f64) {
        self.start = start.clamp(0., 1. - self.width());
    }

    fn scale(&mut self, steps: i32, pointer: Option<f64>) {
        let power = i32::from(self.power).saturating_add(steps).clamp(0, 6) as u8;
        if power == self.power {
            return;
        }
        let anchor = pointer.map_or(self.playhead, |f| self.start + f * self.width());
        self.power = power;
        self.place(anchor - pointer.unwrap_or(0.5) * self.width());
    }
}

impl Area {
    fn view(self, p: Pos2) -> View {
        if self.overview.contains(p) {
            View::Overview
        } else if self.detail.is_some_and(|r| r.contains(p)) {
            View::Detail
        } else {
            View::Rows
        }
    }
}

fn steps(total: &mut f32, delta: f32) -> i32 {
    *total += delta;
    let n = total.trunc() as i32;
    *total = total.fract();
    n
}

impl Timeline {
    pub(crate) fn time_zoom(&self, view: View) -> u32 {
        match view {
            View::Overview => 1 << self.zoom.power,
            View::Rows => self.requested.unwrap_or(self.grid.scale).max(1) as u32,
            View::Detail => 1 << self.detail_zoom,
        }
    }

    pub(crate) fn wave_gain(&self, view: View) -> f32 {
        2f32.powi(i32::from(self.zoom.gain[view as usize]))
    }

    pub(crate) fn zoom_time(&mut self, view: View, steps: i32) {
        match view {
            View::Overview => self.zoom.scale(steps, None),
            View::Rows => {
                let power = self.time_zoom(view).ilog2() as i32;
                self.zoom.row_step = true;
                self.requested = Some(1 << power.saturating_add(steps).clamp(0, MAX_ZOOM.ilog2() as i32));
            }
            View::Detail => self.detail_zoom = i32::from(self.detail_zoom).saturating_add(steps).clamp(0, 4) as u8,
        }
    }

    pub(crate) fn zoom_gain(&mut self, view: View, steps: i32) {
        let gain = &mut self.zoom.gain[view as usize];
        *gain = i32::from(*gain).saturating_add(steps).clamp(-2, 4) as i8;
    }

    pub(crate) fn reset_view(&mut self, view: View) {
        self.zoom.gain[view as usize] = 0;
        self.zoom.gain_scroll[view as usize] = 0.;
        match view {
            View::Overview => {
                self.zoom.scale(-6, None);
                self.zoom.time_scroll[0] = 0.;
            }
            View::Rows => {
                self.reset_zoom();
                self.zoom.row_step = false;
                self.follow();
                self.zoom.height = None;
                self.zoom.scroll = 0.;
                self.zoom.time_scroll[1] = 0.;
            }
            View::Detail => {
                self.detail_zoom = 0;
                self.detail_scroll = 0.;
            }
        }
    }

    pub(crate) fn row_height(&self) -> u32 {
        self.zoom.height.unwrap_or(HEIGHT as u32)
    }
    pub(crate) fn set_row_height(&mut self, h: u32) {
        if matches!(h, 28 | 42 | 56 | 84) {
            self.zoom.height = Some(h);
        }
    }

    pub(super) fn overview_span(&self, duration_ms: f64) -> (f64, f64) {
        (self.zoom.start * duration_ms, (self.zoom.start + self.zoom.width()) * duration_ms)
    }

    fn keyboard(&mut self, ui: &egui::Ui, view: View) {
        if ui.ctx().egui_wants_keyboard_input() {
            return;
        }
        let key = ui.input_mut(|input| {
            let (key, mods) = input.events.iter().find_map(|e| {
                let Event::Key { key, pressed: true, modifiers, .. } = e else { return None };
                (modifiers.ctrl
                    && !modifiers.alt
                    && !modifiers.shift
                    && matches!(key, Key::ArrowLeft | Key::ArrowRight | Key::ArrowDown | Key::ArrowUp | Key::Num0))
                .then_some((*key, *modifiers))
            })?;
            input.consume_key(mods, key);
            Some(key)
        });
        match key {
            Some(Key::ArrowLeft) => self.zoom_time(view, -1),
            Some(Key::ArrowRight) => self.zoom_time(view, 1),
            Some(Key::ArrowDown) => self.zoom_gain(view, -1),
            Some(Key::ArrowUp) => self.zoom_gain(view, 1),
            Some(Key::Num0) => self.reset_view(view),
            _ => {}
        }
    }

    // Only raw wheel events carry the original modifiers. Smoothed deltas can
    // outlive both a modifier release and a move to a different pane.
    fn wheel_input(&mut self, ui: &egui::Ui, area: Area, p: Pos2) {
        let view = area.view(p);
        ui.input(|input| {
            for event in &input.events {
                let Event::MouseWheel { unit, delta, modifiers, .. } = event else { continue };
                let d = if delta.y != 0. { delta.y } else { delta.x };
                if d == 0. {
                    continue;
                }
                let amount = if *unit == MouseWheelUnit::Point { d / 40. } else { d.signum() };
                if modifiers.shift {
                    let n = steps(&mut self.zoom.gain_scroll[view as usize], amount);
                    self.zoom_gain(view, n);
                } else if modifiers.alt || modifiers.ctrl || modifiers.command || view == View::Detail {
                    let total = match view {
                        View::Overview => &mut self.zoom.time_scroll[0],
                        View::Rows => &mut self.zoom.time_scroll[1],
                        View::Detail => &mut self.detail_scroll,
                    };
                    let n = steps(total, amount);
                    if view == View::Overview {
                        self.zoom.scale(n, Some(fraction(area.overview, p.x)));
                    } else if n != 0 {
                        self.zoom_time(view, n);
                    }
                } else if view == View::Overview && self.zoom.power > 0 {
                    self.zoom.place(self.zoom.start - f64::from(amount) * self.zoom.width() / 8.);
                } else {
                    let lines = if *unit == MouseWheelUnit::Point { d / area.height } else { d };
                    let n = steps(&mut self.zoom.scroll, -lines);
                    if n != 0 {
                        self.top = self.top.saturating_add_signed(n as isize);
                        self.manual = true;
                    }
                }
            }
        });
    }

    pub(super) fn navigate(&mut self, ui: &egui::Ui, area: Area, hover: Option<Pos2>, now: f64, duration: f64, playing: bool) {
        if playing && !self.playing {
            self.follow();
        }
        self.playing = playing;
        self.zoom.playhead = (now / duration).clamp(0., 1.);
        if self.gesture.is_some() || self.detail_drag.is_some() {
            return;
        }
        if playing && !(self.zoom.start..=self.zoom.start + self.zoom.width()).contains(&self.zoom.playhead) {
            self.zoom.place(self.zoom.playhead - self.zoom.width() / 4.);
        }
        if self.resize.is_none() && ui.is_enabled() && !egui::Popup::is_any_open(ui.ctx()) && !ui.input(|s| s.pointer.any_down()) {
            self.keyboard(ui, hover.map_or(View::Rows, |p| area.view(p)));
            if let Some(p) = hover {
                self.wheel_input(ui, area, p);
            }
        }
        self.top = self.top.min(self.grid.len().saturating_sub(area.count));
        // A step down to 1x still belongs to the pointer. The toolbar reset
        // and Ctrl+0 request 1x directly, even when already at that scale.
        let step = std::mem::take(&mut self.zoom.row_step);
        let reset = self.requested == Some(1) && !step;
        if reset {
            self.follow();
        }
        if let Some(scale) = self.requested.take().filter(|&s| s != self.grid.scale) {
            let (anchor, f, y) = if reset {
                (now, 0.5, area.count / 2)
            } else if let Some(p) = hover.filter(|p| area.rows.contains(*p)) {
                self.manual = true;
                let y = (((p.y - area.rows.top()) / area.height) as usize).min(area.count - 1).min(self.grid.len() - 1 - self.top);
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
            self.cache.clear_rows();
        }
        let current = self.grid.index(now);
        if !self.manual {
            if reset || self.zoom.was_manual || self.zoom.visible_rows != area.count {
                self.top = current.saturating_sub(area.count / 2);
            } else if !(self.top..self.top + area.count).contains(&current) {
                self.top = current.saturating_sub(area.count / 3);
            }
        }
        self.zoom.was_manual = self.manual;
        self.zoom.visible_rows = area.count;
        self.top = self.top.min(self.grid.len().saturating_sub(area.count));
    }
}

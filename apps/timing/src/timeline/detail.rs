//! A fixed sound-time ruler. Only the center handle can start a beat edit.
use super::*;
use crate::theme::{AMBER, BG, CYAN, DIM, EDGE, INK, MAJOR, PANEL, Symbol, TEAL, clock, icon_button, semibold, tick_color};
use dawsu_timing_session::Attack;
use egui::{Align2, FontId, Painter, Stroke, vec2};

#[cfg(test)]
mod grid_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod zoom_tests;

const RADIUS: f64 = 60.;

fn nearest<T: Copy>(items: &[T], at: f64, duration: f64, time: impl Fn(&T) -> f64) -> Option<T> {
    closest(items, at.clamp(0., duration), time, 0. ..=duration)
}

fn closest<T: Copy>(items: &[T], at: f64, time: impl Fn(&T) -> f64, range: impl std::ops::RangeBounds<f64>) -> Option<T> {
    let i = items.partition_point(|item| time(item) < at);
    items[i.saturating_sub(1)..(i + 1).min(items.len())]
        .iter()
        .filter(|item| range.contains(&time(item)))
        .min_by(|a, b| (time(a) - at).abs().total_cmp(&(time(b) - at).abs()))
        .copied()
}

pub(crate) fn edit_beat(doc: &Document, at_ms: f64) -> Option<Beat> {
    nearest(&doc.beats, at_ms, doc.duration_ms, |b| b.time_ms)
}

/// Keep the cursor time for commands that also look for a mark at that time.
pub(crate) fn edit_time(doc: &Document, at_ms: f64) -> f64 {
    if let Some(b) = closest(&doc.beats, at_ms, |b| b.time_ms, ..)
        && !(0. ..=doc.duration_ms).contains(&b.time_ms)
        && let Some(playable) = edit_beat(doc, at_ms)
    {
        return playable.time_ms;
    }
    at_ms
}

#[derive(Clone, Copy)]
struct Scale {
    radius: f64,
}

impl Scale {
    fn new(zoom: u8) -> Self {
        Self { radius: RADIUS / f64::from(1u32 << zoom) }
    }

    fn x(self, wave: Rect, delta: f64) -> f32 {
        wave.center().x + wave.width() * (delta / (2. * self.radius)) as f32
    }

    fn drag_target(self, doc: &Document, at: f64, raw: f64, lock: bool) -> Option<(f64, &'static str)> {
        let bounds = (at - self.radius).max(0.)..=(at + self.radius).min(doc.duration_ms);
        let raw = raw.clamp(*bounds.start(), *bounds.end());
        if lock {
            return Some((raw, "Lock"));
        }
        // Edit::Drag snaps again, so passing the unsnapped position cannot bypass an off-scale hit.
        match doc.snap(raw) {
            Some(hit) => bounds.contains(&hit).then_some((hit, "Mix snap")),
            None => Some((raw, "Move")),
        }
    }
}

#[cfg(test)]
fn drag_target(doc: &Document, at: f64, raw: f64, lock: bool) -> Option<(f64, &'static str)> {
    Scale::new(0).drag_target(doc, at, raw, lock)
}

fn offset(hits: &[Attack], at: f64, duration: f64) -> Option<f64> {
    let delta = nearest(hits, at, duration, |hit| hit.time_ms)?.time_ms - at;
    (delta.abs() <= RADIUS).then_some(delta)
}

fn plot(strip: Rect) -> Rect {
    Rect::from_min_max(strip.min + vec2(24., 59.), strip.max - vec2(24., 23.))
}

fn has_neighbors(doc: &Document, at: f64) -> bool {
    let i = doc.beats.partition_point(|b| b.time_ms < at);
    i > 0 && doc.beats[i - 1].time_ms >= 0. && doc.beats.get(i + 1).is_some_and(|b| b.time_ms <= doc.duration_ms)
}

#[cfg(test)]
fn x(wave: Rect, delta: f64) -> f32 {
    Scale::new(0).x(wave, delta)
}

#[derive(Clone, Copy)]
pub(super) struct Drag {
    beat: Beat,
    wave: Rect,
    zoom: u8,
    plain: bool,
    origin: f32,
    lock: bool,
}

impl Timeline {
    fn detail_controls(&mut self, ui: &mut egui::Ui, strip: Rect) {
        let rect = Rect::from_min_size(strip.min + vec2(12., 28.), vec2(270., 26.));
        let mut row = ui.new_child(egui::UiBuilder::new().id_salt("detail-controls").max_rect(rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
        row.spacing_mut().item_spacing.x = 4.;
        if self.detail_drag.is_some() || self.gesture.is_some() || self.resize.is_some() || egui::Popup::is_any_open(ui.ctx()) {
            row.disable();
        }
        for (section, icon, label, help) in [
            (false, Symbol::OneBeat, "One beat", "Move only this beat. Both neighboring beats must be inside the song and stay in place."),
            (
                true,
                Symbol::Section,
                "Section",
                "Moves other beats too, like dragging in the rows. Without marks, the whole timing section shifts. A second anchor sets the tempo between them.",
            ),
        ] {
            if icon_button(&mut row, icon, label, help, true, self.section_drag == section, true, 88., 26.).clicked() {
                self.section_drag = section;
            }
        }
        let reset = "Reset detail time to ±60 ms and waveform height to 1×. You can also right-click the waveform.";
        if icon_button(&mut row, Symbol::Fit, "Reset detail zoom", reset, true, false, false, 28., 26.).clicked() {
            self.reset_view(View::Detail);
        }
        let expanded = self.detail_height.is_some();
        let label = if expanded { "Collapse beat detail" } else { "Expand beat detail" };
        let (button, response) = row.allocate_exact_size(vec2(28., 26.), egui::Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, row.is_enabled(), label));
        let hot = response.hovered() || response.has_focus();
        let painter = row.painter();
        painter.rect_filled(button, 4, if hot { MAJOR } else { EDGE });
        for side in [-1., 1.] {
            let tip = button.center() + vec2(0., side * if expanded { 2. } else { 7. });
            let dy = side * if expanded { 5. } else { -5. };
            for dx in [-5., 5.] {
                painter.line_segment([tip, tip + vec2(dx, dy)], (1.6, if hot || expanded { CYAN } else { INK }));
            }
        }
        if response.on_hover_text(format!("{label} · Drag the divider to adjust height")).clicked() {
            self.detail_height = (!expanded).then_some(EXPANDED);
            ui.ctx().request_repaint();
        }
    }

    pub(super) fn detail(&mut self, ui: &mut egui::Ui, strip: Rect, doc: &Document, now: f64, hover: Option<Pos2>) -> Option<Edit> {
        let p = ui.painter_at(strip);
        p.rect_filled(strip, 0, PANEL);
        p.hline(strip.x_range(), strip.top(), (1., MAJOR));
        let grip = Rect::from_center_size(strip.center_top() + vec2(0., 3.), vec2(48., 3.));
        let hot = self.resize.is_some() || ui.rect_contains_pointer(divider(strip));
        p.rect_filled(grip, 2, if hot { CYAN } else { DIM });
        let Some(beat) = edit_beat(doc, now) else {
            self.detail_drag = None;
            p.text(strip.center(), Align2::CENTER_CENTER, "Beat detail unavailable · No beat in the song", semibold(14.), DIM);
            return None;
        };
        let wave = plot(strip);
        let at = beat.time_ms;
        let locked =
            nearest(&doc.sheet.marks, at, doc.duration_ms, |m| m.time_ms).is_some_and(|m| m.locked && (m.time_ms - at).abs() <= doc.sheet.tolerance_ms);
        self.detail_controls(ui, strip);
        let boundary = !self.section_drag && !has_neighbors(doc, at);
        let enabled = ui.is_enabled() && !self.playing && !locked && !boundary && self.gesture.is_none();
        let hot = enabled && hover.is_some_and(|pos| wave.contains(pos) && (pos.x - wave.center().x).abs() <= 10.);
        let (pressed, down, released, cancel, mods) =
            ui.input(|s| (s.pointer.primary_pressed(), s.pointer.primary_down(), s.pointer.primary_released(), s.key_pressed(egui::Key::Escape), s.modifiers));
        if ui.is_enabled()
            && self.gesture.is_none()
            && self.detail_drag.is_none()
            && !down
            && !released
            && hover.is_some_and(|p| strip.contains(p))
            && ui.input(|s| s.pointer.secondary_clicked())
        {
            self.reset_view(View::Detail);
        }
        let scale = Scale::new(self.detail_zoom);
        if !enabled
            || cancel
            || !(down || released)
            || self.detail_drag.is_some_and(|d| d.beat != beat || d.wave != wave || d.zoom != self.detail_zoom || d.plain != self.plain_waves)
        {
            self.detail_drag = None;
        } else if hot
            && pressed
            && !mods.shift
            && let Some(origin) = hover
        {
            self.detail_drag = Some(Drag { beat, wave, zoom: self.detail_zoom, plain: self.plain_waves, origin: origin.x, lock: mods.alt });
        }
        if hot || self.detail_drag.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }

        let delta = offset(&doc.analysis.attacks, at, doc.duration_ms);
        let scope = if !self.section_drag {
            "One beat"
        } else if doc.sheet.marks.is_empty() {
            "Shift section"
        } else {
            "Re-time section"
        };
        let mut hint = if locked {
            "Locked"
        } else if self.playing {
            "Pause to adjust"
        } else if boundary {
            "Needs a beat on each side · Try Section"
        } else if self.snap_enabled && self.section_drag {
            "Mix snap · Moves other beats · Alt to lock"
        } else if self.snap_enabled {
            "Drag center · Mix snap · Alt to lock"
        } else if self.section_drag {
            "Drag center moves other beats · Alt to lock"
        } else {
            "Drag center · Alt to lock"
        }
        .to_owned();
        if let Some(d) = self.detail_drag {
            let prefix = if d.lock || mods.alt { "Lock · " } else { "" };
            hint = format!("{prefix}{scope} +0.0 ms");
        }
        let mut change = None;
        let mut target = None;
        let mut blocked = false;
        if let (Some(d), Some(pos)) = (self.detail_drag, hover)
            && wave.contains(pos)
            && (pos.x - d.origin).abs() >= 2.
        {
            let raw = at + f64::from((pos.x - d.origin) / wave.width()) * 2. * scale.radius;
            let lock = d.lock || mods.alt;
            if let Some((to_ms, mode)) = scale.drag_target(doc, at, raw, lock) {
                hint = format!("{mode} · {scope} {:+.1} ms", to_ms - at);
                target = Some(to_ms - at);
                if released {
                    change = Some(if self.section_drag { Edit::Drag { from_ms: at, to_ms, lock } } else { Edit::DragBeat { from_ms: at, to_ms, lock } });
                }
            } else {
                blocked = true;
            }
        }
        if released {
            self.detail_drag = None;
        }

        let y = strip.top() + 16.;
        let title = if doc.track.at(now).is_some() { "Map beat" } else { "Beat detail" };
        p.text(pos2(strip.left() + 12., y), Align2::LEFT_CENTER, title, semibold(14.), INK);
        p.text(pos2(strip.left() + 96., y), Align2::LEFT_CENTER, format!("{}.{}   {}", beat.bar, beat.index + 1, clock(at)), FontId::monospace(13.), CYAN);
        let label = match delta {
            None if doc.analysis.attacks.is_empty() => "No attack data".to_owned(),
            None => "No mix attack within 60 ms".to_owned(),
            Some(d) if d.abs() > scale.radius => format!("Mix attack {d:+.1} ms · {}", if d < 0. { "left" } else { "right" }),
            Some(d) if d.abs() < 0.05 => "Mix attack  0.0 ms".to_owned(),
            Some(d) => format!("Mix attack  {:+.1} ms {}", d, if d < 0. { "early" } else { "late" }),
        };
        p.text(pos2(strip.right() - 12., y), Align2::RIGHT_CENTER, label, semibold(14.), if delta.is_some() { TEAL } else { DIM });
        if blocked {
            hint = "Mix snap out of range · Alt to lock".into();
        }
        let warn = blocked || boundary || locked || self.section_drag || self.detail_drag.is_some();
        p.text(pos2(strip.right() - 12., strip.top() + 41.), Align2::RIGHT_CENTER, hint, semibold(12.), if warn { AMBER } else { DIM });

        let gain = self.wave_gain(View::Detail);
        let zoom = self.time_zoom(View::Detail);
        p.text(pos2(strip.left() + 244., y), Align2::LEFT_CENTER, format!("X{zoom}× Y{gain}×"), FontId::monospace(11.), DIM);
        ruler(&p, wave, scale);
        grid_marks(doc, wave, scale, at, self.divisor(), |rect, color| {
            p.rect_filled(rect, 0, color);
        });
        waveform(&p, wave, doc, at, scale, self.plain_waves, gain);
        let pixel = 1. / ui.ctx().pixels_per_point();
        if let Some(d) = delta.filter(|d| d.abs() <= scale.radius) {
            let attack = scale.x(wave, d);
            let top = wave.center_top();
            if (attack - top.x).abs() > 2. * pixel {
                p.rect_filled(Rect::from_two_pos(top, pos2(attack, top.y - 3.)), 0, TEAL);
            }
            p.vline(attack, wave.y_range(), (1.5, TEAL));
            crate::theme::hit_diamond(&p, pos2(attack, wave.bottom() - 5.), 5., TEAL, Stroke::new(1., BG));
        }
        let center = wave.center().x;
        let color = if locked {
            AMBER
        } else if hot || self.detail_drag.is_some() {
            CYAN
        } else {
            INK
        };
        p.vline(center, wave.y_range(), (3. * pixel, BG));
        p.vline(center, wave.y_range(), (pixel, color));
        let top = wave.center_top();
        p.add(egui::Shape::convex_polygon(vec![top - vec2(6., 0.), top + vec2(6., 0.), top + vec2(0., 7.)], color, Stroke::NONE));
        if let Some(d) = target {
            let marker = scale.x(wave, d);
            p.vline(marker, wave.y_range(), (2., AMBER));
            p.circle_filled(pos2(marker, wave.top() + 4.), 4., AMBER);
        }
        change
    }
}

// Reserve the last five points below the time labels. These marks have no hit targets.
fn grid_marks(doc: &Document, wave: Rect, scale: Scale, at: f64, divisor: u8, mut draw: impl FnMut(Rect, egui::Color32)) {
    let grid = SnapGrid::new(&doc.sheet.lines, doc.duration_ms, divisor);
    for tick in grid.between(at - scale.radius, at + scale.radius) {
        let height = match tick.denominator {
            1 if edit_beat(doc, tick.time_ms).is_some_and(|b| b.index == 0 && (b.time_ms - tick.time_ms).abs() < 0.001) => 5.,
            1 => 4.,
            2..=4 => 3.,
            _ => 2.,
        };
        let x = scale.x(wave, tick.time_ms - at);
        let base = wave.bottom() + 22.;
        draw(Rect::from_min_max(pos2(x - 1., base - height), pos2(x + 1., base)), tick_color(tick.denominator));
    }
}

fn ruler(p: &Painter, wave: Rect, scale: Scale) {
    p.rect_filled(wave, 0, BG);
    p.hline(wave.x_range(), wave.center().y, (1., MAJOR));
    for n in -12..=12 {
        let ms = scale.radius * f64::from(n) / 12.;
        let column = scale.x(wave, ms);
        if n % 4 == 0 {
            p.vline(column, wave.y_range(), (1., EDGE));
            let label = if n == 0 { "0 ms".to_owned() } else { format!("{ms:+}") };
            p.text(pos2(column, wave.bottom() + 11.), Align2::CENTER_CENTER, label, FontId::monospace(11.), if n == 0 { INK } else { DIM });
        } else {
            p.vline(column, wave.bottom() - 4. ..=wave.bottom(), (1., MAJOR));
        }
    }
}

fn extent(v: f32) -> f32 {
    v.signum() * v.abs().min(1.).sqrt()
}

fn waveform(p: &Painter, wave: Rect, doc: &Document, at: f64, scale: Scale, plain: bool, gain: f32) {
    let pixel = 1. / p.ctx().pixels_per_point();
    let width = (wave.width() / pixel).ceil().clamp(1., 16384.) as usize;
    let columns = wave::columns(doc, at - scale.radius, at + scale.radius, width, false, plain);
    let base = if doc.drum_solo() { CYAN.lerp_to_gamma(TEAL, 0.75) } else { CYAN };
    p.with_clip_rect(wave).add(egui::Shape::mesh(scaled_trace(wave, &columns, pixel, base, gain)));
}

// A vertical envelope collapses to a hairline on steep sample transitions.
// Measure a 1.5-point stroke and its one-device-pixel fringe along the normal.
fn sample_segment(mesh: &mut egui::Mesh, a: (Pos2, egui::Color32), b: (Pos2, egui::Color32), pixel: f32) {
    let tangent = (b.0 - a.0).normalized();
    let normal = vec2(-tangent.y, tangent.x);
    let inner = (0.75 - pixel * 0.5).max(0.);
    let outer = inner + pixel;
    let clear = egui::Color32::TRANSPARENT;
    let start = mesh.vertices.len() as u32;
    for (point, color) in [a, b] {
        for (distance, ink) in [(-outer, clear), (-inner, color), (inner, color), (outer, clear)] {
            mesh.colored_vertex(point + normal * distance, ink);
        }
    }
    for j in start..start + 3 {
        mesh.add_triangle(j, j + 4, j + 5);
        mesh.add_triangle(j, j + 5, j + 1);
    }
}

// An isolated zero between opposite polarities belongs to the trace.
fn zero_crossing(columns: &[wave::Column], i: usize) -> bool {
    if i == 0 || i + 1 == columns.len() {
        return false;
    }
    let left = columns[i - 1];
    let right = columns[i + 1];
    (left.max < 0. && right.min > 0.) || (left.min > 0. && right.max < 0.)
}

#[cfg(test)]
fn trace(wave: Rect, columns: &[wave::Column], pixel: f32, base: egui::Color32) -> egui::Mesh {
    scaled_trace(wave, columns, pixel, base, 1.)
}

fn scaled_trace(wave: Rect, columns: &[wave::Column], pixel: f32, base: egui::Color32, gain: f32) -> egui::Mesh {
    let step = wave.width() / columns.len().max(1) as f32;
    let mid = wave.center().y;
    let height = wave.height() * 0.48;
    let mut mesh = egui::Mesh::default();
    let mut previous = None;
    for (i, v) in columns.iter().enumerate() {
        if v.min == 0. && v.max == 0. && !zero_crossing(columns, i) {
            previous = None;
            continue;
        }
        let x = wave.left() + (i as f32 + 0.5) * step;
        let color = v.tint.map_or(base, |(hue, amount)| base.lerp_to_gamma(hue, amount));
        let peak = if v.onset { color.lerp_to_gamma(egui::Color32::WHITE, 0.8) } else { color.gamma_multiply(0.65) };
        let top = mid - height * extent(v.max * gain);
        let bottom = mid - height * extent(v.min * gain);
        let body = height * extent(v.rms * gain);
        // Keep the RMS core inside the signed envelope, even for an entirely positive or negative column.
        let a = (mid - body).clamp(top, bottom);
        let b = (mid + body).clamp(top, bottom);
        let clear = egui::Color32::TRANSPARENT;
        let envelope = [
            (top - 1.5 * pixel, clear),
            (top - 0.5 * pixel, peak),
            (a - 0.5 * pixel, color),
            (b + 0.5 * pixel, color),
            (bottom + 0.5 * pixel, peak),
            (bottom + 1.5 * pixel, clear),
        ]
        .map(|(y, ink)| (pos2(x, y), ink));
        let sample = (bottom - top <= 1.5).then_some((pos2(x, (top + bottom) * 0.5), color));
        if let (Some((_, Some(from))), Some(to)) = (previous, sample) {
            sample_segment(&mut mesh, from, to, pixel);
        } else if let Some((prior, _)) = previous {
            let last = mesh.vertices.len() as u32;
            for (point, ink) in [prior, envelope].into_iter().flatten() {
                mesh.colored_vertex(point, ink);
            }
            let start = last + 6;
            for j in 0..5 {
                mesh.add_triangle(last + j, start + j, start + j + 1);
                mesh.add_triangle(last + j, start + j + 1, last + j + 1);
            }
        } else {
            // Give even a single non-zero sample a visible footprint.
            mesh.add_colored_rect(Rect::from_min_max(pos2(x - step * 0.5, top - pixel * 0.5), pos2(x + step * 0.5, bottom + pixel * 0.5)), color);
        }
        previous = Some((envelope, sample));
        if v.onset {
            let y = if v.max.abs() >= v.min.abs() { top } else { bottom };
            mesh.add_colored_rect(Rect::from_center_size(pos2(x, y), vec2(2. * pixel, 3. * pixel)), peak);
        }
    }
    mesh
}

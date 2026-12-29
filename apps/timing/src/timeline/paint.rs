use super::*;
use egui::{Align2, Color32 as C, FontId, Painter, StrokeKind, TextureHandle, vec2};
use std::collections::HashMap;

use crate::theme::{ACCENT_INK, AMBER as GOLD, BG, BORDER, CYAN, DIM, INK as WHITE, MAJOR, PANEL, RADIUS_MARK, RED, semibold};
const MINT: C = C::from_rgb(79, 222, 167);

#[derive(Default)]
pub(super) struct Cache {
    drum_solo: bool,
    size: [usize; 3],
    waves: HashMap<usize, TextureHandle>,
    labels: Vec<(f64, String)>,
}

pub(super) struct Preview {
    pub beat: Beat,
    pub to_ms: f64,
    pub lane: usize,
    pub lock: bool,
    pub snapped: bool,
}

fn stamp(ms: f64) -> String {
    let n = ms.abs().round() as u64;
    format!("{}{}:{:02}.{:03}", if ms < 0. { "-" } else { "" }, n / 60000, n / 1000 % 60, n % 1000)
}

fn bpm(period: f64) -> String {
    let number = format!("{:.3}", 60000. / period);
    format!("{} BPM", number.trim_end_matches('0').trim_end_matches('.'))
}

fn flag(p: &Painter, at: Pos2, text: &str, color: C, next_x: &mut f32) {
    let galley = p.layout_no_wrap(text.to_owned(), semibold(12.), ACCENT_INK);
    let size = galley.size() + vec2(12., 3.);
    let x = at.x.min(p.clip_rect().right() - size.x).max(p.clip_rect().left());
    if x < *next_x {
        return;
    }
    *next_x = x + size.x + 5.;
    let rect = Rect::from_min_size(pos2(x, at.y), size);
    p.rect_filled(rect, RADIUS_MARK, color);
    p.galley_with_override_text_color(rect.min + vec2(6., 1.), galley, ACCENT_INK);
}

fn guide(p: &Painter, rect: Rect, x: f32, width: f32, color: C) {
    p.vline(x, rect.y_range(), (width + 1.5, C::from_black_alpha(155)));
    p.vline(x, rect.y_range(), (width, color));
}

fn wave_colors(rms: f32) -> (C, C) {
    let level = rms.clamp(0., 1.).sqrt();
    let envelope = C::from_rgb(32, 63, 91).lerp_to_gamma(C::from_rgb(43, 107, 151), level);
    let body = C::from_rgb(53, 134, 179).lerp_to_gamma(CYAN, level);
    (envelope, body)
}

impl Cache {
    fn prepare(&mut self, ui: &egui::Ui, area: Area, doc: &Document, top: usize) {
        let dpi = ui.ctx().pixels_per_point();
        let limit = ui.input(|s| s.max_texture_side).min(8192);
        let width = |w: f32| ((w * dpi).ceil() as usize).clamp(1, limit);
        let size = [width(area.rows.width()), width(area.overview.width()), width(HEIGHT)];
        if self.size != size {
            self.size = size;
            self.waves.clear();
            self.labels.clear();
            let mut last = -100.;
            for line in &doc.sheet.lines {
                let t = line.time_ms.max(0.);
                let x = t / doc.duration_ms * f64::from(area.overview.width());
                if t <= doc.duration_ms && x >= last + 88. {
                    self.labels.push((t, bpm(line.beat_ms)));
                    last = x;
                }
            }
        }
        let changed = self.drum_solo != doc.drum_solo();
        self.drum_solo = doc.drum_solo();
        self.waves.retain(|&i, _| i == usize::MAX || (!changed && (top.saturating_sub(32)..top + area.count + 32).contains(&i)));
    }

    fn wave(&mut self, p: &Painter, doc: &Document, rect: Rect, key: usize, start: f64, end: f64) {
        let width = self.size[usize::from(key == usize::MAX)];
        let texture = self.waves.entry(key).or_insert_with(|| {
            let height = ((rect.height() * p.ctx().pixels_per_point()).round() as usize).clamp(2, 256);
            let mut image = egui::ColorImage::filled([width, height], C::TRANSPARENT);
            let waveform = if key == usize::MAX { &doc.waveform } else { doc.display_waveform() };
            let pixels = waveform.pixels(start, (end - start) / width as f64, width);
            let half = height as f32 * 0.5;
            for (x, pixel) in pixels.into_iter().enumerate() {
                let Some(v) = pixel else { continue };
                let peak = v.max.abs().max(v.min.abs());
                if peak < 0.001 {
                    continue;
                }
                let (envelope, body) = wave_colors(v.rms);
                let body = if self.drum_solo && key != usize::MAX { body.lerp_to_gamma(MINT, 0.75) } else { body };
                // Keep low-level detail while giving dense passages more headroom than a square root.
                let extent = |a: f32| half * (0.65 * a + 0.35 * a.sqrt());
                let radius = extent(v.rms).max(0.55);
                let top = (half - extent(v.max.max(0.))) as usize;
                let bottom = ((half + extent((-v.min).max(0.))).ceil() as usize).min(height);
                for y in top..bottom {
                    image[(x, y)] = if (y as f32 + 0.5 - half).abs() < radius { body } else { envelope };
                }
            }
            p.ctx().load_texture("timing-wave", image, egui::TextureOptions::LINEAR)
        });
        p.image(texture.id(), rect, Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)), C::WHITE);
    }
}

impl Timeline {
    pub(super) fn paint(&mut self, ui: &egui::Ui, area: Area, doc: &Document, now: f64, hit: Option<Hit>, preview: Option<Preview>) {
        let p = ui.painter_at(area.rect);
        p.rect_filled(area.rect, 0, BG);
        self.cache.prepare(ui, area, doc, self.top);
        let over = area.overview;
        let x = |t: f64| over.left() + over.width() * (t / doc.duration_ms).clamp(0., 1.) as f32;
        let last = (self.top + area.count).min(self.grid.len());
        let wave = Rect::from_min_max(over.min + vec2(0., 18.), over.max - vec2(0., 6.));
        p.rect_filled(over, RADIUS_MARK, PANEL);
        self.cache.wave(&p, doc, wave, usize::MAX, 0., doc.duration_ms);
        let mut left = x(self.grid.row(self.top).start);
        let right = x(self.grid.row(last - 1).end);
        left = left.min(right - 2.).max(over.left());
        let window = Rect::from_min_max(pos2(left, wave.top()), pos2((left + 2.).max(right), wave.bottom()));
        p.rect_filled(window, 0, C::from_white_alpha(14));
        p.rect_stroke(window, 0, (1., WHITE), StrokeKind::Inside);
        p.hline(over.x_range(), over.bottom() - 2., (3., MAJOR));
        p.hline(over.left()..=x(now), over.bottom() - 2., (3., CYAN));
        let mut next_x = over.left();
        for (t, label) in &self.cache.labels {
            p.vline(x(*t), wave.y_range(), (1.5, RED));
            flag(&p, pos2(x(*t), over.top()), label, RED, &mut next_x);
        }
        if let Some((a, b)) = self.selection {
            p.hline(x(a)..=x(b), over.bottom() - 2., (4., GOLD));
        }
        guide(&p, wave, x(now), 2., WHITE);
        let current = self.grid.index(now);
        let ruler_y = area.rows.top() - 13.;
        p.text(pos2(area.rect.left() + 12., ruler_y), Align2::LEFT_CENTER, format!("{}x", self.grid.scale), FontId::monospace(11.), CYAN);
        for i in self.top..last {
            let lane = area.lane(i - self.top);
            let row = self.grid.row(i);
            let band = Rect::from_x_y_ranges(area.rect.x_range(), lane.y_range());
            let active = i == current;
            if active || i % 2 == 1 {
                p.rect_filled(band, 0, if active { C::from_rgb(38, 38, 42) } else { PANEL });
            }
            let start = row.time(0.);
            let end = row.time(1.);
            let x = |t| x_at(lane, row, t);
            let y = lane.center().y;
            let bar = doc.beat_at(row.start + 1e-5).map_or_else(|| format!("{}", i + 1), |b| b.bar.to_string());
            p.text(pos2(lane.left() - 74., y), Align2::RIGHT_CENTER, bar, FontId::proportional(13.), if active { WHITE } else { DIM });
            p.text(pos2(lane.left() - 9., y), Align2::RIGHT_CENTER, stamp(row.start), FontId::monospace(10.5), if active { WHITE } else { DIM });
            p.hline(lane.x_range(), y, (1., BORDER));
            self.cache.wave(&p, doc, lane.shrink2(vec2(0., 1.)), i, start, end);
            if let Some((a, b)) = self.selection
                && a < end
                && b > start
            {
                let r = Rect::from_x_y_ranges(x(a.max(start))..=x(b.min(end)), lane.y_range());
                p.rect_filled(r, 0, GOLD.gamma_multiply(0.16));
                p.hline(r.x_range(), r.bottom() - 1., (1., GOLD));
            }
            let first = doc.beats.partition_point(|b| b.time_ms < start).saturating_sub(1);
            let mut ruler_x = f32::NEG_INFINITY;
            for (j, b) in doc.beats[first..].iter().take_while(|b| b.time_ms <= end).enumerate() {
                let bx = x(b.time_ms);
                let quarter = b.beat_ms / 4.;
                if x(b.time_ms + quarter) - bx >= 14. {
                    let stop = doc.beats.get(first + j + 1).map_or(end, |next| next.time_ms.min(end));
                    for k in 1..4 {
                        let t = b.time_ms + f64::from(k) * quarter;
                        if t >= start && t < stop - 1e-5 {
                            p.vline(x(t), lane.y_range(), (1., C::from_black_alpha(if k == 2 { 94 } else { 60 })));
                        }
                    }
                }
                if b.time_ms < start {
                    continue;
                }
                let strong = b.index == 0;
                let hover = hit.is_some_and(|h| h.lane == Some(i - self.top) && h.beat == Some(*b));
                let (width, color) = if hover {
                    (2., CYAN)
                } else if strong {
                    (1.5, C::from_white_alpha(185))
                } else {
                    (1., C::from_white_alpha(116))
                };
                guide(&p, lane, bx, width, color);
                if i == self.top && bx > ruler_x + 20. && b.time_ms < row.end - 1e-5 {
                    p.text(pos2(bx, ruler_y), Align2::CENTER_CENTER, b.index + 1, FontId::proportional(13.), if strong { WHITE } else { DIM });
                    ruler_x = bx;
                }
                if hover {
                    p.circle_filled(pos2(bx, y), 5., CYAN);
                }
            }
            let first = doc.sheet.lines.partition_point(|l| l.time_ms < row.start - 1e-5);
            let lines = doc.sheet.lines[first..].iter().take_while(|l| l.time_ms < row.end - 1e-5);
            for line in lines.clone() {
                let lx = x(line.time_ms);
                p.vline(lx, lane.y_range(), (2., RED));
                p.circle_filled(pos2(lx, lane.bottom() - 4.), 4., WHITE);
                p.circle_stroke(pos2(lx, lane.bottom() - 4.), 4., (1.5, RED));
            }
            let marks = &doc.sheet.marks;
            let first = marks.partition_point(|m| m.time_ms < start);
            for m in marks[first..].iter().take_while(|m| m.time_ms < end) {
                let mx = x(m.time_ms);
                if m.locked {
                    p.vline(mx, lane.y_range(), (1.5, GOLD));
                    p.circle_stroke(pos2(mx, y - 3.), 3., (1.5, GOLD));
                    p.rect_filled(Rect::from_center_size(pos2(mx, y + 2.), vec2(9., 7.)), RADIUS_MARK, GOLD);
                } else {
                    p.circle_filled(pos2(mx, y), 4., MINT);
                }
            }
            if active {
                let px = x(now);
                guide(&p, lane, px, 2., WHITE);
                p.add(egui::Shape::convex_polygon(
                    vec![pos2(px - 4., lane.top()), pos2(px + 4., lane.top()), pos2(px, lane.top() + 5.)],
                    WHITE,
                    egui::Stroke::NONE,
                ));
            }
            let mut next_x = lane.left();
            for line in lines {
                flag(&p, pos2(x(line.time_ms) + 3., lane.top()), &bpm(line.beat_ms), RED, &mut next_x);
            }
        }
        if let Some(d) = preview {
            let lane = area.lane(d.lane);
            let px = x_at(lane, self.grid.row(self.top + d.lane), d.to_ms).clamp(lane.left(), lane.right());
            let color = if d.lock {
                GOLD
            } else if d.snapped {
                MINT
            } else {
                CYAN
            };
            p.vline(px, lane.y_range(), (2., color));
            p.circle_filled(pos2(px, lane.center().y), 5., color);
            let mode = if d.lock {
                "Lock"
            } else if d.snapped {
                "Snap"
            } else {
                "Move"
            };
            let marks = &doc.sheet.marks;
            let before = marks.partition_point(|m| m.time_ms < d.beat.time_ms - doc.sheet.tolerance_ms);
            let mut period = d.beat.beat_ms;
            if before > 0 {
                let anchor = marks[before - 1].time_ms;
                let i = doc.beats.partition_point(|b| b.time_ms < anchor - 1e-5);
                let j = doc.beats.partition_point(|b| b.time_ms < d.beat.time_ms - 1e-5);
                if j > i && d.to_ms > anchor {
                    period = (d.to_ms - anchor) / (j - i) as f64;
                }
            }
            let mut next_x = area.rect.left();
            flag(&p, pos2(px + 8., lane.top() - 19.), &format!("{mode}   {:.2} ms   {}", d.to_ms, bpm(period)), color, &mut next_x);
        }
    }
}

#[cfg(test)]
#[test]
fn quiet_and_dense_waveforms_keep_a_distinct_cool_rms_body() {
    let mut previous = 0;
    for rms in [0.002, 0.045, 0.14, 0.35, 0.7, 1.] {
        let (peak, body) = wave_colors(rms);
        for color in [peak, body] {
            assert!(color.r() < color.g() && color.g() < color.b());
        }
        assert!(body.g() >= peak.g() + 60);
        assert!(body.g() > previous);
        previous = body.g();
    }
}

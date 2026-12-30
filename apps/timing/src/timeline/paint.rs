#[cfg(test)]
mod count_tests;
mod tempo;
mod ticks;
use super::*;
use egui::{Align2, Color32 as C, FontId, Painter, StrokeKind, TextureHandle, vec2};
use std::collections::HashMap;

use crate::theme::{ACCENT_INK, AMBER as GOLD, BG, BORDER, CYAN, DIM, INK as WHITE, MAJOR, PANEL, RADIUS_MARK, RED, TEAL, VIOLET, semibold};

impl Row {
    // Zoom bisection can put a split just shy of the bar or meter change.
    fn label_ms(self) -> f64 {
        self.start + 1e-5
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Span {
    start: f64,
    end: f64,
}

impl Span {
    fn contains(self, ms: f64) -> bool {
        (self.start..=self.end).contains(&ms)
    }

    fn clip(self, a: f64, b: f64) -> Option<(f64, f64)> {
        let left = a.min(b).max(self.start);
        let right = a.max(b).min(self.end);
        (left < right).then_some((left, right))
    }

    fn x(self, rect: Rect, ms: f64) -> f32 {
        rect.left() + rect.width() * ((ms - self.start) / (self.end - self.start)) as f32
    }
}

#[derive(Default)]
pub(super) struct Cache {
    drum_solo: bool,
    plain: bool,
    size: [usize; 2],
    gains: [Option<f32>; 2],
    span: Option<Span>,
    waves: HashMap<usize, TextureHandle>,
    trace: tempo::Trace,
}

pub(super) struct Preview {
    pub beat: Beat,
    pub to_ms: f64,
    pub lane: usize,
    pub lock: bool,
    pub snapped: bool,
    pub(super) grid: bool,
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

fn amplify(columns: &mut [wave::Column], gain: f32) {
    if gain != 1. {
        for col in columns {
            col.min = (col.min * gain).clamp(-1., 1.);
            col.max = (col.max * gain).clamp(-1., 1.);
            col.rms = (col.rms * gain).clamp(0., 1.);
        }
    }
}

fn raster(columns: &[wave::Column], height: usize, drums: bool) -> egui::ColorImage {
    let mut image = egui::ColorImage::filled([columns.len(), height], C::TRANSPARENT);
    let half = (height - 1) as f32 * 0.5;
    let extent = |a: f32| {
        let v = a.abs().min(1.);
        half * (0.5 * v + 0.5 * v.sqrt())
    };
    let y = |a: f32| (half - extent(a).copysign(a)).round() as usize;
    let mut previous: Option<(usize, usize, C)> = None;
    for (x, col) in columns.iter().enumerate() {
        if col.min == 0. && col.max == 0. {
            previous = None;
            continue;
        }
        let top = y(col.max);
        let bottom = y(col.min);
        let (mut envelope, mut body) = wave_colors(col.rms);
        if drums {
            envelope = envelope.lerp_to_gamma(TEAL, 0.18);
            body = body.lerp_to_gamma(TEAL, 0.77);
        }
        if let Some((hue, strength)) = col.tint {
            envelope = envelope.lerp_to_gamma(hue, strength * 0.76);
            body = body.lerp_to_gamma(hue, strength);
        }
        // Join steep jumps halfway. Keep each side's color so an attack
        // never tints the preceding sample or crosses a silent gap.
        if let Some((prev_top, prev_bottom, ink)) = previous
            && (top > prev_bottom || bottom < prev_top)
        {
            let (a, b) = if top > prev_bottom { (prev_bottom, top) } else { (prev_top, bottom) };
            let mid = (a + b) / 2;
            for row in a.min(mid)..=a.max(mid) {
                if image[(x - 1, row)] == C::TRANSPARENT {
                    image[(x - 1, row)] = ink;
                }
            }
            for row in b.min(mid)..=b.max(mid) {
                image[(x, row)] = body;
            }
        }
        previous = Some((top, bottom, body));
        let radius = extent(col.rms).max(0.55);
        for row in top..=bottom {
            image[(x, row)] = if top == bottom || (row as f32 - half).abs() <= radius { body } else { envelope };
        }
        if col.onset
            && let Some((hue, strength)) = col.tint
        {
            let cap = if col.max.abs() >= col.min.abs() { top } else { bottom };
            let outer = if cap as f32 <= half { cap.saturating_sub(1) } else { (cap + 1).min(height - 1) };
            image[(x, cap)] = body.lerp_to_gamma(hue, strength);
            image[(x, outer)] = body.lerp_to_gamma(hue.lerp_to_gamma(C::WHITE, 0.8), strength);
        }
    }
    image
}

impl Cache {
    pub(super) fn clear_rows(&mut self) {
        self.waves.retain(|&key, _| key == usize::MAX);
    }

    fn set_gains(&mut self, rows: f32, overview: f32) {
        let gains = [Some(rows), Some(overview)];
        if self.gains != gains {
            self.waves.retain(|&key, _| {
                let i = usize::from(key == usize::MAX);
                self.gains[i] == gains[i]
            });
            self.gains = gains;
        }
    }

    fn prepare(&mut self, ui: &egui::Ui, area: Area, doc: &Document, top: usize, plain: bool) {
        let dpi = ui.ctx().pixels_per_point();
        let limit = ui.input(|s| s.max_texture_side).min(8192);
        let width = |w: f32| ((w * dpi).ceil() as usize).clamp(1, limit);
        let size = [width(area.rows.width()), width(area.overview.width())];
        if self.size[1] != size[1] {
            self.span = None;
        }
        if self.plain != plain {
            self.plain = plain;
            self.waves.clear();
        }
        let changed = self.drum_solo != doc.drum_solo() || self.size[0] != size[0];
        self.size = size;
        self.drum_solo = doc.drum_solo();
        self.waves.retain(|&i, _| i == usize::MAX || (!changed && (top.saturating_sub(32)..top + area.count + 32).contains(&i)));
    }

    fn wave(&mut self, p: &Painter, doc: &Document, rect: Rect, key: usize, start: f64, end: f64) {
        let overview = key == usize::MAX;
        let width = self.size[usize::from(overview)];
        let span = Span { start, end };
        if overview && self.span != Some(span) {
            self.span = Some(span);
            self.trace = tempo::Trace::focused(&doc.sheet.lines, span, width);
            self.waves.remove(&key);
        }
        let height = ((rect.height() * p.ctx().pixels_per_point()).round() as usize).clamp(2, 256);
        if self.waves.get(&key).is_some_and(|texture| texture.size()[1] != height) {
            self.waves.remove(&key);
        }
        let texture = self.waves.entry(key).or_insert_with(|| {
            let mut columns = super::wave::columns(doc, start, end, width, overview, self.plain);
            amplify(&mut columns, self.gains[usize::from(overview)].unwrap_or(1.));
            let image = raster(&columns, height, self.drum_solo && !overview);
            p.ctx().load_texture("timing-wave", image, egui::TextureOptions::LINEAR)
        });
        p.image(texture.id(), rect, Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)), C::WHITE);
    }
}

struct Focus {
    cursor: usize,
    active: usize,
    edit_row: usize,
    beat: Option<Beat>,
}

fn focus(grid: &Grid, doc: &Document, now: f64, playing: bool) -> Focus {
    let cursor = grid.index(now);
    if playing {
        return Focus { cursor, active: cursor, edit_row: cursor, beat: doc.beat_at(now).filter(|b| b.time_ms <= now) };
    }
    let beat = edit_beat(doc, now);
    // A short counted bar can contain no editable map beat at all.
    let edit_row = beat.map_or(cursor, |b| grid.index(b.time_ms));
    let active = if doc.count.bars.is_empty() { edit_row } else { cursor };
    Focus { cursor, active, edit_row, beat }
}

fn show_scope(beat: Option<Beat>, selecting: bool, dragging: bool) -> bool {
    beat.is_some() && !selecting && !dragging
}

fn accents(doc: &Document, row: Row) -> impl Iterator<Item = &dawsu_timing_session::ClickCue> {
    let cues = &doc.count.clicks;
    let first = cues.partition_point(|cue| cue.time_ms < row.start);
    cues[first..].iter().take_while(move |cue| cue.time_ms < row.end).filter(move |cue| doc.track.at(cue.time_ms).is_some())
}

fn rail_hits(lane: Rect, clicks: impl Iterator<Item = (f32, u8)>) -> impl Iterator<Item = (Pos2, f32, u8)> {
    let mut clicks = clicks.peekable();
    let mut previous = f32::NEG_INFINITY;
    let size = (lane.height() / 7.).clamp(4., 7.);
    std::iter::from_fn(move || {
        let (x, level) = clicks.next()?;
        let next = clicks.peek().map_or(f32::INFINITY, |&(x, _)| x);
        // A tempo change can compress only one side of the hit.
        let spacing = (x - previous).min(next - x);
        previous = x;
        let radius = size.min(spacing * 0.35);
        Some((pos2(x, lane.top() + 4. + size), radius, level))
    })
}

fn accent_rail(p: &Painter, doc: &Document, row: Row, lane: Rect) {
    let clicks = accents(doc, row).map(|cue| (x_at(lane, row, cue.time_ms), cue.level));
    for (center, radius, level) in rail_hits(lane, clicks) {
        let color = crate::theme::accent_color(level);
        let (fill, edge) = if level == 0 { (BG, color) } else { (color, BG) };
        crate::theme::hit_diamond(p, center, radius, fill, egui::Stroke::new(radius.min(1.), edge));
    }
}

fn ruler_row(visible: std::ops::Range<usize>, current: usize, lane: Option<usize>) -> usize {
    lane.map(|i| visible.start + i).filter(|i| visible.contains(i)).unwrap_or_else(|| if visible.contains(&current) { current } else { visible.start })
}

fn selection_rect(lane: Rect, row: Row, (a, b): (f64, f64)) -> Rect {
    let left = x_at(lane, row, a.max(row.time(0.)));
    let right = x_at(lane, row, b.min(row.time(1.)));
    // Leave a point of clearance above the tallest subdivision's outline.
    Rect::from_x_y_ranges(left..=right, lane.top()..=lane.bottom() - ticks::strip(lane.height()) - 2.)
}

#[test]
fn selected_span_leaves_fine_ticks_clear_at_every_row_height() {
    let row = Row { start: 500., end: 2500. };
    for height in [28., 42., 56., 84.] {
        let lane = Rect::from_min_size(pos2(20., 100.), vec2(600., height));
        let fill = selection_rect(lane, row, (0., 1500.));
        assert_eq!(fill.left(), lane.left());
        assert_eq!(fill.right(), lane.center().x);
        assert!(fill.contains(lane.center()));
        for rank in [3., 4., 5.] {
            let top = lane.bottom() - 1. - ticks::mark_height(rank, height);
            assert!(fill.bottom() <= top - 1.);
        }
    }
}

fn ruler_ticks(row: Row, lane: Rect) -> Vec<(f32, f64)> {
    let start = row.time(0.);
    let end = row.time(1.);
    let target = (end - start) * 74. / f64::from(lane.width());
    let unit = 10_f64.powf(target.log10().floor());
    let step = [1., 2., 5., 10.].into_iter().map(|m| m * unit).find(|s| *s >= target).unwrap_or(target);
    let first = (start / step).ceil();
    (0..=(lane.width() / 74.).ceil() as usize).map(|i| (first + i as f64) * step).take_while(|&ms| ms <= end).map(|ms| (x_at(lane, row, ms), ms)).collect()
}

impl Timeline {
    pub(super) fn paint(&mut self, ui: &egui::Ui, area: Area, doc: &Document, now: f64, hit: Option<Hit>, preview: Option<Preview>) {
        let bounds = Rect::from_min_max(area.rect.min, pos2(area.rect.right(), area.rows.bottom()));
        let p = ui.painter_at(bounds);
        p.rect_filled(bounds, 0, BG);
        self.cache.set_gains(self.wave_gain(View::Rows), self.wave_gain(View::Overview));
        self.cache.prepare(ui, area, doc, self.top, self.plain_waves);
        let over = area.overview;
        let (start, end) = self.overview_span(doc.duration_ms);
        let span = Span { start, end };
        let x = |t| span.x(over, t);
        let last = (self.top + area.count).min(self.grid.len());
        let split = over.top() + (over.height() * 0.43).max(28.);
        let trace = Rect::from_min_max(over.min, pos2(over.right(), split));
        let wave = Rect::from_min_max(pos2(over.left(), split + 1.), over.max - vec2(0., 6.));
        p.rect_filled(over, RADIUS_MARK, PANEL);
        let hover_ms = hit.filter(|h| h.lane.is_none() && span.contains(h.time)).map(|h| h.time);
        self.cache.wave(&p, doc, wave, usize::MAX, start, end);
        self.cache.trace.draw(&p, trace, doc, span, hover_ms);
        if let Some((a, b)) = span.clip(self.grid.row(self.top).start, self.grid.row(last - 1).end) {
            let left = x(a).min(over.right() - 2.);
            let window = Rect::from_min_max(pos2(left, wave.top()), pos2((left + 2.).max(x(b)), wave.bottom()));
            p.rect_filled(window, 0, C::from_white_alpha(14));
            p.rect_stroke(window, 0, (1., WHITE), StrokeKind::Inside);
        }
        p.hline(over.x_range(), over.bottom() - 2., (3., MAJOR));
        if now > start {
            p.hline(over.left()..=x(now.min(end)), over.bottom() - 2., (3., CYAN));
        }
        if end - start < doc.duration_ms {
            let song = Span { start: 0., end: doc.duration_ms };
            p.hline(song.x(over, start)..=song.x(over, end), over.bottom() + 1., (2., TEAL));
        }
        if let Some(ms) = hover_ms {
            p.vline(x(ms), wave.y_range(), (1., CYAN));
        }
        if let Some((a, b)) = self.selection.and_then(|(a, b)| span.clip(a, b)) {
            p.rect_filled(Rect::from_x_y_ranges(x(a)..=x(b), wave.y_range()), 0, GOLD.gamma_multiply(0.13));
            p.hline(x(a)..=x(b), over.bottom() - 2., (4., GOLD));
        }
        if span.contains(now) {
            guide(&p, wave, x(now), 2., WHITE);
        }
        let tick_strip = ticks::strip(area.height);
        let focus = focus(&self.grid, doc, now, self.playing);
        let ruler_y = area.rows.top() - 13.;
        let reference = ruler_row(self.top..last, focus.active, hit.and_then(|h| h.lane));
        let selecting = self.gesture.map_or_else(|| ui.input(|s| s.modifiers.shift), |g| g.select);
        let target = self.gesture.map_or(hit, |g| Some(g.hit)).and_then(|h| h.beat);
        let grid = dawsu_timing_session::SnapGrid::new(&doc.sheet.lines, doc.duration_ms, self.divisor());
        let alt = ui.input(|s| s.modifiers.alt) || self.gesture.is_some_and(|g| g.lock);
        let dragging = preview.is_some() || self.detail_drag.is_some();
        let snap = hit.filter(|_| self.snap_enabled && !alt && !dragging).and_then(|h| grid.nearest(h.time));
        let hint = show_scope(target, selecting, dragging);
        let scope = (hint || snap.is_some()).then(|| {
            let mut text = snap.map(ticks::label).unwrap_or_default();
            if hint {
                if !text.is_empty() {
                    text.push_str("    ");
                }
                text.push_str(if area.rows.width() < 500. {
                    "Drag shifts section · Marks limit it"
                } else {
                    "First drag shifts this tempo section · Add marks to limit it"
                });
            }
            p.text(pos2(area.rows.center().x, ruler_y - 2.), Align2::CENTER_CENTER, text, semibold(12.), CYAN).expand(6.)
        });
        let clear = |x: f32, radius: f32| scope.is_none_or(|r| x + radius < r.left() || x - radius > r.right());
        let counted = !doc.count.bars.is_empty();
        let local = |i: usize| doc.count.bar_at(self.grid.row(i).label_ms().max(0.));
        let bar_number = |i: usize| {
            if let Some(bar) = local(i) {
                return bar.number.to_string();
            }
            doc.beat_at(self.grid.row(i).label_ms()).map_or_else(|| (i + 1).to_string(), |b| b.bar.to_string())
        };
        let scale = p.text(pos2(area.rect.left() + 12., ruler_y), Align2::LEFT_CENTER, format!("{}x", self.grid.scale), FontId::monospace(11.), CYAN);
        let zoomed = self.grid.scale > 1;
        let unit = if zoomed {
            "ms"
        } else if counted {
            "Map"
        } else {
            "Beat"
        };
        let bar = bar_number(reference);
        let label = |text| p.layout_no_wrap(text, semibold(11.), DIM);
        let mut title = label(format!("Bar {bar} · {unit}"));
        let right = area.rows.left() - 9.;
        if title.size().x > right - scale.right() - 4. {
            title = label(format!("{bar} · {unit}"));
        }
        if title.size().x > right - scale.right() - 4. {
            title = label(format!("{bar}\n{unit}"));
        }
        p.galley(pos2(right - title.size().x, ruler_y - title.size().y / 2.), title, DIM);
        if zoomed {
            let mut next = area.rows.left();
            for (tx, ms) in ruler_ticks(self.grid.row(reference), area.rows) {
                p.vline(tx, area.rows.top() - 4. ..=area.rows.top() - 1., (1., DIM));
                let text = format!("{ms:.3}").trim_end_matches('0').trim_end_matches('.').to_owned();
                let galley = p.layout_no_wrap(text, FontId::monospace(11.), WHITE);
                let left = tx - galley.size().x / 2.;
                if left >= next && left + galley.size().x <= area.rows.right() && clear(tx, galley.size().x / 2.) {
                    next = left + galley.size().x + 5.;
                    p.galley(pos2(left, ruler_y - 2. - galley.size().y / 2.), galley, WHITE);
                }
            }
        }
        for i in self.top..last {
            let lane = area.lane(i - self.top);
            let row = self.grid.row(i);
            let band = Rect::from_x_y_ranges(area.rect.x_range(), lane.y_range());
            let active = i == focus.active;
            let hovered = hit.filter(|h| h.lane == Some(i - self.top));
            if active || hovered.is_some() || i % 2 == 1 {
                p.rect_filled(
                    band,
                    0,
                    if active {
                        PANEL.lerp_to_gamma(CYAN, 0.12)
                    } else if hovered.is_some() {
                        MAJOR
                    } else {
                        PANEL
                    },
                );
            }
            if active {
                p.rect_filled(Rect::from_min_size(band.min, vec2(3., band.height())), 0, CYAN);
            }
            let start = row.time(0.);
            let end = row.time(1.);
            let x = |t| x_at(lane, row, t);
            let mut signal = lane.shrink2(vec2(0., 1.));
            signal.max.y -= tick_strip;
            let signature = local(i).filter(|_| doc.track.at(row.label_ms().max(0.)).is_some());
            if signature.is_some() {
                signal.min.y += 5.;
            }
            let y = lane.center().y;
            let bar = bar_number(i);
            let first_line = doc.sheet.lines.partition_point(|l| l.time_ms < row.start - 1e-5);
            let lines = doc.sheet.lines[first_line..].iter().take_while(|l| l.time_ms < row.end - 1e-5);
            let change = lines.clone().next();
            let ink = if active || hovered.is_some() { WHITE } else { DIM };
            let number_y = if let Some(sig) = signature {
                p.text(pos2(lane.left() - 74., y + 6.), Align2::RIGHT_CENTER, format!("{}/{}", sig.numerator, sig.denominator), semibold(10.), TEAL);
                y - 6.
            } else {
                y
            };
            p.text(pos2(lane.left() - 74., number_y), Align2::RIGHT_CENTER, bar, semibold(13.), if active { CYAN } else { ink });
            let time_y = if change.is_some() { y - 6. } else { y };
            p.text(pos2(lane.left() - 7., time_y), Align2::RIGHT_CENTER, stamp(row.start), FontId::monospace(10.5), ink);
            if let Some(line) = change {
                p.text(pos2(lane.left() - 7., y + 6.), Align2::RIGHT_CENTER, bpm(line.beat_ms), semibold(11.), VIOLET);
            }
            if let Some((a, b)) = self.selection
                && a < end
                && b > start
            {
                let r = selection_rect(lane, row, (a, b));
                p.rect_filled(r, 0, GOLD.gamma_multiply(0.16));
                p.hline(r.x_range(), r.bottom() - 1., (1., GOLD));
            }
            ticks::draw(&p, &grid, &doc.beats, row, lane, (i == reference).then_some(area.rows.top() - 1.));
            let y = signal.center().y;
            p.hline(lane.x_range(), y, (1., BORDER));
            self.cache.wave(&p, doc, signal, i, start, end);
            if let Some(h) = hovered.filter(|h| h.beat.is_none()) {
                p.vline(x(h.time), lane.y_range(), (1., CYAN));
            }
            let first = doc.beats.partition_point(|b| b.time_ms < start).saturating_sub(1);
            let mut ruler_x = f32::NEG_INFINITY;
            for (j, b) in doc.beats[first..].iter().take_while(|b| b.time_ms <= end).enumerate() {
                let bx = x(b.time_ms);
                let focused = i == focus.edit_row && focus.beat == Some(*b);
                if focused && self.playing {
                    let until = doc.beats.get(first + j + 1).map_or(end, |next| next.time_ms.min(end));
                    p.hline(bx.max(lane.left())..=x(until), lane.top() + 1., (2., CYAN));
                }
                if b.time_ms < start {
                    continue;
                }
                let strong = b.index == 0;
                let hover = hovered.is_some_and(|h| h.beat == Some(*b));
                let (width, color) = if hover || focused {
                    (2., CYAN)
                } else if strong {
                    (1.5, C::from_white_alpha(185))
                } else {
                    (1., C::from_white_alpha(116))
                };
                let mut stem = signal;
                stem.max.y = lane.bottom() - 1. - ticks::mark_height(ticks::whole_height(strong), area.height);
                guide(&p, stem, bx, width, color);
                if !zoomed && i == reference && bx > ruler_x + 20. && b.time_ms >= row.start - 1e-5 && b.time_ms < row.end - 1e-5 {
                    if clear(bx, 12.) {
                        p.text(pos2(bx, ruler_y), Align2::CENTER_CENTER, b.index + 1, FontId::proportional(13.), if strong { WHITE } else { DIM });
                    }
                    ruler_x = bx;
                }
                if hover {
                    p.circle_filled(pos2(bx, y), 5., CYAN);
                }
            }
            for line in lines.clone() {
                let lx = x(line.time_ms);
                p.vline(lx, lane.y_range(), (2., RED));
                p.hline(lx - 3. ..=lx + 3., lane.top() + 1., (2., RED));
            }
            let cursor = (i == focus.cursor).then(|| x(now));
            if let Some(px) = cursor {
                guide(&p, lane, px, 2., WHITE);
            }
            if counted {
                accent_rail(&p, doc, row, lane);
            }
            if let Some(px) = cursor {
                p.add(egui::Shape::convex_polygon(
                    vec![pos2(px - 4., lane.top()), pos2(px + 4., lane.top()), pos2(px, lane.top() + 5.)],
                    WHITE,
                    egui::Stroke::NONE,
                ));
            }
            if i == focus.edit_row
                && !self.playing
                && let Some(b) = focus.beat
            {
                let bx = x(b.time_ms);
                for dx in [-9., 4.] {
                    p.hline(bx + dx..=bx + dx + 5., lane.top() + 2., (2., CYAN));
                }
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
                    p.circle_filled(pos2(mx, y), 4., TEAL);
                }
            }
            // Keep handles above the playhead, especially at a downbeat.
            for line in lines {
                let lx = x(line.time_ms);
                let handle = pos2(lx, lane.bottom() - 4.5);
                let near = hovered.is_some_and(|h| (x(h.time) - lx).abs() <= 6.);
                p.circle_filled(handle, 3.5, if near { CYAN } else { WHITE });
                p.circle_stroke(handle, 3.5, (1.5, RED));
            }
        }
        if let Some(d) = preview {
            let lane = area.lane(d.lane);
            let px = x_at(lane, self.grid.row(self.top + d.lane), d.to_ms).clamp(lane.left(), lane.right());
            let color = if d.lock {
                GOLD
            } else if d.grid {
                VIOLET
            } else if d.snapped {
                TEAL
            } else {
                CYAN
            };
            p.vline(px, lane.y_range(), (2., color));
            p.circle_filled(pos2(px, lane.center().y - tick_strip / 2.), 5., color);
            let mode = if d.lock {
                "Lock"
            } else if d.grid {
                "Grid"
            } else if d.snapped {
                "Mix snap"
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

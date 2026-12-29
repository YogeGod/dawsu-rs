use super::*;

struct Column {
    marker: bool,
    x: f32,
    lo: f64,
    hi: f64,
    last: f64,
}

#[derive(Default)]
pub(super) struct Trace {
    columns: Vec<Column>,
    labels: Vec<(f32, String)>,
    low: f64,
    high: f64,
}

impl Trace {
    pub(super) fn focused(lines: &[dawsu_timing_session::Line], span: Span, width: usize) -> Self {
        let first = lines.partition_point(|l| l.time_ms <= span.start).saturating_sub(1);
        let changes = lines[first..].iter().map(|l| (l.time_ms - span.start, 60000. / l.beat_ms));
        Self::project(changes, span.end - span.start, width)
    }

    // One column per device pixel at most. Preserve the full excursion inside
    // a column and continue the plateau at the last rate, never an average.
    pub(super) fn project(changes: impl IntoIterator<Item = (f64, f64)>, duration: f64, width: usize) -> Self {
        let mut trace = Self::default();
        let mut previous = None;
        for (ms, rate) in changes {
            if ms > duration {
                break;
            }
            if ms <= 0. {
                trace.columns.clear();
                previous = None;
            }
            let x = (ms.max(0.) / duration) as f32;
            let pixel = ((x * width as f32) as usize).min(width - 1);
            if previous == Some(pixel)
                && let Some(c) = trace.columns.last_mut()
            {
                c.lo = c.lo.min(rate);
                c.hi = c.hi.max(rate);
                c.last = rate;
                c.marker = true;
            } else {
                trace.columns.push(Column { marker: ms >= 0., x, lo: rate, hi: rate, last: rate });
            }
            previous = Some(pixel);
        }
        let Some(first) = trace.columns.first() else { return trace };
        let mut low = (first.x, first.lo);
        let mut high = (first.x, first.hi);
        for col in &trace.columns {
            if col.lo < low.1 {
                low = (col.x, col.lo);
            }
            if col.hi > high.1 {
                high = (col.x, col.hi);
            }
        }
        trace.low = low.1;
        trace.high = high.1;
        let mut points = [(first.x, first.last), low, high];
        points.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (x, rate) in points {
            let label = bpm(60000. / rate);
            if !trace.labels.iter().any(|(_, s)| *s == label) {
                trace.labels.push((x, label));
            }
        }
        trace
    }

    fn height(&self, rate: f64) -> f32 {
        if self.high == self.low { 0.5 } else { ((rate - self.low) / (self.high - self.low)) as f32 }
    }

    pub(super) fn draw(&self, p: &Painter, rect: Rect, doc: &Document, span: Span, hover: Option<f64>) {
        let p = p.with_clip_rect(rect);
        let graph = Rect::from_min_max(rect.min + vec2(0., 16.), rect.max - vec2(0., 3.));
        let y = |rate| graph.bottom() - graph.height() * self.height(rate);
        let x = |f: f32| graph.left() + graph.width() * f;
        let mut path = Vec::with_capacity(self.columns.len() * 4 + 2);
        let mut marker_end = f32::NEG_INFINITY;
        let mut last_y = None;
        for col in &self.columns {
            let cx = x(col.x);
            if let Some(prev) = last_y {
                path.push(pos2(cx, prev));
            }
            if col.lo != col.hi {
                path.push(pos2(cx, y(col.lo)));
                path.push(pos2(cx, y(col.hi)));
            }
            let cy = y(col.last);
            path.push(pos2(cx, cy));
            last_y = Some(cy);
            if col.marker && cx >= marker_end {
                p.circle_filled(pos2(cx, cy), 2.1, VIOLET);
                p.vline(cx, rect.bottom() - 3. ..=rect.bottom(), (1., RED));
                marker_end = cx + 7.;
            }
        }
        if let Some(cy) = last_y {
            path.push(pos2(graph.right(), cy));
            p.add(egui::Shape::line(path, egui::Stroke::new(1.5, VIOLET)));
        }
        let mut label_end = rect.right();
        if span.end - span.start < doc.duration_ms {
            let range = format!("{} – {}", stamp(span.start), stamp(span.end));
            label_end = p.text(rect.right_top() - vec2(3., 0.), Align2::RIGHT_TOP, range, FontId::monospace(11.), TEAL).left() - 8.;
        }
        if let Some(ms) = hover {
            let cx = span.x(rect, ms);
            let lines = &doc.sheet.lines;
            let n = lines.partition_point(|l| l.time_ms <= ms);
            let mut label = stamp(ms);
            if let Some(line) = n.checked_sub(1).map(|i| &lines[i]) {
                p.circle_filled(pos2(cx, y(60000. / line.beat_ms)), 3., WHITE);
                label.push_str(&format!("   {}", bpm(line.beat_ms)));
            }
            p.vline(cx, graph.y_range(), (1., WHITE));
            let galley = p.layout_no_wrap(label, FontId::monospace(11.), WHITE);
            let left = (cx - galley.size().x / 2.).min(label_end - galley.size().x).max(rect.left());
            p.galley(pos2(left, rect.top()), galley, WHITE);
        } else {
            let mut next = rect.left();
            for (f, label) in &self.labels {
                let galley = p.layout_no_wrap(label.clone(), semibold(12.), VIOLET);
                let left = x(*f).min(label_end - galley.size().x - 3.).max(rect.left() + 3.);
                if left >= next {
                    next = left + galley.size().x + 18.;
                    p.galley(pos2(left, rect.top()), galley, VIOLET);
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

//! Both rows use the same time and BPM bounds. Keep the original data for exact cursor queries.
use crate::theme::*;
use dawsu_timing_session::Line;
use eframe::egui::{self, Align2, FontId, Rect, Ui, pos2, vec2};

#[derive(Clone, Copy)]
pub(crate) struct Track<'a> {
    label: &'a str,
    lines: &'a [Line],
    shift: f64,
}

struct Bin {
    ms: f64,
    low: f64,
    high: f64,
    last: f64,
    marker: bool,
}

impl<'a> Track<'a> {
    pub(crate) fn new(label: &'a str, lines: &'a [Line], shift: f64) -> Self {
        Self { label, lines, shift }
    }

    fn at(self, ms: f64) -> Option<&'a Line> {
        let end = self.lines.partition_point(|l| l.time_ms - self.shift <= ms);
        self.lines[..end].last()
    }

    // One pass per immutable proposal. Keep even a very short excursion between two equal tempos.
    fn bins(self, (start, end): (f64, f64)) -> Vec<Bin> {
        let first = self.lines.partition_point(|l| l.time_ms - self.shift <= start).saturating_sub(1);
        let mut bins: Vec<Bin> = Vec::new();
        let resolution = (end - start) / 800.;
        for line in &self.lines[first..] {
            let time = line.time_ms - self.shift;
            if time > end {
                break;
            }
            let bpm = line.bpm();
            if let Some(bin) = bins.last_mut()
                && bin.marker
                && time - bin.ms < resolution
            {
                bin.low = bin.low.min(bpm);
                bin.high = bin.high.max(bpm);
                bin.last = bpm;
            } else {
                bins.push(Bin { ms: time.max(start), low: bpm, high: bpm, last: bpm, marker: time >= start });
            }
        }
        bins
    }
}

#[derive(Default)]
pub(crate) struct Plot {
    rows: Option<[Vec<Bin>; 2]>,
}

impl Plot {
    pub(crate) fn show(&mut self, ui: &mut Ui, tracks: [Track<'_>; 2], (start, end): (f64, f64), height: f32) {
        let end = end.max(start + 0.001);
        let rows = self.rows.get_or_insert_with(|| tracks.map(|t| t.bins((start, end))));
        let (outer, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), egui::Sense::hover());
        let p = ui.painter().clone();
        p.rect_filled(outer, RADIUS_SMALL, BG);
        let left = outer.left() + 138.;
        let right = outer.right() - 14.;
        let width = (right - left).max(1.);
        let x = |ms: f64| left + width * ((ms - start) / (end - start)) as f32;
        let hover = response.hover_pos().filter(|pt| (left..=right).contains(&pt.x));
        let cursor = hover.map(|pt| start + f64::from((pt.x - left) / width) * (end - start));
        let font = FontId::monospace(12.);
        let top = outer.top() + 22.;
        let double = !tracks[0].label.is_empty() && !tracks[1].label.is_empty();
        let lane = (height - 24.) / if double { 2. } else { 1. };
        let mut low = f64::INFINITY;
        let mut high = f64::NEG_INFINITY;
        for bin in rows.iter().flatten() {
            low = low.min(bin.low);
            high = high.max(bin.high);
        }
        let title = cursor.map_or_else(|| "Tempo  ·  BPM".to_string(), clock);
        p.text(outer.min + vec2(12., 11.), Align2::LEFT_CENTER, title, font.clone(), if hover.is_some() { INK } else { DIM });
        for i in 0..=4 {
            let ms = start + (end - start) * f64::from(i) / 4.;
            let align = match i {
                0 => Align2::LEFT_CENTER,
                4 => Align2::RIGHT_CENTER,
                _ => Align2::CENTER_CENTER,
            };
            p.text(pos2(x(ms), top - 11.), align, clock(ms), font.clone(), DIM);
            p.vline(x(ms), top..=outer.bottom() - 5., (1., EDGE));
        }
        if double {
            p.hline(outer.x_range(), top + lane, (1., EDGE));
        }
        for (i, track) in tracks.into_iter().enumerate() {
            if track.label.is_empty() {
                continue;
            }
            let bins = &rows[i];
            let color = if i == 0 { VIOLET } else { CYAN };
            let mid = top + lane * if double { i as f32 + 0.5 } else { 0.5 };
            let y = |bpm: f64| mid - ((bpm - (high + low) * 0.5) / (high - low).max(0.01)) as f32 * (lane - 19.);
            let label = Rect::from_center_size(pos2(outer.left() + 65., mid - 8.), vec2(120., 16.));
            ui.place(label, egui::Label::new(egui::RichText::new(track.label).font(semibold(13.)).color(color)));
            let active = cursor.and_then(|ms| track.at(ms));
            let readout = if let Some(line) = active {
                format!("{:.3}  {}/4", line.bpm(), line.meter)
            } else if cursor.is_some() || bins.is_empty() {
                "—".to_string()
            } else {
                let min = bins.iter().map(|b| b.low).fold(f64::INFINITY, f64::min);
                let max = bins.iter().map(|b| b.high).fold(f64::NEG_INFINITY, f64::max);
                if max - min < 0.001 { format!("{min:.3}") } else { format!("{min:.2}–{max:.2}") }
            };
            p.text(pos2(label.center().x, mid + 8.), Align2::CENTER_CENTER, readout, font.clone(), INK);
            let mut path = Vec::with_capacity(bins.len() * 2 + 1);
            let mut previous = None;
            for bin in bins {
                let px = x(bin.ms);
                if bin.marker {
                    let base = mid + lane * 0.5 - 3.;
                    p.vline(px, (base - 4.)..=base, (1.5, RED));
                }
                if let Some(bpm) = previous {
                    path.push(pos2(px, y(bpm)));
                }
                if bin.low < bin.high {
                    p.vline(px, y(bin.high)..=y(bin.low), (1.5, color));
                }
                path.push(pos2(px, y(bin.last)));
                previous = Some(bin.last);
            }
            if let Some(last) = previous {
                path.push(pos2(right, y(last)));
                p.line(path, (1.8, color));
            } else {
                p.text(pos2(left + 8., mid), Align2::LEFT_CENTER, "No timing points", semibold(13.), DIM);
            }
            if let (Some(pt), Some(line)) = (hover, active) {
                p.circle_filled(pos2(pt.x, y(line.bpm())), 3.5, INK);
            }
        }
        if let Some(pt) = hover {
            p.vline(pt.x, top..=outer.bottom() - 3., (1., INK));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn carry_in_has_no_spurious_marker_and_lead_in_is_blank() {
        let lines = [Line::new(100., 500., 4), Line::new(200., 400., 3)];
        let track = Track::new("After", &lines, 35.);
        assert!(track.at(64.).is_none());
        assert_eq!(track.at(65.).unwrap().bpm(), 120.);
        let bins = track.bins((80., 180.));
        assert_eq!(bins.len(), 2);
        assert!(!bins[0].marker);
        assert_eq!(bins[1].ms, 165.);
        assert_eq!(bins[1].last, 150.);
        assert!(Track::new("Empty", &[], 0.).bins((0., 1.)).is_empty());
    }

    #[test]
    fn dense_points_keep_subpixel_peaks_and_final_tempo() {
        let mut lines = vec![Line::new(-20., 500., 4)];
        lines.extend((0..10000).map(|i| Line::new(i as f64 / 10000., if i == 417 { 200. } else { 400. }, 4)));
        let bins = Track::new("Original", &lines, 0.).bins((-20., 10000.));
        assert_eq!(bins[0].ms, -20.);
        assert!(bins.len() <= 3);
        assert!(bins.iter().any(|b| b.high == 300.));
        assert_eq!(bins.last().unwrap().last, 150.);
    }
}

use super::*;
use egui::{Align2, FontId, Rect, pos2, vec2};

pub(super) struct Hints {
    has_seven: bool,
    pub(super) exact: String,
    pub(super) split: String,
}

impl Hints {
    pub(super) fn new(track: &MeterTrack) -> Self {
        let signatures = track.whole.iter().chain(track.changes.iter().map(|c| &c.signature));
        let meters: std::collections::BTreeSet<_> = signatures.map(|s| (s.numerator, s.denominator)).collect();
        let has_seven = meters.contains(&(7, 8));
        let mut exact = if let Some(&(n, d)) = meters.first().filter(|_| meters.len() == 1) {
            match d {
                4 => format!("{n}/4 keeps the same BPM."),
                8 => format!("{n}/8 becomes {n}/4 at twice the BPM."),
                _ => format!("{n}/{d} becomes {n}/4 at {}× the BPM.", d / 4),
            }
        } else {
            let rates = [(4, "/4 unchanged"), (8, "/8 at 2×"), (16, "/16 at 4×"), (32, "/32 at 8×")];
            let used = rates.into_iter().filter(|(d, _)| meters.iter().any(|m| m.1 == *d)).map(|(_, text)| text).collect::<Vec<_>>();
            format!("Export BPM  ·  {}.", used.join(", "))
        };
        exact.push_str(" Bar lines stay in place.");
        let mut split = String::from("A change or song end can cut the last bar short.");
        if meters.len() > 1 {
            split.push_str(" Other meters use Match bars.");
        }
        if meters.iter().any(|m| m.1 == 32) {
            for hint in [&mut exact, &mut split] {
                hint.push_str(" /32 needs 75 BPM or less.");
            }
        }
        Self { has_seven, exact, split }
    }
}

impl Preview {
    pub(super) fn meter_options(&mut self, ui: &mut Ui, doc: &Document) {
        ui.horizontal(|ui| {
            ui.colored_label(DIM, "Export grid");
            for (mode, label) in [(MeterExport::Map, "Keep map timing"), (MeterExport::Exact, "Match bars"), (MeterExport::Split7, "3/4 + 4/4")] {
                if mode == MeterExport::Split7 && !self.hints.has_seven {
                    continue;
                }
                if ui.add(toggle(label, self.mode == mode)).clicked() && self.mode != mode {
                    self.start(doc, mode);
                }
            }
            ui.colored_label(DIM, "Accents stay local.");
        });
        match self.mode {
            MeterExport::Map => {
                ui.label("Use the edited map grid without local time signatures.");
            }
            MeterExport::Exact => {
                ui.label(&self.hints.exact);
            }
            MeterExport::Split7 => {
                ui.colored_label(AMBER, "Same BPM and pair length. Every other 7/8 bar starts half a map beat early.");
                ui.label(&self.hints.split);
            }
        }
    }
}

/// Sound times from the local bar plan and the unrounded converted grid.
pub(super) struct Pair {
    pub(super) start: f64,
    pub(super) end: f64,
    pub(super) local: Option<f64>,
    pub(super) split: Option<f64>,
    complete: bool,
}

pub(super) fn bar_start_label(sound_ms: Option<f64>) -> String {
    sound_ms.map_or_else(|| "No second bar".into(), |ms| format!("Bar 2 starts at {ms:.2} ms"))
}

impl Pair {
    pub(super) fn local(d: &Document) -> Option<Self> {
        let bars = &d.count.bars;
        let anchor = d.sheet.lines.iter().find(|l| !l.omit_first_bar).or(d.sheet.lines.first())?.time_ms;
        let changes = &d.track.changes;
        // A signature change restarts the pair, even if only its accents change.
        let starts = std::iter::once(anchor)
            .filter(|_| d.track.whole.is_some() && changes.first().is_none_or(|c| c.time_ms > anchor))
            .chain(changes.iter().map(|c| c.time_ms));
        for start in starts {
            let i = bars.partition_point(|bar| bar.start_ms < start - 1e-6);
            let Some(first) = bars.get(i) else { continue };
            if (first.start_ms - start).abs() > 1e-6 || (first.numerator, first.denominator) != (7, 8) {
                continue;
            }
            let next = changes.partition_point(|c| c.time_ms <= start);
            let limit = changes.get(next).map_or(d.duration_ms, |c| c.time_ms.min(d.duration_ms));
            let end = bars.get(i + 1).unwrap_or(first).end_ms.min(limit);
            if end > start && end > 0. {
                let local = (first.end_ms < end - 1e-6).then_some(first.end_ms);
                // The local bar plan clips at signature changes. At a cutoff, check
                // that the second bar actually spans all seven eighths.
                let complete = local.is_some() && (end < limit || full_second_bar(&d.sheet.lines, first.end_ms, end));
                return Some(Self { start, end, local, split: None, complete });
            }
        }
        None
    }

    pub(super) fn with_split(mut self, lines: &[Line]) -> Self {
        let from = lines.partition_point(|line| line.time_ms <= self.start);
        self.split = lines[from..]
            .iter()
            .take_while(|line| line.time_ms < self.end - 1e-6)
            .find(|line| line.meter == 4 && !line.omit_first_bar)
            .map(|line| line.time_ms);
        self
    }

    pub(super) fn difference(&self) -> Option<String> {
        if !self.complete {
            return None;
        }
        let delta = self.split? - self.local?;
        Some(if delta.abs() < 0.005 { "Same time".into() } else { format!("{:.2} ms {}", delta.abs(), if delta < 0. { "earlier" } else { "later" }) })
    }

    pub(super) fn show(&self, ui: &mut Ui) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.), egui::Sense::hover());
        let p = ui.painter();
        let left = r.left() + 66.;
        let difference = self.difference();
        let right = r.right() - 240. - if difference.is_some() { 124. } else { 0. };
        if let Some(text) = difference {
            p.text(pos2(right + 12., r.center().y), Align2::LEFT_CENTER, text, semibold(13.), CYAN);
        }
        let x = |ms| left + (right - left) * ((ms - self.start) / (self.end - self.start)) as f32;
        for (row, name, middle, labels, color) in [(0., "Local", self.local, ["7/8", "7/8"], VIOLET), (1., "Export", self.split, ["3/4", "4/4"], CYAN)] {
            let y = r.top() + 11. + row * 23.;
            p.text(pos2(r.left(), y), Align2::LEFT_CENTER, name, semibold(13.), color);
            let mid = middle.map_or(right, x);
            for (a, b, label) in [(left, mid, labels[0]), (mid, right, labels[1])] {
                if b <= a {
                    continue;
                }
                let bar = Rect::from_min_max(pos2(a, y - 10.), pos2(b, y + 10.));
                p.rect_filled(bar, 2., color.gamma_multiply(0.16));
                p.vline(a, bar.y_range(), (2., color));
                if b - a > 32. {
                    p.text(bar.center(), Align2::CENTER_CENTER, label, semibold(13.), color);
                }
            }
            p.vline(right, (y - 10.)..=(y + 10.), (1., color));
            let time = bar_start_label(middle);
            p.text(pos2(r.right(), y), Align2::RIGHT_CENTER, time, FontId::monospace(12.), color);
        }
    }
}

fn full_second_bar(lines: &[Line], start: f64, end: f64) -> bool {
    let first = lines.partition_point(|l| l.time_ms <= start).saturating_sub(1);
    let mut cursor = start;
    let mut quarters = 0.;
    for (i, line) in lines.iter().enumerate().skip(first) {
        let next = lines.get(i + 1).map_or(end, |l| l.time_ms.min(end));
        quarters += (next - cursor) / line.beat_ms;
        if next >= end {
            break;
        }
        cursor = next;
    }
    quarters >= 3.5 - 1e-6
}

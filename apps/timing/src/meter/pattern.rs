use super::*;
use egui::{Align2, Rect, Sense, Stroke, pos2};

#[derive(Default)]
pub(super) struct Pad {
    step: usize,
    last: Option<(usize, u8)>,
}

pub(super) fn paint(levels: &mut [u8], (a, low): (usize, u8), (b, high): (usize, u8)) {
    if a == b {
        levels[b] = high;
        return;
    }
    for (i, level) in levels.iter_mut().enumerate().take(a.max(b) + 1).skip(a.min(b)) {
        let t = i.abs_diff(a) as f32 / a.abs_diff(b) as f32;
        *level = egui::lerp(f32::from(low)..=f32::from(high), t).round() as u8;
    }
}

const LEVELS: [&str; 5] = ["Mute", "Soft", "Normal", "Accent", "Strong"];

pub(super) fn radius(width: f32, height: f32) -> f32 {
    ((width.min(height) - 3.) * 0.5).clamp(0., 10.)
}

impl Pad {
    pub(super) fn show(&mut self, ui: &mut Ui, numerator: u8, levels: &mut [u8]) {
        let count = levels.len();
        self.step = self.step.min(count - 1);
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 166.), Sense::click_and_drag());
        let area = Rect::from_min_max(rect.min + vec2(66., 5.), rect.max - vec2(6., 24.));
        let width = area.width() / count as f32;
        let height = area.height() / 5.;
        let hit = |p: egui::Pos2| {
            let step = (((p.x - area.left()) / width) as usize).min(count - 1);
            let level = 4 - (((p.y - area.top()) / height) as u8).min(4);
            (step, level)
        };
        let hover = response.hover_pos().filter(|&p| area.contains(p)).map(hit);
        if response.is_pointer_button_down_on() || response.clicked() || response.drag_stopped() {
            if let Some(pos) = response.interact_pointer_pos()
                && (self.last.is_some() || area.contains(pos))
            {
                let point = hit(pos);
                let from = self.last.filter(|(i, _)| *i < count).unwrap_or(point);
                paint(levels, from, point);
                self.step = point.0;
                self.last = response.is_pointer_button_down_on().then_some(point);
            }
        } else {
            self.last = None;
        }
        let pressed = |key| ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
        if pressed(Key::ArrowLeft) {
            self.step = self.step.saturating_sub(1);
        }
        if pressed(Key::ArrowRight) {
            self.step = (self.step + 1).min(count - 1);
        }
        for (level, key) in [Key::Num0, Key::Num1, Key::Num2, Key::Num3, Key::Num4].into_iter().enumerate() {
            if pressed(key) {
                levels[self.step] = level as u8;
            }
        }
        let current = format!("Step {} · {}", self.step + 1, LEVELS[usize::from(levels[self.step])]);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Accent pattern, {current}")));
        let p = ui.painter_at(rect);
        p.rect_filled(rect, RADIUS_PANEL, BG);
        let center = |level: u8| area.bottom() - (f32::from(level) + 0.5) * height;
        let radius = radius(width, height);
        let x_at = |i: usize| area.left() + (i as f32 + 0.5) * width;
        let selected = Rect::from_center_size(pos2(x_at(self.step), area.center().y), vec2((width - 2.).min(44.), area.height()));
        p.rect_filled(selected, 4, BG.lerp_to_gamma(CYAN, 0.10));
        let grouped = matching_group(numerator, levels);
        if let Some(starts) = grouped {
            let y = rect.top() + 3.;
            let inset = (width * 0.14).min(12.);
            let mut first = 0;
            for end in starts.iter().copied().chain([count]) {
                let stroke = Stroke::new(1.5, EDGE.lerp_to_gamma(accent_color(levels[first]), 0.60));
                let left = area.left() + first as f32 * width + inset;
                let right = area.left() + end as f32 * width - inset;
                p.hline(left..=right, y, stroke);
                for x in [left, right] {
                    p.vline(x, y..=y + 4., stroke);
                }
                first = end;
            }
        }
        for level in 0..=4u8 {
            let y = center(level);
            p.text(pos2(area.left() - 9., y), Align2::RIGHT_CENTER, LEVELS[usize::from(level)], semibold(12.), accent_color(level));
            p.hline(area.x_range(), y, (1., EDGE));
        }
        for (i, &value) in levels.iter().enumerate() {
            let x = x_at(i);
            p.vline(x, area.y_range(), (1., if i == self.step { MAJOR } else { CARD }));
            for level in 0..=4u8 {
                let c = pos2(x, center(level));
                let ink = accent_color(level);
                if value == level {
                    let fill = if level == 0 { BG } else { ink };
                    let edge = if i == self.step {
                        Stroke::new(1.6, egui::Color32::WHITE)
                    } else if level == 0 {
                        Stroke::new(1.5, DIM)
                    } else {
                        Stroke::NONE
                    };
                    hit_diamond(&p, c, radius, fill, edge);
                    if level == 0 {
                        p.hline(x - 3. ..=x + 3., c.y, (1.6, DIM));
                    }
                } else if hover == Some((i, level)) {
                    hit_diamond(&p, c, radius, BG.lerp_to_gamma(ink, 0.24), Stroke::new(1.3, ink));
                } else {
                    p.circle_filled(c, 1.5, EDGE.lerp_to_gamma(DIM, 0.35));
                }
            }
            let number = pos2(x, rect.bottom() - 13.);
            if i == self.step {
                p.circle_filled(number, 9., CYAN);
            }
            p.text(
                number,
                Align2::CENTER_CENTER,
                i + 1,
                semibold(11.),
                if i == self.step {
                    BG
                } else if i == 0 && value == 4 || grouped.is_some_and(|starts| starts.contains(&i)) {
                    accent_color(value)
                } else {
                    INK
                },
            );
        }
        ui.horizontal(|ui| {
            ui.colored_label(CYAN, current);
            ui.colored_label(DIM, "Left / Right · Select step     0 · Mute     1–4 · Soft to strong");
        });
    }
}

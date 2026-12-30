use super::*;
use dawsu_timing_session::{Beat, Line};
use egui::{Align2, FontId, Rect, Sense, pos2, vec2};

const ROW: f32 = 22.;
const VISIBLE: usize = 3;

pub(super) fn attack_key(ui: &mut Ui, plain: &mut bool) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Hits").font(semibold(12.)));
        for (color, label, tip) in [(BASS, "Low", "Bass-heavy hits"), (BODY, "Mid", "Midrange hits"), (BRIGHT, "Bright", "Bright attacks")] {
            ui.add_space(3.);
            let (dot, response) = ui.allocate_exact_size(vec2(8., 14.), Sense::hover());
            hit_diamond(ui.painter(), dot.center(), 4., if *plain { DIM } else { color }, egui::Stroke::NONE);
            response.union(ui.label(label)).on_hover_text(tip);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let action = if *plain { "Show" } else { "Hide" };
            let tip = format!(
                "{action} attack colors in the waveform. Brighter hits are stronger. Colors show frequency bands in the original mix. They cannot identify individual instruments."
            );
            if icon_button(ui, Symbol::Eye, "Attack colors", &tip, true, !*plain, false, 30., 24.).clicked() {
                *plain = !*plain;
            }
        });
    });
}

fn follow(previous: Option<usize>, current: usize, len: usize) -> Option<f32> {
    (previous != Some(current)).then(|| current.saturating_sub(1).min(len.saturating_sub(VISIBLE)) as f32 * ROW)
}

fn columns(ui: &Ui, rect: Rect, fields: [String; 3], current: bool, header: bool) {
    let font = if header { semibold(12.) } else { FontId::monospace(13.) };
    let ink = if header {
        DIM
    } else if current {
        CYAN
    } else {
        INK
    };
    let anchors = [(rect.left() + 10., Align2::LEFT_CENTER), (rect.right() - 85., Align2::RIGHT_CENTER), (rect.right() - 16., Align2::RIGHT_CENTER)];
    for ((x, align), field) in anchors.into_iter().zip(fields) {
        ui.painter().text(pos2(x, rect.center().y), align, field, font.clone(), ink);
    }
}

pub(super) fn lines(ui: &mut Ui, lines: &[Line], at_ms: f64) -> Option<f64> {
    let current = lines.partition_point(|l| l.time_ms <= at_ms).saturating_sub(1);
    let id = ui.make_persistent_id("active_red_line");
    let previous = ui.data_mut(|d| {
        let old = d.get_temp::<usize>(id);
        d.insert_temp(id, current);
        old
    });
    let mut list = egui::ScrollArea::vertical().id_salt("lines").min_scrolled_height(0.).max_height(ROW * VISIBLE as f32);
    if let Some(offset) = follow(previous, current, lines.len()) {
        list = list.vertical_scroll_offset(offset);
    }
    let mut seek = None;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.;
        let (header, _) = ui.allocate_exact_size(vec2(ui.available_width(), 19.), Sense::hover());
        columns(ui, header, ["Time".into(), "BPM".into(), "Meter".into()], false, true);
        list.show_rows(ui, ROW, lines.len(), |ui, range| {
            for i in range {
                let line = lines[i];
                let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
                let selected = i == current;
                let time = clock(line.time_ms);
                response.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), selected, format!("{time}   {:>7.2}   {}/4", line.bpm(), line.meter))
                });
                if response.clicked() {
                    seek = Some(line.time_ms);
                }
                let over = response.hovered() || response.has_focus();
                if selected || over {
                    let fill = if over { ui.visuals().widgets.hovered.bg_fill } else { CYAN.gamma_multiply(0.14) };
                    ui.painter().rect_filled(rect, RADIUS_MARK, fill);
                }
                if selected {
                    ui.painter().rect_filled(Rect::from_min_size(rect.min, vec2(3., ROW)), RADIUS_MARK, RED);
                }
                columns(ui, rect, [time, format!("{:.2}", line.bpm()), format!("{}/4", line.meter)], selected, false);
            }
        });
    });
    seek
}

fn beat_cell(rect: Rect, meter: u8, index: u8) -> Rect {
    let step = rect.width() / f32::from(meter);
    let gap = (step * 0.25).min(3.);
    let left = rect.left() + step * f32::from(index);
    Rect::from_min_max(pos2(left, rect.top()), pos2(left + step - gap, rect.bottom()))
}

pub(super) fn bar(ui: &mut Ui, beat: Beat) {
    ui.label(RichText::new(format!("Bar {}", beat.bar)).color(DIM));
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 16.), Sense::hover());
    let label = format!("Beat {} of {}", beat.index + 1, beat.meter);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &label));
    response.on_hover_text(label);
    for index in 0..beat.meter {
        let cell = beat_cell(rect, beat.meter, index);
        let active = index == beat.index;
        let fill = if active {
            CYAN
        } else if index == 0 {
            MAJOR
        } else {
            CARD
        };
        ui.painter().rect_filled(cell, RADIUS_MARK, fill);
        if cell.width() >= 17. {
            ui.painter().text(cell.center(), Align2::CENTER_CENTER, index + 1, semibold(12.), if active { ACCENT_INK } else { INK });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follow_only_on_entry_and_keep_last_window_full() {
        assert_eq!(follow(None, 0, 292), Some(0.));
        assert_eq!(follow(Some(0), 213, 292), Some(212. * ROW));
        assert_eq!(follow(Some(213), 213, 292), None);
        assert_eq!(follow(Some(213), 291, 292), Some(289. * ROW));
        assert_eq!(follow(None, 1, 2), Some(0.));
    }

    #[test]
    fn all_meter_cells_fit_in_the_indicator() {
        for meter in [1, 3, 5, 7, 11, 32] {
            let bounds = Rect::from_min_size(pos2(80., 16.), vec2(128., 14.));
            let mut last = bounds.left() - 1.;
            for index in 0..meter {
                let cell = beat_cell(bounds, meter, index);
                assert!(cell.left() > last && cell.width() >= 2.);
                assert!(bounds.contains_rect(cell));
                last = cell.right();
            }
        }
    }
}

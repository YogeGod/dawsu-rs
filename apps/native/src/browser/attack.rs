use super::{Browser, state};
use dawsu_application::{
    Application,
    desktop_services::attack::{AttackQuery, AttackWave},
    media_pool::resolve_location_root,
};
use eframe::egui::{self, Align2, FontId, Rect, Stroke, pos2, vec2};

const RULE: &str = concat!(
    "Rank by level-matched sound from the first audible frame. Max counts to the last audible frame, including gaps. ",
    "Each 1 ms block needs three frames at or above −60 dBFS. Silent, unreadable and incomplete files are unknown. ",
    "Checks up to 512 filtered samples."
);

pub(super) fn start(app: &Application, browser: &mut Browser) {
    let (Some(anchor), Ok(root)) = (browser.selected_key.clone(), resolve_location_root(app, &browser.location)) else {
        return;
    };
    browser.query.similar_to = None;
    browser.attack = Some(AttackQuery { root, anchor, window_ms: 25, limit_ms: 100 });
    browser.confirm_delete_mapset = None;
    browser.docked.scroll_to_top();
    browser.wide.scroll_to_top();
}

/// One measured outline for the reference and the ranked rows. All x positions use file time.
pub(crate) fn waveform(ui: &egui::Ui, rect: Rect, wave: &AttackWave, request: &AttackQuery, ruler: bool) {
    let p = crate::theme::palette();
    let painter = ui.painter_at(rect);
    let at = |ms: f64| rect.left() + rect.width() * (ms / wave.file_ms).clamp(0., 1.) as f32;
    let start = at(wave.onset_ms);
    let stop = at(wave.onset_ms + f64::from(request.window_ms));
    let limit = at(wave.onset_ms + f64::from(request.limit_ms));
    let mut plot = rect;
    if ruler {
        painter.rect_filled(rect, crate::theme::RADIUS_MARK, p.canvas);
        plot.min.y += 13.;
        let ticks = (rect.width() / 52.).clamp(2., 6.) as usize;
        for i in 0..=ticks {
            let time = wave.file_ms * i as f64 / ticks as f64;
            let x = at(time);
            let (align, label) = if i == ticks {
                (Align2::RIGHT_TOP, format!("{time:.0} ms"))
            } else if i == 0 {
                (Align2::LEFT_TOP, "0".to_owned())
            } else {
                (Align2::CENTER_TOP, format!("{time:.0}"))
            };
            painter.text(pos2(x, rect.top()), align, label, FontId::monospace(9.), p.muted);
            painter.vline(x, plot.y_range(), Stroke::new(1., p.border));
        }
    }
    painter.rect_filled(plot.with_min_x(start).with_max_x(stop), 0., p.kick.gamma_multiply(0.15));
    painter.hline(plot.x_range(), plot.center().y, Stroke::new(1., p.major));
    let bars = ((plot.width() / if ruler { 2.5 } else { 1.6 }) as usize).clamp(1, wave.peaks.len());
    for i in 0..bars {
        let peak = wave.peaks[i * wave.peaks.len() / bars..(i + 1) * wave.peaks.len() / bars].iter().copied().fold(0., f32::max);
        if peak == 0. {
            continue;
        }
        let x = plot.left() + (i as f32 + 0.5) * plot.width() / bars as f32;
        let h = (plot.height() * 0.46 * peak.sqrt()).max(0.6);
        let color = if x >= start && x < stop { p.kick } else { p.accent_mark() };
        painter.vline(
            x,
            plot.center().y - h..=plot.center().y + h,
            Stroke::new(if ruler { (plot.width() / bars as f32 * 0.78).clamp(1.5, 5.) } else { 1. }, color),
        );
    }
    if ruler {
        painter.vline(stop, plot.y_range(), Stroke::new(1., p.kick));
        if limit < plot.right() {
            painter.vline(limit, plot.y_range(), Stroke::new(1.5, p.focus));
        }
    }
}

pub(super) fn controls(ui: &mut egui::Ui, app: &Application, browser: &mut Browser) {
    let current = state::rows_current(app, browser);
    let Some(request) = &mut browser.attack else {
        return;
    };
    let report = browser.query_cache.as_ref().and_then(|c| c.attack.as_ref()).filter(|_| current);
    let p = crate::theme::palette();
    let mut clear = false;
    let mut whole = false;
    egui::Frame::new().fill(p.chrome).stroke(Stroke::new(1., p.major)).corner_radius(crate::theme::RADIUS_SMALL).inner_margin(5.).show(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(4., 3.);
        let w = ui.available_width();
        ui.horizontal(|ui| {
            let name = request.anchor.rsplit('/').next().unwrap_or_default();
            if w > 400. {
                ui.label(egui::RichText::new("Same attack, shorter tail").font(crate::theme::semibold(13.)).color(p.accent_text()));
                ui.separator();
            }
            ui.add_sized(
                [(ui.available_width() - 94.).max(40.), 19.],
                egui::Label::new(egui::RichText::new(name).font(crate::theme::semibold(12.))).truncate().halign(egui::Align::Min),
            )
            .on_hover_text(&request.anchor);
            clear = ui.small_button("Clear attack").clicked();
        });
        let (rect, response) = ui.allocate_exact_size(vec2(w, if w > 400. { 74. } else { 49. }), egui::Sense::hover());
        if let Some(wave) = report.and_then(|r| r.reference.as_ref()) {
            waveform(ui, rect, wave, request, true);
            response.on_hover_text(format!("{:.0} ms audible · {:.0} ms file\n{RULE}", wave.duration_ms, wave.file_ms));
        } else {
            let label = if !current {
                "Comparing attacks…"
            } else if report.is_some() {
                "Reference attack unknown"
            } else {
                "Analysis stopped. Clear and retry."
            };
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, FontId::proportional(11.), p.secondary);
            response.on_hover_text(RULE);
        }
        ui.horizontal(|ui| {
            let label = ui.colored_label(p.kick, "Attack");
            ui.add(egui::DragValue::new(&mut request.window_ms).range(5..=100).suffix(" ms").update_while_editing(false))
                .labelled_by(label.id)
                .on_hover_text(RULE);
            if w > 460. {
                ui.add_space(12.);
                ui.colored_label(p.accent_text(), "Decay");
                if let Some(wave) = report.and_then(|r| r.reference.as_ref()) {
                    ui.separator();
                    ui.small(format!("{:.0} ms audible · {:.0} ms file", wave.duration_ms, wave.file_ms));
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                whole = ui.small_button("Whole hit").on_hover_text("Find similar sound using the entire reference").clicked();
            });
        });
        ui.horizontal(|ui| {
            let label = ui.colored_label(
                p.accent_text(),
                if w > 400. {
                    "Max audible tail"
                } else if w >= 212. {
                    "Max audible"
                } else {
                    "Max"
                },
            );
            let mut shown = request.limit_ms.min(500);
            ui.spacing_mut().slider_width = (w - label.rect.width() - 80.).max(24.);
            if crate::controls::slider(ui, &mut shown, 5..=500, |s| s.show_value(false)).labelled_by(label.id).on_hover_text(RULE).changed() {
                request.limit_ms = shown;
            }
            ui.add(egui::DragValue::new(&mut request.limit_ms).range(5..=5000).suffix(" ms").update_while_editing(false))
                .labelled_by(label.id)
                .on_hover_text("Type a limit up to 5000 ms");
        });
        if let Some(report) = report.filter(|r| !r.anchor_unknown) {
            let mut status = format!("{} within limit", report.matches.len());
            if report.too_long > 0 {
                status.push_str(&format!(" · {} long", report.too_long));
            }
            if report.unknown > 0 {
                status.push_str(&format!(" · {} unknown", report.unknown));
            }
            if report.skipped > 0 {
                status.push_str(&format!(" · {} unchecked", report.skipped));
            }
            ui.add(egui::Label::new(egui::RichText::new(&status).small()).truncate()).on_hover_text(format!("{status}\n{RULE}"));
        }
    });
    if whole {
        browser.query.similar_to = Some(request.anchor.clone());
    }
    if clear || whole {
        browser.attack = None;
    }
}

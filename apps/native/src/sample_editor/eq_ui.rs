//! Interactive 4-Band Parametric EQ + PRE HP/LP Cut Filters tab (Cubase Equalizer style).

use crate::sample_editor::SampleEditorUiState;
use crate::sample_editor::fades_trim::{apply_recipe_change, track_drag};
use dawsu_application::Application;
use dawsu_application::sample_editor::{EqBandKind, FilterSlope, SampleEditorSnapshot, default_eq_bands, evaluate_eq_response_db};
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, RichText, Sense, Stroke, pos2, vec2};

const MIN_FREQ_HZ: f32 = 20.0;
const MAX_FREQ_HZ: f32 = 20_000.0;
const MAX_GAIN_DB: f32 = 24.0;
const CURVE_POINTS: usize = 160;
const CANVAS_HEIGHT: f32 = 160.0;
const BAND_NAMES: [&str; 4] = ["1 LO", "2 LMF", "3 HMF", "4 HI"];
const BAND_COLORS: [Color32; 4] =
    [Color32::from_rgb(95, 185, 255), Color32::from_rgb(80, 215, 175), Color32::from_rgb(245, 195, 85), Color32::from_rgb(235, 125, 155)];

pub fn show(ui: &mut egui::Ui, app: &mut Application, snap: &SampleEditorSnapshot, state: &mut SampleEditorUiState) {
    let p = crate::theme::palette();
    let mut recipe = snap.recipe.clone();
    let mut immediate_commit = false;
    let mut live_change = false;
    let mut drag_started = false;
    let mut drag_stopped = false;

    let sr = snap.metrics.map_or(48_000, |m| m.sample_rate.max(1));

    // 1. Interactive log-frequency EQ curve canvas with draggable band nodes.
    let desired = vec2(ui.available_width().max(320.0), CANVAS_HEIGHT);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    painter.rect(rect, CornerRadius::same(crate::theme::RADIUS_SMALL), Color32::from_rgb(15, 17, 22), Stroke::new(1.0, p.border), egui::StrokeKind::Inside);

    let inner = rect.shrink2(vec2(28.0, 14.0));
    let freq_to_x = |f: f32| -> f32 {
        let log_min = MIN_FREQ_HZ.ln();
        let log_max = MAX_FREQ_HZ.ln();
        let t = ((f.clamp(MIN_FREQ_HZ, MAX_FREQ_HZ).ln() - log_min) / (log_max - log_min)).clamp(0.0, 1.0);
        inner.left() + t * inner.width()
    };
    let x_to_freq = |x: f32| -> f32 {
        let log_min = MIN_FREQ_HZ.ln();
        let log_max = MAX_FREQ_HZ.ln();
        let t = ((x - inner.left()) / inner.width().max(1.0)).clamp(0.0, 1.0);
        (log_min + t * (log_max - log_min)).exp().clamp(MIN_FREQ_HZ, MAX_FREQ_HZ)
    };
    let db_to_y = |db: f32| -> f32 {
        let t = (db.clamp(-MAX_GAIN_DB, MAX_GAIN_DB) / MAX_GAIN_DB) * 0.5;
        inner.center().y - t * inner.height()
    };
    let y_to_db = |y: f32| -> f32 {
        let t = (inner.center().y - y) / (inner.height() * 0.5).max(1.0);
        (t * MAX_GAIN_DB).clamp(-MAX_GAIN_DB, MAX_GAIN_DB)
    };

    // Gridlines: frequency & dB
    let grid_stroke = Stroke::new(0.5, Color32::from_rgba_unmultiplied(120, 130, 150, 40));
    let zero_stroke = Stroke::new(1.0, Color32::from_rgba_unmultiplied(150, 165, 190, 90));
    for (f, label) in [(50.0, "50"), (100.0, "100"), (200.0, "200"), (500.0, "500"), (1_000.0, "1k"), (2_000.0, "2k"), (5_000.0, "5k"), (10_000.0, "10k")] {
        let x = freq_to_x(f);
        painter.line_segment([pos2(x, inner.top()), pos2(x, inner.bottom())], grid_stroke);
        painter.text(pos2(x, rect.bottom() - 2.0), Align2::CENTER_BOTTOM, label, FontId::monospace(8.5), p.muted);
    }
    for db in [-18.0_f32, -12.0, -6.0, 0.0, 6.0, 12.0, 18.0] {
        let y = db_to_y(db);
        painter.line_segment([pos2(inner.left(), y), pos2(inner.right(), y)], if db == 0.0 { zero_stroke } else { grid_stroke });
        if db as i32 % 12 == 0 {
            let txt = if db > 0.0 { format!("+{:.0}", db) } else { format!("{:.0}", db) };
            painter.text(pos2(rect.left() + 4.0, y), Align2::LEFT_CENTER, txt, FontId::monospace(8.5), p.muted);
        }
    }

    // Composite EQ response curve + fill
    let freqs: Vec<f32> = (0..CURVE_POINTS)
        .map(|i| {
            let t = i as f32 / (CURVE_POINTS - 1) as f32;
            (MIN_FREQ_HZ.ln() + t * (MAX_FREQ_HZ.ln() - MIN_FREQ_HZ.ln())).exp()
        })
        .collect();
    let resp_db = evaluate_eq_response_db(&recipe, sr, &freqs);
    let zero_y = db_to_y(0.0);
    let curve_pts: Vec<Pos2> = freqs.iter().zip(resp_db.iter()).map(|(&f, &db)| pos2(freq_to_x(f), db_to_y(db))).collect();

    // Subtle vertical fill segments toward 0 dB line
    let fill_col = if recipe.eq_enabled { Color32::from_rgba_unmultiplied(65, 165, 240, 38) } else { Color32::from_rgba_unmultiplied(120, 130, 145, 20) };
    for w in curve_pts.windows(2) {
        let quad = vec![pos2(w[0].x, zero_y), w[0], w[1], pos2(w[1].x, zero_y)];
        painter.add(egui::Shape::convex_polygon(quad, fill_col, Stroke::NONE));
    }
    let line_col = if recipe.eq_enabled { Color32::from_rgb(80, 185, 255) } else { p.muted };
    painter.add(egui::Shape::line(curve_pts, Stroke::new(1.8, line_col)));

    // Compute handle centers and handle pointer interactions
    let centers: [Pos2; 4] = std::array::from_fn(|i| {
        let b = recipe.eq_bands[i];
        let y_db = if b.kind.uses_gain() { b.gain_db } else { 0.0 };
        pos2(freq_to_x(b.freq_hz), db_to_y(y_db))
    });

    let hovered_band = resp.hover_pos().and_then(|hp| {
        centers
            .iter()
            .enumerate()
            .filter_map(|(i, &c)| {
                let d = hp.distance(c);
                (d <= 14.0).then_some((i, d))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    });

    if resp.drag_started()
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let nearest = centers
            .iter()
            .enumerate()
            .filter_map(|(i, &c)| {
                let d = pos.distance(c);
                (d <= 22.0).then_some((i, d))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i);
        state.dragging_eq_band = nearest;
        if nearest.is_some() {
            drag_started = true;
        }
    }
    if resp.dragged()
        && let Some(idx) = state.dragging_eq_band
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let b = &mut recipe.eq_bands[idx];
        b.enabled = true;
        b.freq_hz = x_to_freq(pos.x);
        if b.kind.uses_gain() {
            b.gain_db = y_to_db(pos.y);
        }
        live_change = true;
    }
    if resp.drag_stopped() && state.dragging_eq_band.take().is_some() {
        drag_stopped = true;
    }
    if resp.double_clicked()
        && let Some(idx) = hovered_band
    {
        recipe.eq_bands[idx].gain_db = 0.0;
        immediate_commit = true;
    }
    if let Some(idx) = hovered_band {
        let scroll_y = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll_y.abs() > 0.5 {
            let factor = if scroll_y > 0.0 { 1.12 } else { 1.0 / 1.12 };
            recipe.eq_bands[idx].q = (recipe.eq_bands[idx].q * factor).clamp(0.1, 16.0);
            live_change = true;
        }
    }

    // Draw 4 numbered handles
    for (i, &c) in centers.iter().enumerate() {
        let b = recipe.eq_bands[i];
        let active = recipe.eq_enabled && b.enabled;
        let is_hot = state.dragging_eq_band == Some(i) || hovered_band == Some(i);
        let radius = if is_hot { 9.5 } else { 8.0 };
        let col = if active { BAND_COLORS[i] } else { p.muted };
        painter.circle_filled(c, radius, if is_hot { col } else { col.gamma_multiply(0.85) });
        painter.circle_stroke(c, radius, Stroke::new(1.2, Color32::WHITE));
        painter.text(c, Align2::CENTER_CENTER, format!("{}", i + 1), FontId::proportional(9.5), Color32::BLACK);
    }

    ui.add_space(6.0);

    // 2. Bottom row: PRE HP/LP strip + 4 compact band cards
    const EQ_CARD_MIN_H: f32 = 108.0;
    ui.columns(5, |cols| {
        // PRE Cut Filters + Master EQ toggle
        egui::Frame::new()
            .fill(p.chrome)
            .stroke(Stroke::new(1.0, p.border))
            .corner_radius(CornerRadius::same(crate::theme::RADIUS_SMALL))
            .inner_margin(egui::Margin::same(5))
            .show(&mut cols[0], |ui| {
                ui.set_min_height(EQ_CARD_MIN_H);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("PRE").strong().size(11.0).color(Color32::from_rgb(235, 110, 100)));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Flat").on_hover_text("Reset all EQ bands and disable PRE filters").clicked() {
                            recipe.pre_hp_enabled = false;
                            recipe.pre_lp_enabled = false;
                            recipe.eq_enabled = true;
                            recipe.eq_bands = default_eq_bands();
                            immediate_commit = true;
                        }
                    });
                });
                ui.add_space(2.0);
                // In a small window the slope button gets the room of the unit.
                let hertz = if ui.available_width() < 150.0 { "" } else { " Hz" };
                if crate::chrome::switch_row(ui, &mut recipe.eq_enabled, "EQ On", true).changed() {
                    immediate_commit = true;
                }
                ui.horizontal(|ui| {
                    ui.set_min_height(28.0);
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.spacing_mut().button_padding.x = 4.0;
                    if crate::chrome::switch_row(ui, &mut recipe.pre_hp_enabled, "HP", true).changed() {
                        immediate_commit = true;
                    }
                    let hp = crate::controls::add_enabled(
                        ui,
                        recipe.pre_hp_enabled,
                        egui::DragValue::new(&mut recipe.pre_hp_freq_hz).range(20.0..=2_000.0).speed(5.0).suffix(hertz).fixed_decimals(0),
                    );
                    track_drag(&hp, &mut live_change, &mut drag_started, &mut drag_stopped);
                    let hp_short = if recipe.pre_hp_slope == FilterSlope::Slope12 { "12" } else { "24" };
                    if crate::controls::add_enabled(ui, recipe.pre_hp_enabled, egui::Button::new(hp_short).small())
                        .on_hover_text(format!("High-pass slope: {} dB/oct", hp_short))
                        .clicked()
                    {
                        recipe.pre_hp_slope = if recipe.pre_hp_slope == FilterSlope::Slope12 { FilterSlope::Slope24 } else { FilterSlope::Slope12 };
                        immediate_commit = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.set_min_height(28.0);
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.spacing_mut().button_padding.x = 4.0;
                    if crate::chrome::switch_row(ui, &mut recipe.pre_lp_enabled, "LP", true).changed() {
                        immediate_commit = true;
                    }
                    let lp = crate::controls::add_enabled(
                        ui,
                        recipe.pre_lp_enabled,
                        egui::DragValue::new(&mut recipe.pre_lp_freq_hz).range(500.0..=20_000.0).speed(40.0).suffix(hertz).fixed_decimals(0),
                    );
                    track_drag(&lp, &mut live_change, &mut drag_started, &mut drag_stopped);
                    let lp_short = if recipe.pre_lp_slope == FilterSlope::Slope12 { "12" } else { "24" };
                    if crate::controls::add_enabled(ui, recipe.pre_lp_enabled, egui::Button::new(lp_short).small())
                        .on_hover_text(format!("Low-pass slope: {} dB/oct", lp_short))
                        .clicked()
                    {
                        recipe.pre_lp_slope = if recipe.pre_lp_slope == FilterSlope::Slope12 { FilterSlope::Slope24 } else { FilterSlope::Slope12 };
                        immediate_commit = true;
                    }
                });
            });

        // 4 Band Cards
        for i in 0..4 {
            let band = &mut recipe.eq_bands[i];
            let enabled = recipe.eq_enabled && band.enabled;
            egui::Frame::new()
                .fill(p.chrome)
                .stroke(Stroke::new(1.0, if enabled { BAND_COLORS[i].gamma_multiply(0.5) } else { p.border }))
                .corner_radius(CornerRadius::same(crate::theme::RADIUS_SMALL))
                .inner_margin(egui::Margin::same(5))
                .show(&mut cols[i + 1], |ui| {
                    ui.set_min_height(EQ_CARD_MIN_H);
                    ui.horizontal(|ui| {
                        ui.set_min_height(24.0);
                        let on = crate::chrome::switch(ui, band.enabled);
                        on.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, band.enabled, format!("Use {}", BAND_NAMES[i])));
                        if on.clicked() {
                            band.enabled = !band.enabled;
                            immediate_commit = true;
                        }
                        ui.label(RichText::new(BAND_NAMES[i]).strong().size(10.5).color(BAND_COLORS[i]));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            crate::controls::combo(("se-eq-kind", i)).width(46.0).selected_text(band.kind.short_label()).show_ui(ui, |ui| {
                                for kind in EqBandKind::ALL {
                                    if ui.selectable_value(&mut band.kind, kind, kind.label()).changed() {
                                        immediate_commit = true;
                                    }
                                }
                            });
                        });
                    });

                    ui.horizontal(|ui| {
                        ui.add_sized([26.0, 16.0], egui::Label::new(RichText::new("Gain").size(10.0).color(p.muted)));
                        let g = crate::controls::add_enabled(
                            ui,
                            enabled && band.kind.uses_gain(),
                            egui::DragValue::new(&mut band.gain_db).range(-24.0..=24.0).speed(0.2).suffix(" dB").fixed_decimals(1),
                        );
                        track_drag(&g, &mut live_change, &mut drag_started, &mut drag_stopped);
                    });
                    ui.horizontal(|ui| {
                        ui.add_sized([26.0, 16.0], egui::Label::new(RichText::new("Freq").size(10.0).color(p.muted)));
                        let speed = (band.freq_hz * 0.015).max(1.0);
                        let f = crate::controls::add_enabled(
                            ui,
                            enabled,
                            egui::DragValue::new(&mut band.freq_hz).range(20.0..=20_000.0).speed(speed).suffix(" Hz").fixed_decimals(0),
                        );
                        track_drag(&f, &mut live_change, &mut drag_started, &mut drag_stopped);
                    });
                    ui.horizontal(|ui| {
                        ui.add_sized([26.0, 16.0], egui::Label::new(RichText::new("Q").size(10.0).color(p.muted)));
                        let q = crate::controls::add_enabled(ui, enabled, egui::DragValue::new(&mut band.q).range(0.1..=16.0).speed(0.04).fixed_decimals(2));
                        track_drag(&q, &mut live_change, &mut drag_started, &mut drag_stopped);
                    });
                });
        }
    });

    apply_recipe_change(app, &snap.recipe, recipe, state, immediate_commit, live_change, drag_started, drag_stopped);
}

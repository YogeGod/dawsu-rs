//! Phase D2 UI controls: Pitch & Time Stretch, Filters & 3-Band EQ, Transient Punch, and Compressor.

use crate::sample_editor::SampleEditorUiState;
use crate::sample_editor::controls::{apply_recipe_change, track_drag};
use dawsu_application::Application;
use dawsu_application::sample_editor::SampleEditorSnapshot;
use eframe::egui::{self, Color32, CornerRadius, FontId, Rect, RichText, Stroke, pos2, vec2};

pub fn show_pitch_tone(ui: &mut egui::Ui, app: &mut Application, snap: &SampleEditorSnapshot, state: &mut SampleEditorUiState) {
    let p = crate::theme::palette();
    let mut recipe = snap.recipe.clone();
    let mut immediate_commit = false;
    let mut live_change = false;
    let mut drag_started = false;
    let mut drag_stopped = false;

    ui.columns(2, |cols| {
        // Column 1: Pitch & Time Stretch
        cols[0].group(|ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Pitch & Stretch").strong().color(p.text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Reset").on_hover_text("Reset pitch and stretch to unity").clicked() {
                        recipe.pitch_semitones = 0.0;
                        recipe.pitch_cents = 0.0;
                        recipe.time_stretch = 1.0;
                        immediate_commit = true;
                    }
                });
            });
            ui.add_space(2.0);
            let st_resp = ui.add(egui::Slider::new(&mut recipe.pitch_semitones, -24.0..=24.0).text("Pitch").suffix(" st").fixed_decimals(1));
            track_drag(&st_resp, &mut live_change, &mut drag_started, &mut drag_stopped);

            let cents_resp = ui.add(egui::Slider::new(&mut recipe.pitch_cents, -100.0..=100.0).text("Fine").suffix(" ct").fixed_decimals(0));
            track_drag(&cents_resp, &mut live_change, &mut drag_started, &mut drag_stopped);

            let stretch_resp = ui.add(egui::Slider::new(&mut recipe.time_stretch, 0.25..=4.0).logarithmic(true).text("Length").suffix("x").fixed_decimals(2));
            track_drag(&stretch_resp, &mut live_change, &mut drag_started, &mut drag_stopped);
        });

        // Column 2: Filters & 3-Band EQ
        cols[1].group(|ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Filters & 3-Band EQ").strong().color(p.text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Flat").on_hover_text("Disable filters and flatten EQ").clicked() {
                        recipe.hp_enabled = false;
                        recipe.lp_enabled = false;
                        recipe.eq_low_db = 0.0;
                        recipe.eq_mid_db = 0.0;
                        recipe.eq_high_db = 0.0;
                        immediate_commit = true;
                    }
                });
            });
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                if ui.checkbox(&mut recipe.hp_enabled, "High-Pass").changed() {
                    immediate_commit = true;
                }
                let hp_resp = ui.add_enabled(
                    recipe.hp_enabled,
                    egui::Slider::new(&mut recipe.hp_freq_hz, 20.0..=2_000.0).logarithmic(true).suffix(" Hz").fixed_decimals(0),
                );
                track_drag(&hp_resp, &mut live_change, &mut drag_started, &mut drag_stopped);
            });
            ui.horizontal(|ui| {
                if ui.checkbox(&mut recipe.lp_enabled, "Low-Pass").changed() {
                    immediate_commit = true;
                }
                let lp_resp = ui.add_enabled(
                    recipe.lp_enabled,
                    egui::Slider::new(&mut recipe.lp_freq_hz, 500.0..=20_000.0).logarithmic(true).suffix(" Hz").fixed_decimals(0),
                );
                track_drag(&lp_resp, &mut live_change, &mut drag_started, &mut drag_stopped);
            });

            let low_resp = ui.add(egui::Slider::new(&mut recipe.eq_low_db, -18.0..=18.0).text("Low (120 Hz)").suffix(" dB").fixed_decimals(1));
            track_drag(&low_resp, &mut live_change, &mut drag_started, &mut drag_stopped);

            let mid_resp = ui.add(egui::Slider::new(&mut recipe.eq_mid_db, -18.0..=18.0).text("Mid").suffix(" dB").fixed_decimals(1));
            track_drag(&mid_resp, &mut live_change, &mut drag_started, &mut drag_stopped);

            let mid_f_resp =
                ui.add(egui::Slider::new(&mut recipe.eq_mid_freq_hz, 200.0..=8_000.0).logarithmic(true).text("Mid Freq").suffix(" Hz").fixed_decimals(0));
            track_drag(&mid_f_resp, &mut live_change, &mut drag_started, &mut drag_stopped);

            let high_resp = ui.add(egui::Slider::new(&mut recipe.eq_high_db, -18.0..=18.0).text("High (6 kHz)").suffix(" dB").fixed_decimals(1));
            track_drag(&high_resp, &mut live_change, &mut drag_started, &mut drag_stopped);
        });
    });

    apply_recipe_change(app, &snap.recipe, recipe, state, immediate_commit, live_change, drag_started, drag_stopped);
}

pub fn show_dynamics(ui: &mut egui::Ui, app: &mut Application, snap: &SampleEditorSnapshot, state: &mut SampleEditorUiState) {
    let p = crate::theme::palette();
    let mut recipe = snap.recipe.clone();
    let mut immediate_commit = false;
    let mut live_change = false;
    let mut drag_started = false;
    let mut drag_stopped = false;

    ui.columns(2, |cols| {
        // Column 1: Transient Punch Shaper
        cols[0].group(|ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Transient Punch").strong().color(p.text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Reset").clicked() {
                        recipe.transient_attack = 0.0;
                        recipe.transient_sustain = 0.0;
                        immediate_commit = true;
                    }
                });
            });
            ui.add_space(2.0);
            let mut atk_pct = recipe.transient_attack * 100.0;
            let atk_resp = ui.add(egui::Slider::new(&mut atk_pct, -100.0..=100.0).text("Attack").suffix("%").fixed_decimals(0));
            if atk_resp.changed() {
                recipe.transient_attack = atk_pct / 100.0;
            }
            track_drag(&atk_resp, &mut live_change, &mut drag_started, &mut drag_stopped);

            let mut sus_pct = recipe.transient_sustain * 100.0;
            let sus_resp = ui.add(egui::Slider::new(&mut sus_pct, -100.0..=100.0).text("Sustain").suffix("%").fixed_decimals(0));
            if sus_resp.changed() {
                recipe.transient_sustain = sus_pct / 100.0;
            }
            track_drag(&sus_resp, &mut live_change, &mut drag_started, &mut drag_stopped);
        });

        // Column 2: Single-Band Compressor + Live GR Meter
        cols[1].group(|ui| {
            ui.horizontal(|ui| {
                if ui.checkbox(&mut recipe.comp_enabled, "").changed() {
                    immediate_commit = true;
                }
                ui.label(RichText::new("Compressor").strong().color(p.text));
            });
            ui.add_space(2.0);
            let en = recipe.comp_enabled;
            let thr = ui.add_enabled(en, egui::Slider::new(&mut recipe.comp_threshold_db, -48.0..=0.0).text("Threshold").suffix(" dB").fixed_decimals(1));
            track_drag(&thr, &mut live_change, &mut drag_started, &mut drag_stopped);

            let rat = ui.add_enabled(en, egui::Slider::new(&mut recipe.comp_ratio, 1.0..=20.0).text("Ratio").suffix(":1").fixed_decimals(1));
            track_drag(&rat, &mut live_change, &mut drag_started, &mut drag_stopped);

            let atk =
                ui.add_enabled(en, egui::Slider::new(&mut recipe.comp_attack_ms, 0.5..=100.0).logarithmic(true).text("Attack").suffix(" ms").fixed_decimals(1));
            track_drag(&atk, &mut live_change, &mut drag_started, &mut drag_stopped);

            let rel = ui.add_enabled(
                en,
                egui::Slider::new(&mut recipe.comp_release_ms, 10.0..=500.0).logarithmic(true).text("Release").suffix(" ms").fixed_decimals(0),
            );
            track_drag(&rel, &mut live_change, &mut drag_started, &mut drag_stopped);

            let mk = ui.add_enabled(en, egui::Slider::new(&mut recipe.comp_makeup_db, 0.0..=24.0).text("Makeup").suffix(" dB").fixed_decimals(1));
            track_drag(&mk, &mut live_change, &mut drag_started, &mut drag_stopped);

            ui.add_space(4.0);
            let gr_db = snap.metrics.map_or(0.0, |m| m.comp_peak_gr_db);
            draw_gr_meter(ui, gr_db);
        });
    });

    apply_recipe_change(app, &snap.recipe, recipe, state, immediate_commit, live_change, drag_started, drag_stopped);
}

fn draw_gr_meter(ui: &mut egui::Ui, gr_db: f32) {
    let p = crate::theme::palette();
    let desired = vec2(ui.available_width().max(120.0), 16.0);
    let (rect, _) = ui.allocate_exact_size(desired, egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect(rect, CornerRadius::same(crate::theme::RADIUS_SMALL), p.panel, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
    let frac = (gr_db / 24.0).clamp(0.0, 1.0);
    if frac > 0.005 {
        let fill_w = (rect.width() - 2.0) * frac;
        let fill = Rect::from_min_max(pos2(rect.right() - 1.0 - fill_w, rect.top() + 1.0), pos2(rect.right() - 1.0, rect.bottom() - 1.0));
        painter.rect_filled(fill, CornerRadius::same(crate::theme::RADIUS_MARK), Color32::from_rgb(220, 130, 50));
    }
    let label = if gr_db > 0.05 { format!("Gain Reduction: -{gr_db:.1} dB") } else { "Gain Reduction: 0.0 dB".into() };
    painter.text(rect.center(), egui::Align2::CENTER_CENTER, label, FontId::monospace(10.0), p.text);
}

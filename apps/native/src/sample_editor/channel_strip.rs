//! Cubase-inspired Channel Strip tab: vertical colored module strips for
//! Pitch & Stretch, Env Shaper (Transient), Compressor (+ transfer curve & GR meter), and Output & Limiter.

use crate::sample_editor::SampleEditorUiState;
use crate::sample_editor::fades_trim::{apply_recipe_change, track_drag};
use crate::sample_editor::knob::RotaryKnob;
use dawsu_application::Application;
use dawsu_application::sample_editor::{NormalizeMode, SampleEditorSnapshot};
use eframe::egui::{self, Color32, CornerRadius, FontId, Rect, RichText, Stroke, pos2, vec2};

const COL_PITCH: Color32 = Color32::from_rgb(44, 122, 123);
const COL_ENV: Color32 = Color32::from_rgb(47, 133, 90);
const COL_COMP: Color32 = Color32::from_rgb(56, 108, 176);
const COL_OUT: Color32 = Color32::from_rgb(184, 74, 57);

pub fn show(ui: &mut egui::Ui, app: &mut Application, snap: &SampleEditorSnapshot, state: &mut SampleEditorUiState) {
    let p = crate::theme::palette();
    let mut recipe = snap.recipe.clone();
    let mut immediate_commit = false;
    let mut live_change = false;
    let mut drag_started = false;
    let mut drag_stopped = false;

    ui.columns(4, |cols| {
        // Module 1: Pitch & Stretch
        module_frame(&mut cols[0], COL_PITCH, "Pitch & Stretch", None, |ui| {
            ui.horizontal_wrapped(|ui| {
                let st = RotaryKnob::new(&mut recipe.pitch_semitones, -24.0..=24.0, "Pitch")
                    .suffix(" st")
                    .decimals(1)
                    .default_value(0.0)
                    .bipolar(true)
                    .color(COL_PITCH)
                    .show(ui);
                track_drag(&st, &mut live_change, &mut drag_started, &mut drag_stopped);

                let ct = RotaryKnob::new(&mut recipe.pitch_cents, -100.0..=100.0, "Fine")
                    .suffix(" ct")
                    .decimals(0)
                    .default_value(0.0)
                    .bipolar(true)
                    .color(COL_PITCH)
                    .show(ui);
                track_drag(&ct, &mut live_change, &mut drag_started, &mut drag_stopped);
            });

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let len = RotaryKnob::new(&mut recipe.time_stretch, 0.25..=4.0, "Length")
                    .suffix("x")
                    .decimals(2)
                    .default_value(1.0)
                    .logarithmic(true)
                    .color(COL_PITCH)
                    .show(ui);
                track_drag(&len, &mut live_change, &mut drag_started, &mut drag_stopped);
            });

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.small_button("Reset").on_hover_text("Reset pitch and stretch to unity").clicked() {
                    recipe.pitch_semitones = 0.0;
                    recipe.pitch_cents = 0.0;
                    recipe.time_stretch = 1.0;
                    immediate_commit = true;
                }
            });
        });

        // Module 2: Env Shaper (Transient Designer)
        module_frame(&mut cols[1], COL_ENV, "Env Shaper", None, |ui| {
            draw_transient_preview(ui, recipe.transient_attack, recipe.transient_sustain);
            ui.add_space(4.0);

            ui.horizontal_wrapped(|ui| {
                let mut atk_pct = recipe.transient_attack * 100.0;
                let atk =
                    RotaryKnob::new(&mut atk_pct, -100.0..=100.0, "Attack").suffix("%").decimals(0).default_value(0.0).bipolar(true).color(COL_ENV).show(ui);
                if atk.changed() {
                    recipe.transient_attack = atk_pct / 100.0;
                }
                track_drag(&atk, &mut live_change, &mut drag_started, &mut drag_stopped);

                let mut sus_pct = recipe.transient_sustain * 100.0;
                let sus =
                    RotaryKnob::new(&mut sus_pct, -100.0..=100.0, "Sustain").suffix("%").decimals(0).default_value(0.0).bipolar(true).color(COL_ENV).show(ui);
                if sus.changed() {
                    recipe.transient_sustain = sus_pct / 100.0;
                }
                track_drag(&sus, &mut live_change, &mut drag_started, &mut drag_stopped);
            });

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.small_button("Reset").on_hover_text("Reset transient attack and sustain").clicked() {
                    recipe.transient_attack = 0.0;
                    recipe.transient_sustain = 0.0;
                    immediate_commit = true;
                }
            });
        });

        // Module 3: Compressor (+ Transfer Curve & GR Meter)
        let mut comp_on = recipe.comp_enabled;
        let comp_was_on = recipe.comp_enabled;
        module_frame(&mut cols[2], COL_COMP, "Compressor", Some(&mut comp_on), |ui| {
            draw_comp_curve(ui, recipe.comp_threshold_db, recipe.comp_ratio, comp_was_on);
            ui.add_space(3.0);
            let gr_db = snap.metrics.map_or(0.0, |m| m.comp_peak_gr_db);
            draw_gr_meter(ui, gr_db);
            ui.add_space(4.0);

            crate::controls::enabled_ui(ui, comp_was_on, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let thr = RotaryKnob::new(&mut recipe.comp_threshold_db, -48.0..=0.0, "Thresh")
                        .suffix(" dB")
                        .decimals(1)
                        .default_value(-12.0)
                        .color(COL_COMP)
                        .show(ui);
                    track_drag(&thr, &mut live_change, &mut drag_started, &mut drag_stopped);

                    let rat = RotaryKnob::new(&mut recipe.comp_ratio, 1.0..=20.0, "Ratio").suffix(":1").decimals(1).default_value(4.0).color(COL_COMP).show(ui);
                    track_drag(&rat, &mut live_change, &mut drag_started, &mut drag_stopped);

                    let mk =
                        RotaryKnob::new(&mut recipe.comp_makeup_db, 0.0..=24.0, "Makeup").suffix(" dB").decimals(1).default_value(0.0).color(COL_COMP).show(ui);
                    track_drag(&mk, &mut live_change, &mut drag_started, &mut drag_stopped);
                });

                ui.add_space(2.0);
                ui.horizontal_wrapped(|ui| {
                    let atk = RotaryKnob::new(&mut recipe.comp_attack_ms, 0.5..=100.0, "Atk")
                        .suffix(" ms")
                        .decimals(1)
                        .default_value(5.0)
                        .logarithmic(true)
                        .color(COL_COMP)
                        .show(ui);
                    track_drag(&atk, &mut live_change, &mut drag_started, &mut drag_stopped);

                    let rel = RotaryKnob::new(&mut recipe.comp_release_ms, 10.0..=500.0, "Rel")
                        .suffix(" ms")
                        .decimals(0)
                        .default_value(80.0)
                        .logarithmic(true)
                        .color(COL_COMP)
                        .show(ui);
                    track_drag(&rel, &mut live_change, &mut drag_started, &mut drag_stopped);
                });
            });
        });
        if comp_on != recipe.comp_enabled {
            recipe.comp_enabled = comp_on;
            immediate_commit = true;
        }

        // Module 4: Output & Limiter
        module_frame(&mut cols[3], COL_OUT, "Output & Limiter", None, |ui| {
            ui.horizontal_wrapped(|ui| {
                let gain = RotaryKnob::new(&mut recipe.gain_db, -24.0..=24.0, "Gain")
                    .suffix(" dB")
                    .decimals(1)
                    .default_value(0.0)
                    .bipolar(true)
                    .color(COL_OUT)
                    .show(ui);
                track_drag(&gain, &mut live_change, &mut drag_started, &mut drag_stopped);

                if recipe.normalize_mode != NormalizeMode::Off {
                    let max_target = if recipe.normalize_mode == NormalizeMode::TruePeakOsuSafe { -0.3 } else { 0.0 };
                    let tgt = RotaryKnob::new(&mut recipe.normalize_target_db, -12.0..=max_target, "Target")
                        .suffix(" dB")
                        .decimals(1)
                        .default_value(max_target)
                        .color(COL_OUT)
                        .show(ui);
                    track_drag(&tgt, &mut live_change, &mut drag_started, &mut drag_stopped);
                }
            });

            ui.add_space(4.0);
            let normalize = ui.label(RichText::new("Normalize").size(10.5).color(p.muted)).id;
            crate::controls::combo("se-strip-norm-mode")
                .width((ui.available_width() - 4.0).max(80.0))
                .selected_text(recipe.normalize_mode.label())
                .show_ui(ui, |ui| {
                    for mode in NormalizeMode::ALL {
                        if ui.selectable_value(&mut recipe.normalize_mode, mode, mode.label()).changed() {
                            if mode == NormalizeMode::TruePeakOsuSafe && recipe.normalize_target_db > -0.3 {
                                recipe.normalize_target_db = -0.3;
                            }
                            immediate_commit = true;
                        }
                    }
                })
                .response
                .labelled_by(normalize);

            ui.add_space(4.0);
            if crate::chrome::switch_text(ui, &mut recipe.safety_limiter, RichText::new("Safety limiter (-0.3 dBTP)").size(12.0), true).changed() {
                immediate_commit = true;
            }
        });
    });

    apply_recipe_change(app, &snap.recipe, recipe, state, immediate_commit, live_change, drag_started, drag_stopped);
}

const STRIP_MODULE_H: f32 = 336.0;

fn module_frame(ui: &mut egui::Ui, header_color: Color32, title: &str, toggle: Option<&mut bool>, body: impl FnOnce(&mut egui::Ui)) {
    let p = crate::theme::palette();
    egui::Frame::new()
        .fill(p.chrome)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(crate::theme::RADIUS_SMALL))
        .inner_margin(egui::Margin::same(6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_min_height(STRIP_MODULE_H);
            let active = toggle.as_ref().is_none_or(|v| **v);
            let banner_fill = if active { header_color } else { header_color.gamma_multiply(0.45) };
            egui::Frame::new()
                .fill(banner_fill)
                .corner_radius(CornerRadius::same(crate::theme::RADIUS_SMALL))
                .inner_margin(egui::Margin::symmetric(6, 3))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.set_min_height(18.0);
                    ui.horizontal(|ui| {
                        if let Some(flag) = toggle {
                            let on = *flag;
                            let switch = crate::chrome::switch(ui, on);
                            switch.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, format!("Use {title}")));
                            if switch.clicked() {
                                *flag = !on;
                            }
                        }
                        ui.label(RichText::new(title).strong().size(11.0).color(Color32::WHITE));
                    });
                });
            ui.add_space(6.0);
            body(ui);
        });
}

fn draw_transient_preview(ui: &mut egui::Ui, attack: f32, sustain: f32) {
    let p = crate::theme::palette();
    let desired = vec2(ui.available_width().max(80.0), 46.0);
    let (rect, _) = ui.allocate_exact_size(desired, egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect(rect, CornerRadius::same(crate::theme::RADIUS_SMALL), p.panel, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);

    let r = rect.shrink(4.0);
    let peak_y = r.bottom() - r.height() * (0.55 + attack * 0.35).clamp(0.15, 0.95);
    let sus_y = r.bottom() - r.height() * (0.35 + sustain * 0.25).clamp(0.10, 0.75);
    let pts = vec![
        pos2(r.left(), r.bottom()),
        pos2(r.left() + r.width() * 0.14, peak_y),
        pos2(r.left() + r.width() * 0.35, sus_y),
        pos2(r.left() + r.width() * 0.72, sus_y * 0.65 + r.bottom() * 0.35),
        pos2(r.right(), r.bottom()),
    ];
    painter.add(egui::Shape::convex_polygon(pts.clone(), Color32::from_rgba_unmultiplied(47, 133, 90, 70), Stroke::NONE));
    painter.add(egui::Shape::line(pts, Stroke::new(1.6, Color32::from_rgb(88, 210, 150))));
}

fn draw_comp_curve(ui: &mut egui::Ui, threshold_db: f32, ratio: f32, enabled: bool) {
    let p = crate::theme::palette();
    let desired = vec2(ui.available_width().max(80.0), 46.0);
    let (rect, _) = ui.allocate_exact_size(desired, egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect(rect, CornerRadius::same(crate::theme::RADIUS_SMALL), p.panel, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);

    let r = rect.shrink(4.0);
    let db_to_t = |db: f32| ((db + 48.0) / 48.0).clamp(0.0, 1.0);
    let thr_t = db_to_t(threshold_db);
    let out_top_db = threshold_db + (0.0 - threshold_db) / ratio.max(1.0);
    let out_top_t = db_to_t(out_top_db);

    let p0 = pos2(r.left(), r.bottom());
    let p1 = pos2(r.left() + r.width() * thr_t, r.bottom() - r.height() * thr_t);
    let p2 = pos2(r.right(), r.bottom() - r.height() * out_top_t);
    let p_br = pos2(r.right(), r.bottom());

    let fill = if enabled { Color32::from_rgba_unmultiplied(40, 125, 175, 90) } else { Color32::from_rgba_unmultiplied(90, 95, 110, 45) };
    let stroke = if enabled { Color32::from_rgb(90, 185, 240) } else { p.muted };
    painter.add(egui::Shape::convex_polygon(vec![p0, p1, p2, p_br], fill, Stroke::NONE));
    painter.add(egui::Shape::line(vec![p0, p1, p2], Stroke::new(1.6, stroke)));
    painter.circle_filled(p1, 2.5, Color32::WHITE);
}

fn draw_gr_meter(ui: &mut egui::Ui, gr_db: f32) {
    let p = crate::theme::palette();
    let desired = vec2(ui.available_width().max(80.0), 15.0);
    let (rect, _) = ui.allocate_exact_size(desired, egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect(rect, CornerRadius::same(crate::theme::RADIUS_SMALL), p.panel, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
    let frac = (gr_db / 24.0).clamp(0.0, 1.0);
    if frac > 0.005 {
        let fill_w = (rect.width() - 2.0) * frac;
        let fill = Rect::from_min_max(pos2(rect.right() - 1.0 - fill_w, rect.top() + 1.0), pos2(rect.right() - 1.0, rect.bottom() - 1.0));
        painter.rect_filled(fill, CornerRadius::same(crate::theme::RADIUS_MARK), Color32::from_rgb(220, 130, 50));
    }
    let label = if gr_db > 0.05 { format!("GR -{gr_db:.1} dB") } else { "GR 0.0 dB".into() };
    painter.text(rect.center(), egui::Align2::CENTER_CENTER, label, FontId::monospace(9.5), p.text);
}

//! Grouped Phase D1 DSP controls: Trim & Cleanup, Fades, and Level & Normalize.

use crate::sample_editor::SampleEditorUiState;
use dawsu_application::Application;
use dawsu_application::sample_editor::{FadeCurve, NormalizeMode, SampleEditRecipe, SampleEditorSnapshot};
use eframe::egui::{self, RichText};

/// Shown next to "Remove leading silence" when the trim removed nothing.
pub(crate) const NOTHING_TO_TRIM: &str = "Nothing to trim: the sound starts within 0.5 ms";

pub fn show(ui: &mut egui::Ui, app: &mut Application, snap: &SampleEditorSnapshot, state: &mut SampleEditorUiState) {
    let p = crate::theme::palette();
    let dur_ms = snap.source_duration_ms.max(1.0) as f32;
    let mut recipe = snap.recipe.clone();
    let mut immediate_commit = false;
    let mut live_change = false;
    let mut drag_started = false;
    let mut drag_stopped = false;

    ui.columns(3, |cols| {
        // Column 1: Trim & Cleanup
        cols[0].group(|ui| {
            ui.label(RichText::new("Trim & Cleanup").strong().color(p.text));
            ui.add_space(2.0);
            let max_start = (recipe.trim_end_ms.unwrap_or(dur_ms) - 1.0).max(0.0);
            let start_resp = ui.add(egui::Slider::new(&mut recipe.trim_start_ms, 0.0..=max_start).text("Start").suffix(" ms").fixed_decimals(1));
            track_drag(&start_resp, &mut live_change, &mut drag_started, &mut drag_stopped);

            let mut end_val = recipe.trim_end_ms.unwrap_or(dur_ms);
            let min_end = (recipe.trim_start_ms + 1.0).min(dur_ms);
            let end_resp = ui.add(egui::Slider::new(&mut end_val, min_end..=dur_ms).text("End").suffix(" ms").fixed_decimals(1));
            if end_resp.changed() {
                recipe.trim_end_ms = if (dur_ms - end_val).abs() < 0.5 { None } else { Some(end_val) };
            }
            track_drag(&end_resp, &mut live_change, &mut drag_started, &mut drag_stopped);

            ui.horizontal_wrapped(|ui| {
                if ui.checkbox(&mut recipe.remove_leading_silence, "Remove leading silence (-60 dB)").changed() {
                    immediate_commit = true;
                }
                if snap.leading_silence_trims_nothing && recipe.remove_leading_silence {
                    ui.label(RichText::new(NOTHING_TO_TRIM).size(11.0).color(p.muted));
                }
            });
            if ui.checkbox(&mut recipe.zero_cross_snap, "Zero-crossing snap (±5 ms)").changed() {
                immediate_commit = true;
            }
            ui.horizontal(|ui| {
                if ui.checkbox(&mut recipe.reverse, "Reverse").changed() {
                    immediate_commit = true;
                }
                if ui.checkbox(&mut recipe.dc_remove, "Remove DC offset").changed() {
                    immediate_commit = true;
                }
            });
        });

        // Column 2: Fades
        cols[1].group(|ui| {
            ui.label(RichText::new("Fades").strong().color(p.text));
            ui.add_space(2.0);
            let max_fade = dur_ms.clamp(10.0, 2_000.0);
            let fi_resp = ui.add(egui::Slider::new(&mut recipe.fade_in_ms, 0.0..=max_fade).text("Fade in").suffix(" ms").fixed_decimals(1));
            track_drag(&fi_resp, &mut live_change, &mut drag_started, &mut drag_stopped);
            ui.horizontal(|ui| {
                ui.label(RichText::new("In curve").size(11.0).color(p.muted));
                for curve in FadeCurve::ALL {
                    if ui.selectable_value(&mut recipe.fade_in_curve, curve, curve.label()).changed() {
                        immediate_commit = true;
                    }
                }
            });

            ui.add_space(4.0);
            let fo_resp = ui.add(egui::Slider::new(&mut recipe.fade_out_ms, 0.0..=max_fade).text("Fade out").suffix(" ms").fixed_decimals(1));
            track_drag(&fo_resp, &mut live_change, &mut drag_started, &mut drag_stopped);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Out curve").size(11.0).color(p.muted));
                for curve in FadeCurve::ALL {
                    if ui.selectable_value(&mut recipe.fade_out_curve, curve, curve.label()).changed() {
                        immediate_commit = true;
                    }
                }
            });
        });

        // Column 3: Level & Normalize
        cols[2].group(|ui| {
            ui.label(RichText::new("Level & Normalize").strong().color(p.text));
            ui.add_space(2.0);
            let gain_resp = ui.add(egui::Slider::new(&mut recipe.gain_db, -24.0..=24.0).text("Gain").suffix(" dB").fixed_decimals(1));
            track_drag(&gain_resp, &mut live_change, &mut drag_started, &mut drag_stopped);

            ui.horizontal(|ui| {
                ui.label(RichText::new("Normalize").size(11.0).color(p.muted));
                egui::ComboBox::from_id_salt("sample-editor-norm-mode").selected_text(recipe.normalize_mode.label()).show_ui(ui, |ui| {
                    for mode in NormalizeMode::ALL {
                        if ui.selectable_value(&mut recipe.normalize_mode, mode, mode.label()).changed() {
                            if mode == NormalizeMode::TruePeakOsuSafe && recipe.normalize_target_db > -0.3 {
                                recipe.normalize_target_db = -0.3;
                            }
                            immediate_commit = true;
                        }
                    }
                });
            });

            if recipe.normalize_mode != NormalizeMode::Off {
                let max_target = if recipe.normalize_mode == NormalizeMode::TruePeakOsuSafe { -0.3 } else { 0.0 };
                let tgt_resp = ui.add(egui::Slider::new(&mut recipe.normalize_target_db, -12.0..=max_target).text("Target").suffix(" dB").fixed_decimals(1));
                track_drag(&tgt_resp, &mut live_change, &mut drag_started, &mut drag_stopped);
            }

            if ui.checkbox(&mut recipe.safety_limiter, "Safety limiter (-0.3 dBTP)").changed() {
                immediate_commit = true;
            }
        });
    });

    apply_recipe_change(app, &snap.recipe, recipe, state, immediate_commit, live_change, drag_started, drag_stopped);
}

pub(crate) fn track_drag(resp: &egui::Response, live_change: &mut bool, drag_started: &mut bool, drag_stopped: &mut bool) {
    if resp.drag_started() {
        *drag_started = true;
    }
    if resp.changed() {
        *live_change = true;
    }
    if resp.drag_stopped() {
        *drag_stopped = true;
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_recipe_change(
    app: &mut Application,
    previous: &SampleEditRecipe,
    next: SampleEditRecipe,
    state: &mut SampleEditorUiState,
    immediate_commit: bool,
    live_change: bool,
    drag_started: bool,
    drag_stopped: bool,
) {
    if drag_started && state.undo_drag_snapshot.is_none() {
        state.undo_drag_snapshot = Some(previous.clone());
    }
    if immediate_commit {
        app.sample_editor_set_recipe(next, true);
    } else if live_change {
        // Drag updates coalesce via `undo_drag_snapshot`; direct keyboard edits or click-jumps record immediately.
        let record_undo = state.undo_drag_snapshot.is_none();
        app.sample_editor_set_recipe(next, record_undo);
    }
    if drag_stopped && let Some(prev) = state.undo_drag_snapshot.take() {
        app.sample_editor_push_undo_checkpoint(prev);
    }
}

//! Dedicated Fades & Trim tab (Trim & Cleanup + Fade-In/Fade-Out curves) plus shared recipe-change helpers.

use crate::sample_editor::SampleEditorUiState;
use dawsu_application::Application;
use dawsu_application::sample_editor::{FadeCurve, SampleEditRecipe, SampleEditorSnapshot};
use eframe::egui::{self, RichText};

/// Shown next to "Remove leading silence" when the trim removed nothing.
pub(crate) const NOTHING_TO_TRIM: &str = "Nothing to trim: the sound starts at once";

/// The shape of a fade. True when it changed.
fn pick_curve(ui: &mut egui::Ui, curve: &mut FadeCurve) -> bool {
    crate::controls::pick_value(ui, crate::controls::Pick::SMALL, curve, &FadeCurve::ALL.map(|c| (c, c.label(), "")))
}

pub fn show(ui: &mut egui::Ui, app: &mut Application, snap: &SampleEditorSnapshot, state: &mut SampleEditorUiState) {
    let p = crate::theme::palette();
    let dur_ms = snap.source_duration_ms.max(1.0) as f32;
    let mut recipe = snap.recipe.clone();
    let mut immediate_commit = false;
    let mut live_change = false;
    let mut drag_started = false;
    let mut drag_stopped = false;

    const FADES_GROUP_MIN_H: f32 = 152.0;
    ui.columns(2, |cols| {
        // Column 1: Trim & Cleanup
        cols[0].group(|ui| {
            ui.set_min_height(FADES_GROUP_MIN_H);
            ui.label(RichText::new("Trim & Cleanup").strong().color(p.text));
            ui.add_space(4.0);
            let max_start = (recipe.trim_end_ms.unwrap_or(dur_ms) - 1.0).max(0.0);
            let start_resp = crate::controls::slider(ui, &mut recipe.trim_start_ms, 0.0..=max_start, |s| s.text("Start").suffix(" ms").fixed_decimals(1));
            track_drag(&start_resp, &mut live_change, &mut drag_started, &mut drag_stopped);

            let mut end_val = recipe.trim_end_ms.unwrap_or(dur_ms);
            let min_end = (recipe.trim_start_ms + 1.0).min(dur_ms);
            let end_resp = crate::controls::slider(ui, &mut end_val, min_end..=dur_ms, |s| s.text("End").suffix(" ms").fixed_decimals(1));
            if end_resp.changed() {
                recipe.trim_end_ms = if (dur_ms - end_val).abs() < 0.5 { None } else { Some(end_val) };
            }
            track_drag(&end_resp, &mut live_change, &mut drag_started, &mut drag_stopped);

            ui.horizontal_wrapped(|ui| {
                if crate::chrome::switch_row(ui, &mut recipe.remove_leading_silence, "Remove leading silence (-60 dB)", true).changed() {
                    immediate_commit = true;
                }
                if snap.leading_silence_trims_nothing && recipe.remove_leading_silence {
                    ui.label(RichText::new(NOTHING_TO_TRIM).size(11.0).color(p.muted));
                }
            });
            if crate::chrome::switch_row(ui, &mut recipe.zero_cross_snap, "Zero-crossing snap (±5 ms)", true).changed() {
                immediate_commit = true;
            }
            ui.horizontal(|ui| {
                if crate::chrome::switch_row(ui, &mut recipe.reverse, "Reverse", true).changed() {
                    immediate_commit = true;
                }
                if crate::chrome::switch_row(ui, &mut recipe.dc_remove, "Remove DC offset", true).changed() {
                    immediate_commit = true;
                }
            });
        });

        // Column 2: Fades
        cols[1].group(|ui| {
            ui.set_min_height(FADES_GROUP_MIN_H);
            ui.label(RichText::new("Fades").strong().color(p.text));
            ui.add_space(4.0);
            let max_fade = dur_ms.clamp(10.0, 2_000.0);
            let fi_resp = crate::controls::slider(ui, &mut recipe.fade_in_ms, 0.0..=max_fade, |s| s.text("Fade in").suffix(" ms").fixed_decimals(1));
            track_drag(&fi_resp, &mut live_change, &mut drag_started, &mut drag_stopped);
            ui.horizontal(|ui| {
                ui.set_min_height(crate::controls::Pick::SMALL.outer_height());
                ui.label(RichText::new("In curve").size(11.0).color(p.muted));
                immediate_commit |= pick_curve(ui, &mut recipe.fade_in_curve);
            });

            ui.add_space(8.0);
            let fo_resp = crate::controls::slider(ui, &mut recipe.fade_out_ms, 0.0..=max_fade, |s| s.text("Fade out").suffix(" ms").fixed_decimals(1));
            track_drag(&fo_resp, &mut live_change, &mut drag_started, &mut drag_stopped);
            ui.horizontal(|ui| {
                ui.set_min_height(crate::controls::Pick::SMALL.outer_height());
                ui.label(RichText::new("Out curve").size(11.0).color(p.muted));
                immediate_commit |= pick_curve(ui, &mut recipe.fade_out_curve);
            });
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

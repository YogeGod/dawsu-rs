//! Phase D3 UI controls for two-sample layering (Layer A + Layer B).

use crate::inspector_chrome::compact_toggle_chip;
use crate::sample_editor::SampleEditorUiState;
use crate::sample_editor::fades_trim::{apply_recipe_change, track_drag};
use dawsu_application::Application;
use dawsu_application::sample_editor::SampleEditorSnapshot;
use eframe::egui::{self, RichText};

/// A layer's M (blue) and S (yellow), as on every lane and track. True when a click changed one.
fn mute_solo(ui: &mut egui::Ui, enabled: bool, layer: &str, mute: &mut bool, solo: &mut bool) -> bool {
    let p = crate::theme::palette();
    let mut changed = false;
    for (on, fill, text, verb) in [(mute, p.accent, "M", "Mute"), (solo, p.warning, "S", "Solo")] {
        let tip = format!("{verb} {layer}");
        if compact_toggle_chip(ui, enabled, *on, fill, text, egui::vec2(24.0, 24.0), &tip, &tip).clicked() {
            *on = !*on;
            changed = true;
        }
    }
    changed
}

pub fn show(ui: &mut egui::Ui, app: &mut Application, snap: &SampleEditorSnapshot, state: &mut SampleEditorUiState) {
    let p = crate::theme::palette();
    let mut recipe = snap.recipe.clone();
    let mut immediate_commit = false;
    let mut live_change = false;
    let mut drag_started = false;
    let mut drag_stopped = false;

    ui.group(|ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Layer B Source").strong().color(p.text));
            if let Some(name) = &snap.layer_b_label {
                ui.add(egui::Label::new(RichText::new(name).color(p.accent_text())).truncate()).on_hover_text(name);
            } else {
                ui.label(RichText::new("None loaded").color(p.muted));
            }
        });
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if !snap.available_lanes.is_empty() {
                crate::controls::combo("sample-editor-layer-b-lane").width(148.0).selected_text("From map lane…").show_ui(ui, |ui| {
                    for (row, label) in &snap.available_lanes {
                        if ui.selectable_label(false, label).clicked()
                            && let Err(err) = app.sample_editor_load_layer_b_lane(*row)
                        {
                            app.set_error(Some(err));
                        }
                    }
                });
            }
            if ui.button("Load audio file…").on_hover_text("Load a WAV, OGG, or MP3 file as Layer B").clicked()
                && let Some(path) = rfd::FileDialog::new().add_filter("Audio", &["wav", "ogg", "mp3"]).pick_file()
                && let Err(err) = app.sample_editor_load_layer_b_file(&path)
            {
                app.set_error(Some(err));
            }
            if crate::controls::add_enabled(ui, snap.layer_b_label.is_some(), egui::Button::new("Clear Layer B")).clicked() {
                app.sample_editor_clear_layer_b();
            }
        });

        ui.add_space(6.0);
        let has_b = snap.layer_b_label.is_some();
        ui.columns(2, |cols| {
            cols[0].vertical(|ui| {
                crate::controls::enabled_ui(ui, has_b, |ui| {
                    let gain_resp =
                        crate::controls::slider(ui, &mut recipe.layer_b.gain_db, -24.0..=12.0, |s| s.text("Layer B Gain").suffix(" dB").fixed_decimals(1));
                    track_drag(&gain_resp, &mut live_change, &mut drag_started, &mut drag_stopped);

                    let off_resp =
                        crate::controls::slider(ui, &mut recipe.layer_b.offset_ms, -100.0..=100.0, |s| s.text("Timing Offset").suffix(" ms").fixed_decimals(1));
                    track_drag(&off_resp, &mut live_change, &mut drag_started, &mut drag_stopped);
                });

                if crate::chrome::switch_row(ui, &mut recipe.layer_b.invert_polarity, "Invert Layer B polarity (Ø)", has_b).changed() {
                    immediate_commit = true;
                }
            });

            cols[1].vertical(|ui| {
                ui.label(RichText::new("Layer Monitoring").strong().color(p.text));
                ui.horizontal(|ui| {
                    ui.label("Layer A:");
                    let layer = &mut recipe.layer_b;
                    immediate_commit |= mute_solo(ui, true, "Layer A", &mut layer.layer_a_mute, &mut layer.layer_a_solo);
                });
                ui.horizontal(|ui| {
                    ui.label("Layer B:");
                    immediate_commit |= mute_solo(ui, has_b, "Layer B", &mut recipe.layer_b.mute, &mut recipe.layer_b.solo);
                });
            });
        });
    });

    apply_recipe_change(app, &snap.recipe, recipe, state, immediate_commit, live_change, drag_started, drag_stopped);
}

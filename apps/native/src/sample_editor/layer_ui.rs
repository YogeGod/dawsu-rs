//! Phase D3 UI controls for two-sample layering (Layer A + Layer B).

use crate::sample_editor::SampleEditorUiState;
use crate::sample_editor::fades_trim::{apply_recipe_change, track_drag};
use dawsu_application::Application;
use dawsu_application::sample_editor::SampleEditorSnapshot;
use eframe::egui::{self, RichText};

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
                ui.label(RichText::new(name).color(p.accent));
            } else {
                ui.label(RichText::new("None loaded").color(p.muted));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_enabled(snap.layer_b_label.is_some(), egui::Button::new("Clear Layer B")).clicked() {
                    app.sample_editor_clear_layer_b();
                }
                if ui.button("Load audio file…").on_hover_text("Load a WAV, OGG, or MP3 file as Layer B").clicked()
                    && let Some(path) = rfd::FileDialog::new().add_filter("Audio", &["wav", "ogg", "mp3"]).pick_file()
                    && let Err(err) = app.sample_editor_load_layer_b_file(&path)
                {
                    app.set_error(Some(err));
                }
                if !snap.available_lanes.is_empty() {
                    egui::ComboBox::from_id_salt("sample-editor-layer-b-lane").selected_text("From map lane…").show_ui(ui, |ui| {
                        for (row, label) in &snap.available_lanes {
                            if ui.selectable_label(false, label).clicked()
                                && let Err(err) = app.sample_editor_load_layer_b_lane(*row)
                            {
                                app.set_error(Some(err));
                            }
                        }
                    });
                }
            });
        });

        ui.add_space(6.0);
        let has_b = snap.layer_b_label.is_some();
        ui.columns(2, |cols| {
            cols[0].vertical(|ui| {
                let gain_resp =
                    ui.add_enabled(has_b, egui::Slider::new(&mut recipe.layer_b.gain_db, -24.0..=12.0).text("Layer B Gain").suffix(" dB").fixed_decimals(1));
                track_drag(&gain_resp, &mut live_change, &mut drag_started, &mut drag_stopped);

                let off_resp = ui
                    .add_enabled(has_b, egui::Slider::new(&mut recipe.layer_b.offset_ms, -100.0..=100.0).text("Timing Offset").suffix(" ms").fixed_decimals(1));
                track_drag(&off_resp, &mut live_change, &mut drag_started, &mut drag_stopped);

                if ui.add_enabled(has_b, egui::Checkbox::new(&mut recipe.layer_b.invert_polarity, "Invert Layer B polarity (Ø)")).changed() {
                    immediate_commit = true;
                }
            });

            cols[1].vertical(|ui| {
                ui.label(RichText::new("Layer Monitoring").strong().color(p.text));
                ui.horizontal(|ui| {
                    ui.label("Layer A:");
                    if ui.toggle_value(&mut recipe.layer_b.layer_a_mute, "Mute").changed() {
                        immediate_commit = true;
                    }
                    if ui.toggle_value(&mut recipe.layer_b.layer_a_solo, "Solo").changed() {
                        immediate_commit = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Layer B:");
                    if ui.add_enabled(has_b, egui::Button::selectable(recipe.layer_b.mute, "Mute")).clicked() {
                        recipe.layer_b.mute = !recipe.layer_b.mute;
                        immediate_commit = true;
                    }
                    if ui.add_enabled(has_b, egui::Button::selectable(recipe.layer_b.solo, "Solo")).clicked() {
                        recipe.layer_b.solo = !recipe.layer_b.solo;
                        immediate_commit = true;
                    }
                });
            });
        });
    });

    apply_recipe_change(app, &snap.recipe, recipe, state, immediate_commit, live_change, drag_started, drag_stopped);
}

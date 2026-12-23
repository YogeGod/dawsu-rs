//! Left VST3 FX Inserts rack for the Sample Editor (Cubase-style vertical insert slots).

use dawsu_application::Application;
use dawsu_application::sample_editor::{MAX_SAMPLE_EDITOR_VST3, SampleEditorSnapshot};
use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke, vec2};

const INSERTS_WIDTH: f32 = 212.0;

pub fn show(ui: &mut egui::Ui, app: &mut Application, snap: &SampleEditorSnapshot) {
    let p = crate::theme::palette();
    ui.vertical(|ui| {
        ui.set_width(INSERTS_WIDTH);

        // Header bar
        ui.horizontal(|ui| {
            let title = ui.label(RichText::new("Inserts (VST3)").strong().size(12.0).color(p.text));
            if snap.shared_with_mixer {
                title.on_hover_text("The same effects as on this lane in the Mixer. Bounce & Replace lane writes the ones that are on into the sound.");
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let can_refresh = !snap.vst3_slots.is_empty() && !snap.rendering && !snap.bouncing;
                if crate::controls::add_enabled(ui, can_refresh, egui::Button::new("↻").small())
                    .on_hover_text("Re-render sample through current VST3 plugin settings")
                    .clicked()
                {
                    app.sample_editor_refresh_vst3();
                }
            });
        });
        ui.add_space(4.0);

        // Active VST3 insert slots (single unified rack container, no duplicate empty notices)
        egui::ScrollArea::vertical().id_salt("se-vst3-inserts").max_height(212.0).auto_shrink([false, true]).show(ui, |ui| {
            if !snap.vst3_sidecar_available && snap.vst3_slots.is_empty() && !snap.vst3_loading {
                egui::Frame::new()
                    .fill(p.chrome)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(CornerRadius::same(crate::theme::RADIUS_SMALL))
                    .inner_margin(egui::Margin::symmetric(8, 8))
                    .show(ui, |ui| {
                        ui.set_width(INSERTS_WIDTH - 16.0);
                        ui.label(RichText::new("VST3 host unavailable.\nChannel Strip and EQ work offline.").size(10.5).color(p.muted));
                    });
            } else {
                if !snap.vst3_sidecar_available {
                    egui::Frame::new()
                        .fill(p.chrome)
                        .stroke(Stroke::new(1.0, p.border))
                        .corner_radius(CornerRadius::same(crate::theme::RADIUS_SMALL))
                        .inner_margin(egui::Margin::same(6))
                        .show(ui, |ui| {
                            ui.set_width(INSERTS_WIDTH - 16.0);
                            ui.label(RichText::new("VST3 host unavailable. Built-in Channel Strip & EQ still work.").size(10.5).color(p.muted));
                        });
                    ui.add_space(4.0);
                }
                if snap.vst3_slots.is_empty() && !snap.vst3_loading {
                    egui::Frame::new()
                        .fill(p.chrome)
                        .stroke(Stroke::new(1.0, p.border))
                        .corner_radius(CornerRadius::same(crate::theme::RADIUS_SMALL))
                        .inner_margin(egui::Margin::symmetric(8, 8))
                        .show(ui, |ui| {
                            ui.set_width(INSERTS_WIDTH - 16.0);
                            let hint = if snap.shared_with_mixer {
                                "No effects on this lane.\nThe Mixer shows the ones you add here."
                            } else {
                                "No VST3 FX loaded.\nAdd effects to bake into the bounced sample."
                            };
                            ui.label(RichText::new(hint).size(10.5).color(p.muted));
                        });
                }
            }

            let count = snap.vst3_slots.len();
            for (idx, slot) in snap.vst3_slots.iter().enumerate() {
                let id = slot.slot_id.clone();
                let accent = if slot.bypassed { p.border } else { Color32::from_rgb(50, 145, 195) };
                egui::Frame::new()
                    .fill(if slot.bypassed { p.chrome } else { Color32::from_rgb(27, 36, 44) })
                    .stroke(Stroke::new(1.0, accent))
                    .corner_radius(CornerRadius::same(crate::theme::RADIUS_SMALL))
                    .inner_margin(egui::Margin::symmetric(6, 4))
                    .show(ui, |ui| {
                        ui.set_width(INSERTS_WIDTH - 16.0);
                        ui.horizontal(|ui| {
                            let on = !slot.bypassed;
                            if ui
                                .add(crate::controls::toggle(on, if on { "●" } else { "○" }).small())
                                .on_hover_text(if on { "Bypass plugin" } else { "Enable plugin" })
                                .clicked()
                            {
                                app.sample_editor_set_vst3_bypass(&id, !slot.bypassed);
                            }
                            if ui
                                .add(crate::controls::toggle(slot.editor_open, "e").small())
                                .on_hover_text(if slot.editor_open { "Close plugin window" } else { "Open plugin window" })
                                .clicked()
                                && let Err(err) = app.sample_editor_toggle_vst3_editor(&id)
                            {
                                app.set_error(Some(err));
                            }
                            ui.add(egui::Label::new(RichText::new(&slot.name).size(11.0).color(if on { p.text } else { p.muted })).truncate())
                                .on_hover_text(&slot.plugin_path);
                        });
                        ui.horizontal(|ui| {
                            // One change and one undo step per drag, as in the Mixer.
                            let held = egui::Id::unique(("se-vst3-mix", &id));
                            let mut pct = ui.data(|d| d.get_temp(held)).unwrap_or((slot.wet_dry * 100.0).round());
                            let drag = ui.add(egui::DragValue::new(&mut pct).range(0.0..=100.0).speed(1.0).suffix("%").fixed_decimals(0));
                            if drag.dragged() {
                                ui.data_mut(|d| d.insert_temp(held, pct));
                            } else {
                                ui.data_mut(|d| d.remove::<f32>(held));
                                if drag.drag_stopped() || drag.changed() {
                                    app.sample_editor_set_vst3_wet_dry(&id, pct / 100.0);
                                }
                            }
                            if slot.latency_samples > 0 {
                                ui.label(RichText::new(format!("{} smp", slot.latency_samples)).size(9.5).color(p.muted))
                                    .on_hover_text(format!("Latency: {} samples", slot.latency_samples));
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.add(egui::Button::new(RichText::new("×").color(p.error)).small()).on_hover_text("Remove plugin").clicked() {
                                    app.sample_editor_remove_vst3(&id);
                                }
                                if crate::controls::add_enabled(ui, idx + 1 < count, egui::Button::new("↓").small()).on_hover_text("Move down").clicked() {
                                    app.sample_editor_move_vst3(&id, idx + 1);
                                }
                                if crate::controls::add_enabled(ui, idx > 0, egui::Button::new("↑").small()).on_hover_text("Move up").clicked() {
                                    app.sample_editor_move_vst3(&id, idx - 1);
                                }
                            });
                        });
                        if let Some(err) = &slot.error {
                            ui.label(RichText::new(err).size(9.5).color(p.error));
                        }
                    });
                ui.add_space(3.0);
            }

            if snap.vst3_loading {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new("Loading VST3…").size(10.5).color(p.muted));
                });
            }
        });

        ui.add_space(4.0);

        // "+ Add VST3 FX" picker
        let can_add = snap.vst3_sidecar_available && !snap.vst3_loading && snap.vst3_slots.len() < MAX_SAMPLE_EDITOR_VST3;
        if snap.available_effects.is_empty() {
            crate::controls::add_enabled(ui, false, egui::Button::new("+ Add VST3 FX").min_size(vec2(INSERTS_WIDTH, 24.0)))
                .on_disabled_hover_text("Scan VST3 folders in Preferences to list effects.");
        } else {
            crate::controls::enabled_ui(ui, can_add, |ui| {
                let btn = ui.add(egui::Button::new("+ Add VST3 FX").min_size(vec2(INSERTS_WIDTH, 24.0)));
                egui::Popup::menu(&btn).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                    crate::theme::menu(ui);
                    ui.set_min_width(240.0);
                    let query = crate::list_filter::bar(ui, "se-vst3-fx-filter", "Filter VST3 effects…");
                    let effect_label = |e: &dawsu_application::AvailableEffectView| {
                        if e.vendor.is_empty() { e.name.clone() } else { format!("{} — {}", e.name, e.vendor) }
                    };
                    let matches = crate::list_filter::filter_indices(&snap.available_effects, &query, effect_label);
                    egui::ScrollArea::vertical().id_salt("se-vst3-fx-list").max_height(260.0).show(ui, |ui| {
                        if matches.is_empty() {
                            crate::list_filter::empty_notice(ui, &query);
                        }
                        for idx in matches {
                            let eff = &snap.available_effects[idx];
                            if ui.button(effect_label(eff)).clicked() {
                                if let Err(err) = app.sample_editor_add_vst3(eff.path.to_string_lossy().into_owned(), eff.uid.clone(), Some(eff.name.clone())) {
                                    app.set_error(Some(err));
                                }
                                ui.close();
                            }
                        }
                    });
                });
            });
        }
    });
}

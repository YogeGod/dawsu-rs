//! Interactive "Rebuild from instrument" checklist modal for `dawsu-native`.
//!
//! Lets the user inspect the live-detected (or fallback preset) kit pieces and MIDI notes,
//! toggle whole kit pieces or individual articulations, filter chokes / misc. snare hits,
//! edit the preset name, and choose whether to save/upsert into `DrumMapLibrary`.

use crate::drums::format_midi_note_label;
use dawsu_application::{
    Application,
    drum_view::{DrumView, RebuildKitPreview, RebuildKitSource},
};
use eframe::egui::{self, CornerRadius, RichText, Stroke};
use std::collections::HashSet;

#[derive(Default)]
pub struct RebuildDialogState {
    active: Option<ActiveRebuildDialog>,
}

struct ActiveRebuildDialog {
    preview: RebuildKitPreview,
    preset_name: String,
    save_to_library: bool,
    expanded_groups: HashSet<usize>,
}

impl RebuildDialogState {
    pub fn is_open(&self) -> bool {
        self.active.is_some()
    }

    pub fn close(&mut self) {
        self.active = None;
    }

    /// Queries live VST3 note names / Cradle state (or preset fallback) and opens the checklist modal.
    pub fn open(&mut self, app: &mut Application, drums: &mut DrumView) {
        let Some(map) = app.document().map(|d| d.path.clone()) else {
            return;
        };
        let plugin_name = app.drum_vst().map(|v| v.plugin_name.clone());
        match drums.preview_rebuild_from_instrument(app, &map, plugin_name.as_deref(), true) {
            Ok(preview) => {
                let preset_name = preview.suggested_preset_name.clone();
                self.active = Some(ActiveRebuildDialog { preview, preset_name, save_to_library: false, expanded_groups: HashSet::new() });
            }
            Err(error) => app.set_error(Some(format!("Rebuild Drum Map: {error}"))),
        }
    }
}

/// Renders the Rebuild Checklist Modal on top of any other drum modals when open.
pub fn show(ctx: &egui::Context, app: &mut Application, drums: &mut DrumView, state: &mut RebuildDialogState) {
    let Some(mut dialog) = state.active.take() else {
        return;
    };
    let mut open = true;
    let mut commit = false;

    let screen = ctx.content_rect();
    let width = 560.0f32.min((screen.width() - 32.0).max(360.0));
    let max_height = 700.0f32.min((screen.height() - 36.0).max(360.0));
    let scroll_h = (max_height - 255.0).clamp(180.0, 440.0);

    let mut spec = crate::chrome::ModalSpec::new("drum-rebuild-dialog", "Rebuild from Instrument", width);
    spec.max_height = max_height;

    crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
        m.body(|ui| {
            let p = crate::theme::palette();

            // Detected source banner.
            let (source_text, source_color) = match dialog.preview.source {
                RebuildKitSource::PluginNotes => (format!("Detected live from {} (VST3 note names)", dialog.preview.source_label), p.accent),
                RebuildKitSource::CradleState => (format!("Detected live from {}", dialog.preview.source_label), p.accent),
                RebuildKitSource::Preset => {
                    (format!("Using {} preset fallback (instrument reported no live mappings)", dialog.preview.source_label), p.warning)
                }
            };
            ui.label(RichText::new(source_text).size(12.0).color(source_color));

            // Preset name + Save to Drum Maps presets checkbox + live upsert hint.
            ui.horizontal(|ui| {
                ui.label(RichText::new("Preset name").size(12.0).color(p.secondary));
                ui.add(egui::TextEdit::singleline(&mut dialog.preset_name).desired_width((ui.available_width() - 4.0).max(160.0)));
            });
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut dialog.save_to_library, "Save to Drum Maps presets");
                if dialog.save_to_library {
                    if let Some(existing) = drums.existing_custom_preset_name(app, &dialog.preset_name) {
                        ui.label(RichText::new(format!("Updates existing custom preset \"{existing}\" in place.")).size(11.5).color(p.warning));
                    } else if !dialog.preset_name.trim().is_empty() {
                        ui.label(RichText::new("Saves as a new custom preset in Drum Map Setup.").size(11.5).color(p.muted));
                    }
                }
            });

            ui.separator();

            // Quick selection buttons + choke / misc. snare toggles.
            ui.horizontal_wrapped(|ui| {
                if ui.button("All").clicked() {
                    dialog.preview.set_all(true);
                }
                if ui.button("None").clicked() {
                    dialog.preview.set_all(false);
                }
                if ui.button("Defaults").clicked() {
                    dialog.preview.reset_defaults();
                }
                ui.separator();
                let has_chokes = dialog.preview.has_chokes();
                let mut inc_chokes = dialog.preview.all_chokes_included();
                if ui
                    .add_enabled(has_chokes, egui::Checkbox::new(&mut inc_chokes, "Include chokes"))
                    .on_disabled_hover_text("This kit has no cymbal choke notes")
                    .changed()
                {
                    dialog.preview.set_chokes(inc_chokes);
                }
                let has_misc = dialog.preview.has_misc_snare();
                let mut inc_misc = dialog.preview.all_misc_snare_included();
                if ui
                    .add_enabled(has_misc, egui::Checkbox::new(&mut inc_misc, "Include misc. snare"))
                    .on_disabled_hover_text("This kit has no extra snare articulations")
                    .changed()
                {
                    dialog.preview.set_misc_snare(inc_misc);
                }
            });

            let selected_hits = dialog.preview.selected_count();
            let total_hits = dialog.preview.total_count();
            let selected_groups = dialog.preview.selected_group_count();
            let total_groups = dialog.preview.groups.len();
            ui.label(
                RichText::new(format!("{selected_hits} of {total_hits} hits selected across {selected_groups} of {total_groups} kit pieces"))
                    .size(11.5)
                    .color(p.muted),
            );

            // Scrollable checklist of kit-piece groups.
            egui::Frame::new()
                .fill(p.canvas)
                .stroke(Stroke::new(1.0, p.border))
                .corner_radius(CornerRadius::same(crate::theme::RADIUS_PANEL))
                .inner_margin(6)
                .show(ui, |ui| {
                    egui::ScrollArea::vertical().id_salt("drum-rebuild-checklist").max_height(scroll_h).auto_shrink([false, false]).show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 3.0;
                        for (g_idx, group) in dialog.preview.groups.iter_mut().enumerate() {
                            let total = group.items.len();
                            let selected = group.items.iter().filter(|i| i.included).count();
                            let partial = selected > 0 && selected < total;
                            let mut group_checked = selected > 0;
                            let expanded = dialog.expanded_groups.contains(&g_idx);

                            ui.horizontal(|ui| {
                                if total > 1 {
                                    let arrow = if expanded { "▾" } else { "▸" };
                                    let toggle_label = format!("{} {}", if expanded { "Collapse" } else { "Expand" }, group.name);
                                    let resp = ui.add(
                                        egui::Button::new(RichText::new(arrow).size(12.0).color(p.secondary)).frame(false).min_size(egui::vec2(20.0, 20.0)),
                                    );
                                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &toggle_label));
                                    if resp.on_hover_text(toggle_label).clicked() {
                                        if expanded {
                                            dialog.expanded_groups.remove(&g_idx);
                                        } else {
                                            dialog.expanded_groups.insert(g_idx);
                                        }
                                    }
                                } else {
                                    ui.add_space(20.0 + ui.spacing().item_spacing.x);
                                }

                                let cb = ui.add(egui::Checkbox::new(&mut group_checked, RichText::new(&group.name).strong().size(12.0)).indeterminate(partial));
                                if cb.changed() {
                                    if selected > 0 {
                                        for item in &mut group.items {
                                            item.included = false;
                                        }
                                    } else {
                                        let has_default = group.items.iter().any(|i| i.default_included);
                                        for item in &mut group.items {
                                            item.included = !has_default || item.default_included;
                                        }
                                    }
                                }

                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if total == 1 {
                                        ui.label(RichText::new(format_midi_note_label(Some(group.items[0].midi_note))).size(11.5).color(p.muted));
                                    } else {
                                        let badge_color = if selected > 0 { p.accent } else { p.muted };
                                        egui::Frame::new()
                                            .fill(p.control)
                                            .stroke(Stroke::new(1.0, p.border))
                                            .corner_radius(CornerRadius::same(crate::theme::RADIUS_SMALL))
                                            .inner_margin(egui::Margin::symmetric(6, 1))
                                            .show(ui, |ui| {
                                                ui.label(RichText::new(format!("{selected}/{total}")).size(11.0).color(badge_color));
                                            });
                                    }
                                });
                            });

                            if total > 1 && expanded {
                                for item in &mut group.items {
                                    ui.horizontal(|ui| {
                                        ui.add_space(36.0);
                                        ui.checkbox(&mut item.included, &item.display_name);
                                        if item.is_choke {
                                            ui.label(RichText::new("choke").size(10.5).color(p.muted));
                                        } else if item.is_misc_snare {
                                            ui.label(RichText::new("misc").size(10.5).color(p.muted));
                                        } else if item.is_flex {
                                            ui.label(RichText::new("flex").size(10.5).color(p.muted));
                                        }
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            ui.label(RichText::new(format_midi_note_label(Some(item.midi_note))).size(11.5).color(p.muted));
                                        });
                                    });
                                }
                            }
                        }
                    });
                });
        });

        let selected_count = dialog.preview.selected_count();
        let mut close_now = false;
        m.footer(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if crate::chrome::primary_button(ui, "Rebuild drum map", selected_count > 0).clicked() {
                    commit = true;
                    close_now = true;
                }
                if crate::chrome::secondary_button(ui, "Cancel", true).clicked() {
                    close_now = true;
                }
            });
        });
        if close_now {
            m.close();
        }
    });

    if commit {
        if let Some(map) = app.document().map(|d| d.path.clone()) {
            match drums.build_from_rebuild_selection(app, &map, &dialog.preview, &dialog.preset_name, dialog.save_to_library, Some(true)) {
                Ok(summary) => {
                    crate::toasts::show(crate::toasts::Input {
                        tone: "success",
                        title: format!("Rebuilt {} drum map", summary.kit_name),
                        body: format!("{} kit pieces mapped to MIDI.", summary.row_count),
                        ..Default::default()
                    });
                }
                Err(error) => app.set_error(Some(format!("Rebuild Drum Map: {error}"))),
            }
        }
        return;
    }

    if open {
        state.active = Some(dialog);
    }
}

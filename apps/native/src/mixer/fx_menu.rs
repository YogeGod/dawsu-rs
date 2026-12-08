//! A strip's FX drop-down menu under its FX button (the Tauri `PluginWrapperBar` content): each
//! insert's power, name, latency, order, A/B bank, mix and window; Add effect from the scanned
//! effects; the FX undo and redo. It stays open while you work in it; a click outside, Escape or
//! the FX button again closes it.

use super::{Mixer, latency_label, wet_dry_percent};
use dawsu_application::{Application, MixerFxSnapshot};
use eframe::egui::{self, RichText};

/// The most inserts a strip holds.
const MAX_INSERTS: usize = 8;

/// The popup id of the FX button `button_id` (as `egui::Popup::menu` names it).
pub fn popup_id(button_id: egui::Id) -> egui::Id {
    button_id.with("popup")
}

/// Whether the FX menu of the button `button_id` is open.
pub fn is_open(ctx: &egui::Context, button_id: egui::Id) -> bool {
    egui::Popup::is_id_open(ctx, popup_id(button_id))
}

/// Shows (and toggles on a click) the FX menu of strip `key` under the FX `button`.
pub fn show(button: &egui::Response, app: &mut Application, mixer: &mut Mixer, key: &str, label: &str) {
    egui::Popup::menu(button).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_min_width(300.0);
        body(ui, app, mixer, key, label);
    });
}

fn body(ui: &mut egui::Ui, app: &mut Application, mixer: &mut Mixer, key: &str, label: &str) {
    let p = &crate::theme::palette();
    let Some(fx) = mixer.fx.clone() else { return };
    let slots = fx.strips.get(key).cloned().unwrap_or_default();
    let mut result: Option<Result<MixerFxSnapshot, String>> = None;
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("{label} FX")).size(12.0).family(crate::theme::semi_family()).color(p.text));
        let strip_latency: u32 = slots.iter().map(|s| s.latency_samples).sum();
        ui.label(
            RichText::new(format!(
                "PDC {} · Strip {}",
                latency_label(f64::from(fx.total_pdc_samples), f64::from(fx.sample_rate)),
                latency_label(f64::from(strip_latency), f64::from(fx.sample_rate))
            ))
            .size(10.5)
            .color(p.muted),
        );
    });
    if let Some(error) = &mixer.fx_error {
        ui.label(RichText::new(error).small().color(p.error));
    }
    ui.separator();
    if slots.is_empty() {
        ui.label(RichText::new("No VST3 insert effects on this strip yet.").size(11.5).color(p.muted));
    }
    for (index, slot) in slots.iter().enumerate() {
        let id = slot.slot_id.clone();
        ui.horizontal(|ui| {
            if ui
                .add(egui::Button::selectable(!slot.bypassed, if slot.bypassed { "Off" } else { "On" }).small())
                .on_hover_text(format!("Soft bypass {}", slot.name))
                .clicked()
            {
                result = Some(app.mixer_fx_set_bypass(key, &id, !slot.bypassed));
            }
            ui.label(&slot.name).on_hover_text(&slot.plugin_path);
            if !slot.available {
                ui.label(RichText::new("Offline").small().color(p.warning));
            } else if slot.latency_samples > 0 {
                ui.label(RichText::new(format!("{} smp", slot.latency_samples)).small());
            }
            if ui.add_enabled(index > 0, egui::Button::new("↑").small()).on_hover_text("Move up").clicked() {
                result = Some(app.mixer_fx_move_insert(key, &id, index - 1));
            }
            if ui.add_enabled(index + 1 < slots.len(), egui::Button::new("↓").small()).on_hover_text("Move down").clicked() {
                result = Some(app.mixer_fx_move_insert(key, &id, index + 1));
            }
            if ui.add(egui::Button::new(RichText::new("✕").color(p.error)).small()).on_hover_text(format!("Remove {}", slot.name)).clicked() {
                result = Some(app.mixer_fx_remove_insert(key, &id));
            }
        });
        ui.horizontal(|ui| {
            let b = format!("{:?}", slot.active_bank).eq_ignore_ascii_case("b");
            if ui.small_button(if b { "B" } else { "A" }).on_hover_text("Toggle the A/B bank").clicked() {
                result = Some(app.mixer_fx_switch_ab(key, &id));
            }
            if ui.small_button(if b { "B→A" } else { "A→B" }).on_hover_text("Copy the bank").clicked() {
                result = Some(app.mixer_fx_copy_ab(key, &id));
            }
            let mut mix = wet_dry_percent(f64::from(slot.wet_dry));
            let slider = ui.add(egui::Slider::new(&mut mix, 0..=100).text("Mix").suffix("%"));
            if slider.drag_stopped() || (slider.changed() && !slider.dragged()) {
                result = Some(app.mixer_fx_set_wet_dry(key, &id, mix as f32 / 100.0));
            }
            if ui.add_enabled(slot.available, egui::Button::selectable(slot.editor_open, "UI").small()).clicked() {
                result = Some(if slot.editor_open { app.mixer_fx_close_editor(key, &id) } else { app.mixer_fx_open_editor(key, &id) });
            }
            if ui.add(egui::Button::selectable(slot.pinned, "Pin").small()).clicked() {
                result = Some(app.mixer_fx_set_pinned(key, &id, !slot.pinned));
            }
        });
    }
    ui.separator();
    if fx.available_effects.is_empty() {
        ui.add_enabled(false, egui::Button::new("Add effect"));
        ui.label(RichText::new("Scan VST3 folders in Preferences to list effects.").small().weak());
    } else {
        ui.add_enabled_ui(slots.len() < MAX_INSERTS, |ui| {
            ui.menu_button("Add effect", |ui| {
                for effect in &fx.available_effects {
                    let name = if effect.vendor.is_empty() { effect.name.clone() } else { format!("{} — {}", effect.name, effect.vendor) };
                    if ui.button(name).clicked() {
                        result = Some(app.mixer_fx_add_insert(key, effect.path.to_string_lossy().into_owned(), effect.uid.clone(), Some(effect.name.clone())));
                    }
                }
            });
        });
    }
    ui.horizontal(|ui| {
        if crate::chrome::secondary_button(ui, "Undo FX", fx.can_undo).clicked() {
            result = Some(app.mixer_fx_undo());
        }
        if crate::chrome::secondary_button(ui, "Redo FX", fx.can_redo).clicked() {
            result = Some(app.mixer_fx_redo());
        }
    });
    match result {
        Some(Ok(snapshot)) => {
            mixer.fx = Some(snapshot);
            mixer.fx_error = None;
        }
        Some(Err(error)) => mixer.fx_error = Some(error),
        None => {}
    }
}

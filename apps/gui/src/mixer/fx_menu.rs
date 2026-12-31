//! A strip's FX drop-down menu under its FX button: each insert's power, name, latency, order, A/B
//! bank, mix and window; Add effect from the scanned effects; the FX undo and redo. It stays open
//! while you work in it; a click outside, Escape or the FX button again closes it.

use super::{Mixer, StripAsk, latency_label, wet_dry_percent};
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
        crate::theme::menu(ui);
        ui.set_min_width(300.0);
        body(ui, app, mixer, key, label);
    });
}

/// Runs what an insert button above the fader of strip `key` asked for.
pub(super) fn insert_ask(app: &mut Application, mixer: &mut Mixer, key: &str, ask: StripAsk) {
    let result = match ask {
        StripAsk::OpenInsert { slot_id } => app.mixer_fx_open_editor(key, &slot_id),
        StripAsk::BypassInsert { slot_id, bypassed } => app.mixer_fx_set_bypass(key, &slot_id, bypassed),
        StripAsk::CopyInsert(drag) => {
            let from = mixer.fx.as_ref().and_then(|fx| fx.strips.iter().find(|(_, slots)| slots.iter().any(|s| s.slot_id == drag.slot_id)));
            let Some(from) = from.map(|(strip, _)| strip.clone()) else { return };
            app.mixer_fx_copy_insert(&from, &drag.slot_id, key)
        }
        _ => return,
    };
    match result {
        Ok(snapshot) => {
            mixer.fx = Some(snapshot);
            mixer.fx_error = None;
        }
        Err(error) => app.set_error(Some(error)),
    }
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
    // A full strip (8 inserts) scrolls inside the menu rather than off the screen.
    let slots_h = (ui.ctx().content_rect().height() * 0.5).max(120.0);
    egui::ScrollArea::vertical().id_salt(("fx-slots", key)).max_height(slots_h).show(ui, |ui| slot_rows(ui, app, key, &slots, &mut result));
    ui.separator();
    if fx.available_effects.is_empty() {
        crate::controls::add_enabled(ui, false, egui::Button::new("Add effect"));
        ui.label(RichText::new("Scan VST3 folders in Preferences to list effects.").small().weak());
        crate::menus::free_plugins::button(ui);
    } else {
        crate::controls::enabled_ui(ui, slots.len() < MAX_INSERTS, |ui| {
            crate::controls::submenu_button(ui, "Add effect").config(crate::list_filter::stay_open_menu_config()).ui(ui, |ui| {
                let query = crate::list_filter::bar(ui, ("fx-effects-filter", key), "Type to filter effects…");
                let effect_label = |e: &dawsu_application::AvailableEffectView| {
                    if e.vendor.is_empty() { e.name.clone() } else { format!("{} — {}", e.name, e.vendor) }
                };
                let matches = crate::list_filter::filter_indices(&fx.available_effects, &query, effect_label);
                egui::ScrollArea::vertical().id_salt(("fx-effects", key)).max_height(slots_h).show(ui, |ui| {
                    if matches.is_empty() {
                        crate::list_filter::empty_notice(ui, &query);
                    }
                    for idx in matches {
                        let effect = &fx.available_effects[idx];
                        let name = effect_label(effect);
                        if ui.button(name).clicked() {
                            result =
                                Some(app.mixer_fx_add_insert(key, effect.path.to_string_lossy().into_owned(), effect.uid.clone(), Some(effect.name.clone())));
                            ui.close();
                        }
                    }
                });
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

/// Each insert's two rows: power, name, latency, order, remove; A/B bank, mix, window, pin.
fn slot_rows(
    ui: &mut egui::Ui,
    app: &mut Application,
    key: &str,
    slots: &[dawsu_application::FxSlotView],
    result: &mut Option<Result<MixerFxSnapshot, String>>,
) {
    use crate::controls::toggle;
    let p = &crate::theme::palette();
    // These are buttons, not rows of the menu: they keep the box a menu takes away.
    ui.visuals_mut().widgets.inactive = ui.ctx().global_style().visuals.widgets.inactive;
    for (index, slot) in slots.iter().enumerate() {
        let id = slot.slot_id.clone();
        ui.horizontal(|ui| {
            if ui.add(toggle(!slot.bypassed, if slot.bypassed { "Off" } else { "On" }).small()).on_hover_text(format!("Soft bypass {}", slot.name)).clicked() {
                *result = Some(app.mixer_fx_set_bypass(key, &id, !slot.bypassed));
            }
            ui.label(&slot.name).on_hover_text(&slot.plugin_path);
            if !slot.available {
                ui.label(RichText::new("Offline").small().color(p.warning));
            } else if slot.latency_samples > 0 {
                ui.label(RichText::new(format!("{} smp", slot.latency_samples)).small());
            }
            if crate::controls::add_enabled(ui, index > 0, egui::Button::new("↑").small()).on_hover_text("Move up").clicked() {
                *result = Some(app.mixer_fx_move_insert(key, &id, index - 1));
            }
            if crate::controls::add_enabled(ui, index + 1 < slots.len(), egui::Button::new("↓").small()).on_hover_text("Move down").clicked() {
                *result = Some(app.mixer_fx_move_insert(key, &id, index + 1));
            }
            if ui.add(egui::Button::new(RichText::new("×").color(p.error)).small()).on_hover_text(format!("Remove {}", slot.name)).clicked() {
                *result = Some(app.mixer_fx_remove_insert(key, &id));
            }
        });
        ui.horizontal(|ui| {
            let b = format!("{:?}", slot.active_bank).eq_ignore_ascii_case("b");
            if ui.small_button(if b { "B" } else { "A" }).on_hover_text("Toggle the A/B bank").clicked() {
                *result = Some(app.mixer_fx_switch_ab(key, &id));
            }
            if ui.small_button(if b { "B→A" } else { "A→B" }).on_hover_text("Copy the bank").clicked() {
                *result = Some(app.mixer_fx_copy_ab(key, &id));
            }
            let mut mix = wet_dry_percent(f64::from(slot.wet_dry));
            let slider = crate::controls::slider(ui, &mut mix, 0..=100, |s| s.text("Mix").suffix("%"));
            if slider.drag_stopped() || (slider.changed() && !slider.dragged()) {
                *result = Some(app.mixer_fx_set_wet_dry(key, &id, mix as f32 / 100.0));
            }
            if crate::controls::add_enabled(ui, slot.available, toggle(slot.editor_open, "UI").small()).clicked() {
                *result = Some(if slot.editor_open { app.mixer_fx_close_editor(key, &id) } else { app.mixer_fx_open_editor(key, &id) });
            }
            if ui.add(toggle(slot.pinned, "Pin").small()).clicked() {
                *result = Some(app.mixer_fx_set_pinned(key, &id, !slot.pinned));
            }
        });
    }
}

#[cfg(test)]
#[path = "../../../../tests/apps/gui/unit/mixer/fx_menu.rs"]
pub(super) mod tests;

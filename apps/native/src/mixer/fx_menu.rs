//! A strip's FX drop-down menu under its FX button (the Tauri `PluginWrapperBar` content): each
//! insert's power, name, latency, order, A/B bank, mix and window; Add effect from the scanned
//! effects; the FX undo and redo. It stays open while you work in it; a click outside, Escape or
//! the FX button again closes it.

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
mod tests {
    use super::*;
    use dawsu_application::{AbBank, AvailableEffectView, FxSlotView};
    use egui_kittest::kittest::Queryable;

    fn slot(i: usize) -> FxSlotView {
        FxSlotView {
            slot_id: format!("slot-{i}"),
            plugin_path: format!("C:/VST3/Fx{i}.vst3"),
            plugin_uid: None,
            name: format!("Effect {i}"),
            bypassed: i % 2 == 1,
            wet_dry: 0.5,
            active_bank: AbBank::A,
            has_state_a: false,
            has_state_b: false,
            pinned: false,
            editor_open: false,
            alive: true,
            available: true,
            latency_samples: 0,
            late_blocks: 0,
            unavailable_reason: None,
        }
    }

    fn menu_harness(slots: usize, scratch: &dawsu_test_support::Scratch) -> egui_kittest::Harness<'static, (Application, Mixer)> {
        let app = Application::headless_with_projects(scratch.path("data"));
        let mut snapshot = app.mixer_fx_snapshot();
        snapshot.strips.insert("song".into(), (0..slots).map(slot).collect());
        snapshot.available_effects = (0..60)
            .map(|i| AvailableEffectView {
                name: format!("Plugin {i}"),
                vendor: "Vendor".into(),
                uid: None,
                path: format!("C:/VST3/P{i}.vst3").into(),
                category: "Fx".into(),
            })
            .collect();
        let mixer = Mixer { fx: Some(snapshot), ..Mixer::default() };
        let mut harness = egui_kittest::Harness::builder().with_size(egui::vec2(800.0, 600.0)).with_step_dt(1.0 / 60.0).allow_missing_glyphs().build_ui_state(
            |ui, (app, mixer): &mut (Application, Mixer)| {
                crate::theme::apply(ui.ctx());
                let button = ui.button("FX inserts for Song");
                show(&button, app, mixer, "song", "Song");
            },
            (app, mixer),
        );
        harness.run();
        harness.get_by_label("FX inserts for Song").click();
        harness.run();
        harness
    }

    /// A full strip (8 inserts): every insert action is in the menu, and the menu stays on the
    /// screen (the inserts scroll).
    #[test]
    fn a_full_strip_keeps_every_fx_action_in_a_menu_on_screen() {
        let scratch = dawsu_test_support::Scratch::new("fx-menu-full");
        let harness = menu_harness(MAX_INSERTS, &scratch);
        let screen = harness.ctx.content_rect().expand(1.0);
        for label in ["Song FX", "On", "Off", "↑", "↓", "×", "A", "A→B", "UI", "Pin", "Add effect", "Undo FX", "Redo FX"] {
            let rect = harness.query_all_by_label(label).next().unwrap_or_else(|| panic!("{label} must be in the FX menu")).rect();
            assert!(screen.contains_rect(rect), "{label} ({rect:?}) must be on the screen");
        }
        assert!(harness.query_all_by_label("Effect 0").next().is_some(), "the first insert is listed");
    }

    /// Off, UI and Pin look like buttons while they are off, also in this menu.
    #[test]
    fn the_buttons_that_are_off_keep_their_border() {
        let scratch = dawsu_test_support::Scratch::new("fx-menu-off");
        let harness = menu_harness(2, &scratch);
        for name in ["Off", "UI", "Pin"] {
            let at = harness.query_all_by_label(name).next().unwrap().rect();
            let border = harness.output().shapes.iter().any(|clipped| match &clipped.shape {
                egui::Shape::Rect(r) => {
                    at.expand(1.5).contains_rect(r.rect) && r.rect.expand(1.5).contains_rect(at) && r.stroke.width > 0.0 && r.stroke.color.a() > 0
                }
                _ => false,
            });
            assert!(border, "{name} has a border");
        }
    }

    /// Add effect lists every scanned effect in a list that scrolls on the screen.
    #[test]
    fn add_effect_lists_the_scanned_effects_on_screen() {
        let scratch = dawsu_test_support::Scratch::new("fx-menu-add");
        let mut harness = menu_harness(1, &scratch);
        harness.get_by_label("Add effect").click();
        harness.run();
        let screen = harness.ctx.content_rect().expand(1.0);
        let first = harness.get_by_label("Plugin 0 — Vendor").rect();
        assert!(screen.contains_rect(first), "the first effect ({first:?}) must be on the screen");
        let second = harness.get_by_label("Plugin 1 — Vendor").rect();
        assert!(screen.contains_rect(second), "the effect list ({second:?}) must open on the screen");
    }
}

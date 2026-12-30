//! The toolbar's `…` menu (R-TOOLBAR-COLLAPSE): the groups a narrow window moved out of the row,
//! full size.

use super::{MORE_TOOLBAR, Overflow, RibbonCtx, default_hitsound_mode_well, keysounds_toggles_well};
use crate::{color_popover, drums, tools};
use eframe::egui;

/// The `…` button at the end of the toolbar: the groups the narrow window moved out, full size.
pub(super) fn overflow_menu(ui: &mut egui::Ui, ctx: &mut RibbonCtx<'_>, more: Overflow) {
    let stay = egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    let (button, shown) = egui::containers::menu::MenuButton::new("…").config(stay).ui(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        let open = ctx.app.document().is_some();
        if more.drum_instrument {
            ui.horizontal(|ui| drums::drum_instrument_well(ui, ctx.app, ctx.drums, ctx.drum_view, ctx.drum_ui, *ctx.keys_mode));
        }
        if more.default_mode {
            ui.horizontal(|ui| default_hitsound_mode_well(ui, ctx.app, false));
        }
        if more.event_color {
            ui.horizontal(|ui| color_popover::toolbar_event_color_well(ui, ctx.app, ctx.scene, ctx.roll, *ctx.keys_mode, ctx.color_popover, false));
        }
        if more.audition || more.object_lines {
            crate::controls::enabled_ui(ui, open, |ui| ui.horizontal(|ui| tools::audition_well(ui, ctx.app, more.audition, more.object_lines, false, false)));
        }
        if more.playhead {
            crate::controls::enabled_ui(ui, open, |ui| ui.horizontal(|ui| crate::transport::playhead_group_compact(ui, ctx.app, ctx.follow, false)));
        }
        if more.keysound_toggles {
            ui.horizontal(|ui| keysounds_toggles_well(ui, ctx.app, ctx.roll, false));
        }
        if more.compact_toggle {
            let pref_compact = ctx.app.preferences().compact_toolbar;
            if ui.add(egui::Button::selectable(pref_compact, "Compact toolbar")).on_hover_text("Show the toolbar as icons at every window width").clicked() {
                ctx.app.set_compact_toolbar(!pref_compact);
            }
        }
    });
    // The drum instrument list asked to open (PR #174) opens inside this menu; it opens first.
    if more.drum_instrument && ctx.drum_ui.force_open_picker {
        egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&button));
    } else if more.drum_instrument && shown.is_none() {
        ctx.drum_ui.menu_closed();
    }
    button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, MORE_TOOLBAR));
    button.on_hover_text("More toolbar controls (the window is too narrow to show them all)");
}

//! The helper's switches: a section in Preferences › General and two rows in the Help menu.
//! Both only write `Preferences.helper`; `publish_state` applies the change on the next frame
//! (it starts or stops the worker and shows or hides the mascot).

use super::{HelperPlugin, lock};
use dawsu_application::{Application, HelperPreferences};
use eframe::egui::{self, RichText};
use std::sync::Arc;

pub(crate) const SHOW_LABEL: &str = "Show the test helper";
#[cfg(feature = "test-helper")]
pub(crate) const DEVELOPER_LABEL: &str = "Developer tools";
/// The Help menu's on/off row.
pub(crate) const MENU_TOGGLE: &str = "Test helper";
/// The Help menu row that opens the helper (and turns it on when it is off).
pub(crate) const MENU_OPEN: &str = "Report a bug or share an idea…";

fn write(app: &mut Application, mut next: HelperPreferences) {
    // Any choice here answers the first-start question too.
    next.asked = true;
    app.update_preferences(|p| p.helper = next);
    app.save_preferences();
}

/// The "Test helper" section of Preferences › General.
pub(crate) fn section(ui: &mut egui::Ui, app: &mut Application) {
    let palette = crate::theme::palette();
    let mut next = app.preferences().helper;
    let before = next;
    ui.add_space(12.0);
    ui.label(RichText::new("Test helper").strong());
    crate::chrome::switch_row(ui, &mut next.enabled, SHOW_LABEL, true)
        .on_hover_text("A small helper in the corner. Report a bug or share an idea in about 30 seconds. Nothing is sent by itself.");
    ui.add(egui::Label::new(RichText::new("Off: no helper, no background work. dawsu! works the same without it.").small().color(palette.muted)).wrap());
    #[cfg(feature = "test-helper")]
    crate::chrome::switch_row(ui, &mut next.developer, DEVELOPER_LABEL, next.enabled)
        .on_hover_text("For the dawsu! developer: chat with Claude and the test checklist. Testers can leave this off.");
    if next != before {
        write(app, next);
    }
}

/// The helper's rows at the end of the Help menu. Returns true when the menu should close.
pub(crate) fn help_menu(ui: &mut egui::Ui, app: &mut Application) -> bool {
    let mut next = app.preferences().helper;
    let mut close = false;
    ui.separator();
    if ui.checkbox(&mut next.enabled, MENU_TOGGLE).on_hover_text("Show or hide the helper in the corner.").changed() {
        write(app, next);
        close = true;
    }
    if ui.button(MENU_OPEN).on_hover_text("Opens the helper. Write what happened or what you wish for, then save or copy it.").clicked() {
        if !next.enabled {
            next.enabled = true;
            write(app, next);
        }
        open_panel(ui.ctx());
        close = true;
    }
    close
}

/// Opens the helper's panel (on the next frame when the helper was just turned on).
pub(crate) fn open_panel(ctx: &egui::Context) {
    let Some(plugin) = ctx.plugin_opt::<HelperPlugin>() else {
        return;
    };
    let shared = Arc::clone(&plugin.lock().shared);
    lock(&shared).panel.open = true;
}

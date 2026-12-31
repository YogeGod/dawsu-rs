//! Shared controls and the desktop toolbar icon toggle.

use crate::theme::{self, palette};
pub(crate) use dawsu_ui::controls::*;
use eframe::egui::{self, Color32, Response, Ui};

/// A button of the toolbar with only an icon, lit like every other one while it is on.
pub fn icon_toggle(ui: &mut Ui, icon: &str, size: egui::Vec2, icon_size: f32, on: bool) -> Response {
    let p = palette();
    let (fill, edge, lit) = crate::ribbon::active_face(&p);
    let response = crate::chrome::icon_button(ui, icon, size, icon_size, Color32::TRANSPARENT, fill, on, if on { lit } else { p.secondary });
    if on && ui.is_enabled() {
        crate::chrome::squircle_stroke(ui.painter(), response.rect.shrink(2.), theme::CONTROL, edge);
    }
    response
}

#[cfg(test)]
#[path = "../../../tests/apps/gui/unit/controls.rs"]
mod tests;

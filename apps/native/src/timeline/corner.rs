//! The ruler's corner in the lane column (left of the ruler, above the lane headers). It was empty
//! space (owner, 2026-12-12); it now names the column and holds the lane buttons: Lane options
//! (the Ctrl+F popover, opened under this button) and Add lane.

use super::Action;
use crate::theme;
use eframe::egui::{self, Align2, Pos2, Rect, vec2};

/// Where the Lane options popover opens when this corner opened it (`tools::grid_row` reads it).
pub(crate) fn lane_options_anchor_id() -> egui::Id {
    egui::Id::unique("timeline-corner-lane-options-anchor")
}

pub(crate) const LANE_OPTIONS: &str = "Lane options";
pub(crate) const ADD_LANE: &str = "Add lane";

/// The two buttons' rects, right-aligned in `corner`: (Lane options, Add lane).
pub(crate) fn button_rects(corner: Rect) -> (Rect, Rect) {
    let h = (corner.height() - 12.0).clamp(20.0, 26.0);
    let add = Rect::from_min_size(Pos2::new(corner.right() - 8.0 - 76.0, corner.center().y - h / 2.0), vec2(76.0, h));
    let options = Rect::from_min_size(Pos2::new(add.left() - 6.0 - 94.0, add.top()), vec2(94.0, h));
    (options, add)
}

/// Paints the corner and pushes the actions of its buttons. `lanes` is false in Keysounds, which
/// has no sample lanes: then only the column's name shows.
pub(crate) fn show(ui: &mut egui::Ui, painter: &egui::Painter, corner: Rect, lanes: bool, actions: &mut Vec<Action>) {
    let p = theme::palette();
    painter.rect_filled(corner, 0.0, p.ruler);
    let (options, add) = button_rects(corner);
    let title_room = if lanes { options.left() - corner.left() } else { corner.width() };
    if title_room > 54.0 {
        painter.text(Pos2::new(corner.left() + 12.0, corner.center().y), Align2::LEFT_CENTER, "Lanes", theme::semibold(12.5), p.secondary);
    }
    if !lanes || options.left() < corner.left() + 4.0 {
        return;
    }
    // Painted to the exact rect: an egui button grows to the theme's 38 px height and overflows.
    let button = |ui: &mut egui::Ui, rect: Rect, text: &str, tip: &str| {
        let resp = ui.interact(rect, ui.scope_id().with(("timeline-corner", text)), egui::Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
        painter.rect_filled(rect, theme::RADIUS_SMALL, if resp.hovered() { p.selected } else { p.control });
        painter.text(rect.center(), Align2::CENTER_CENTER, text, theme::semibold(12.0), p.text);
        resp.on_hover_text(tip).clicked()
    };
    if button(ui, options, &format!("{LANE_OPTIONS} \u{25BE}"), "Lane height, collapse sample layers, used lanes only, filter (Ctrl+F)") {
        ui.data_mut(|d| d.insert_temp(lane_options_anchor_id(), options.left_bottom() + vec2(0.0, 4.0)));
        actions.push(Action::Command("filter"));
    }
    if button(ui, add, &format!("+ {ADD_LANE}"), "Add a lane for a sample in the map folder, or show a hidden lane") {
        actions.push(Action::AddLane);
    }
}

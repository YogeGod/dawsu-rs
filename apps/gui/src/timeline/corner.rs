//! The ruler's corner in the lane column (left of the ruler, above the lane headers): the column's
//! name, Lane options (the Ctrl+F popover, opened under this button) and Add lane.

use super::Action;
use crate::theme;
use eframe::egui::{self, Align2, Pos2, Rect, vec2};

/// Where the Lane options popover opens, also for Ctrl+F: under its button (`tools::grid_row` reads it).
pub(crate) fn lane_options_anchor_id() -> egui::Id {
    egui::Id::unique("timeline-corner-lane-options-anchor")
}

pub(crate) const LANE_OPTIONS: &str = "Lane options";
pub(crate) const ADD_LANE: &str = "Add lane";

/// The two buttons' rects, right-aligned in `corner`: (Lane options, Add lane).
pub(crate) fn button_rects(corner: Rect) -> (Rect, Rect) {
    let h = (corner.height() - 12.0).clamp(20.0, 26.0);
    if corner.width() < 180. {
        let add = Rect::from_min_size(Pos2::new(corner.right() - 60., corner.center().y - h / 2.), vec2(25., h));
        return (add.translate(vec2(30., 0.)), add);
    }
    let add = Rect::from_min_size(Pos2::new(corner.right() - 8.0 - 76.0, corner.center().y - h / 2.0), vec2(76.0, h));
    // Lane options gives up a few px of its chevron room in a narrow lane column (about 190 px at 1024).
    let w = (corner.width() - 8.0 - 76.0 - 4.0 - 4.0).clamp(86.0, 100.0);
    let options = Rect::from_min_size(Pos2::new(add.left() - 4.0 - w, add.top()), vec2(w, h));
    (options, add)
}

/// Paints the corner and pushes the actions of its buttons. `lanes` is false in Keysounds, which
/// has no sample lanes: then only the column's name shows.
pub(crate) fn show(ui: &mut egui::Ui, painter: &egui::Painter, corner: Rect, lanes: bool, actions: &mut Vec<Action>) {
    let p = theme::palette();
    painter.rect_filled(corner, 0.0, p.ruler);
    let (options, add) = button_rects(corner);
    let title_room = if lanes { options.left().min(add.left()) - corner.left() } else { corner.width() };
    if title_room > 54.0 {
        painter.text(
            Pos2::new(corner.left() + 12.0, corner.center().y),
            Align2::LEFT_CENTER,
            "Lanes",
            theme::semibold(12.5),
            crate::schemes::text_on(p.secondary, p.ruler),
        );
    }
    if !lanes || options.left() < corner.left() + 4.0 {
        return;
    }
    ui.data_mut(|d| d.insert_temp(lane_options_anchor_id(), options.left_bottom() + vec2(0.0, 4.0)));
    // Painted to the exact rect: an egui button grows to the theme's 38 px height and overflows.
    // `menu`: a painted chevron after the text (the UI font has no `▾`).
    let button = |ui: &mut egui::Ui, rect: Rect, text: &str, menu: bool, tip: &str| {
        let resp = ui.interact(rect, ui.scope_id().with(("timeline-corner", text)), egui::Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
        painter.rect_filled(rect, theme::RADIUS_SMALL, if resp.hovered() { p.selected } else { p.control });
        let compact = rect.width() < 40.;
        let center = if menu && !compact { rect.center() - vec2(6.0, 0.0) } else { rect.center() };
        let title = if !compact {
            text
        } else if menu {
            "…"
        } else {
            "+"
        };
        painter.text(center, Align2::CENTER_CENTER, title, theme::semibold(if compact { 16. } else { 12. }), p.text);
        if menu && !compact {
            crate::chrome::chevron(painter, Pos2::new(rect.right() - 9.0, rect.center().y + 1.0), true, p.secondary);
        }
        resp.on_hover_text(tip).clicked()
    };
    if button(ui, options, LANE_OPTIONS, true, "Lane height, collapse sample layers, used lanes only, filter (Ctrl+F)") {
        actions.push(Action::Command("filter"));
    }
    if button(ui, add, &format!("+ {ADD_LANE}"), false, "Add a lane for a sample in the map folder, or show a hidden lane") {
        actions.push(Action::AddLane);
    }
}

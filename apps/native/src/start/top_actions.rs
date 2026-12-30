//! The ways to open a map that are not in the list, at the right of the top bar.

use crate::overview_screen::button::{Button, Style};
use crate::theme::{self, Palette};
use eframe::egui::{self, Popup, Rect, Sense, pos2, vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ask {
    OpenFile,
    Copies,
    /// A hitsound difficulty for a mapset that is picked in a file window.
    Create,
    OpenFromOsu,
    Practice,
}

/// Draws the buttons right-aligned in `rect`; the ones that do not fit stay out, the practice
/// mapset first (it is a setup step too).
pub(crate) fn show(ui: &mut egui::Ui, rect: Rect, busy: bool, p: &Palette) -> Option<Ask> {
    let mut ask = None;
    let y = rect.center().y - theme::BUTTON_H * 0.5;
    let enabled = !busy;
    let arrow = Rect::from_min_size(pos2(rect.right() - 26.0, y), vec2(26.0, theme::BUTTON_H));
    let more = ui.interact(arrow, egui::Id::unique("open-file-more"), if enabled { Sense::CLICK } else { Sense::hover() });
    more.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, "More ways to start"));
    if enabled {
        crate::chrome::squircle_filled(ui.painter(), arrow, theme::CONTROL, if more.hovered() { p.hover } else { p.control });
    } else {
        crate::chrome::off_edge(ui, arrow);
    }
    crate::chrome::draw(ui, "ChevronDown", arrow.center(), 12.0, if enabled { p.secondary } else { p.disabled });
    Popup::menu(&more).show(|ui| {
        if ui.button("Find copies by song title").clicked() {
            ask = Some(Ask::Copies);
        }
        if ui.button(super::open_song::CREATE).on_hover_text("Pick any difficulty of a mapset, also outside the Songs folder").clicked() {
            ask = Some(Ask::Create);
        }
    });
    let mut right = arrow.left() - 2.0;
    let buttons = [
        (Ask::OpenFile, Some("FolderOpen"), OPEN_FILE, "An .osu difficulty, .osz mapset or .dawsuhs project"),
        (Ask::OpenFromOsu, Some("Music"), OPEN_FROM_OSU, "Opens the map that is open in the osu! editor"),
        (Ask::Practice, None, PRACTICE, "A small mapset to try things on. It won't touch your maps."),
    ];
    for (does, icon, text, tip) in buttons {
        let button = Button { icon, enabled, style: Style::Plain, ..Button::new(text) };
        let left = right - button.width(ui);
        if left < rect.left() {
            break;
        }
        if button.show(ui, egui::Id::unique(("top-action", text)), pos2(left, y), p).on_hover_text(tip).clicked() {
            ask = Some(does);
        }
        right = left - 8.0;
    }
    ask
}

pub(crate) const OPEN_FILE: &str = "Open file…";
pub(crate) const OPEN_FROM_OSU: &str = "Open from osu!";
pub(crate) const PRACTICE: &str = "Open practice map";

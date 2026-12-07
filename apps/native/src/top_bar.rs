//! Top bar layout (FIX-09, P2-01b): the transport is centred on the window, not on the gap the map
//! name and Export leave, and never leaves that gap. Its width is measured each frame for the next
//! one. When the six menus would stop it short of the centre, they fold into one "Menus" button.

use crate::menus::{self, Ask, Checks};
use dawsu_application::Application;
use eframe::egui::{self, Rect};

/// The transport's width before its first frame (the old fixed estimate).
const FIRST_FRAME_WIDTH: f32 = 528.0;

fn transport_id() -> egui::Id {
    egui::Id::unique("dawsu-top-bar-transport")
}

/// The transport's rect from the last frame it was drawn.
pub fn last_transport_rect(ctx: &egui::Context) -> Option<Rect> {
    ctx.data(|d| d.get_temp(transport_id()))
}

/// The left offset inside a slot at `slot_left`, `slot_width` wide, that puts a `width`-wide
/// transport's centre on `center_x`, clamped so it stays inside the slot.
pub fn centered_offset(slot_left: f32, slot_width: f32, width: f32, center_x: f32) -> f32 {
    (center_x - width / 2.0 - slot_left).clamp(0.0, (slot_width - width).max(0.0))
}

/// The map name's width cap: 120-290 px, shrinking so the transport can sit on `center_x` and
/// still leave ~208 px for Export/Save. The menus left of it do not shrink, so on narrow windows
/// the transport sits as near the centre as they allow.
pub fn chip_max(ui: &egui::Ui, center_x: f32) -> f32 {
    let width = last_transport_rect(ui.ctx()).map_or(FIRST_FRAME_WIDTH, |r| r.width());
    let room = ui.available_width() - 208.0 - width - 24.0;
    let centred = center_x - width / 2.0 - CHIP_GAP - ui.cursor().left();
    room.min(centred).clamp(120.0, 290.0)
}

/// Space between the map name and the transport's slot.
const CHIP_GAP: f32 = 16.0;

/// The map name's narrowest width (`chip_max`'s floor).
const CHIP_FLOOR: f32 = 120.0;

/// The menu row's frame padding on each side, and the gap after it before the map name.
const MENU_PAD: f32 = 12.0;
const ROW_GAP: f32 = 12.0;

/// Unfold only when this much more room than needed is free, so the bar doesn't flicker at the edge.
const FOLD_HYSTERESIS: f32 = 16.0;

fn folded_id() -> egui::Id {
    egui::Id::unique("dawsu-top-bar-menus-folded")
}

/// Whether the six menus fold: the unfolded menu row starting at `left` (`menus_w` wide), the gap,
/// the map name's floor and its gap must end before a `transport_w`-wide transport centred on
/// `center_x` starts. Once folded, unfold only with `FOLD_HYSTERESIS` px to spare.
pub fn fold_menus(was_folded: bool, left: f32, menus_w: f32, transport_w: f32, center_x: f32) -> bool {
    let needed_end = left + menus_w + 2.0 * MENU_PAD + ROW_GAP + CHIP_FLOOR + CHIP_GAP;
    let room = center_x - transport_w / 2.0 - needed_end;
    room < if was_folded { FOLD_HYSTERESIS } else { 0.0 }
}

/// The menu row: the six menus, or one "Menus" button holding them as submenus when they would
/// stop the transport short of `center_x` (`None` on the start screen, where nothing folds).
pub fn menus_row(ui: &mut egui::Ui, app: &mut Application, checks: Checks, center_x: Option<f32>) -> Option<Ask> {
    let p = crate::theme::palette();
    let menus_w = menus::bar_width(ui);
    let width = last_transport_rect(ui.ctx()).map_or(FIRST_FRAME_WIDTH, |r| r.width());
    let was_folded = ui.ctx().data(|d| d.get_temp(folded_id())).unwrap_or(false);
    let folded = center_x.is_some_and(|c| fold_menus(was_folded, ui.cursor().left(), menus_w, width, c));
    ui.ctx().data_mut(|d| d.insert_temp(folded_id(), folded));
    egui::Frame::new()
        .fill(p.panel)
        .corner_radius(6)
        .inner_margin(egui::Margin::symmetric(MENU_PAD as i8, 0))
        .show(ui, |ui| {
            ui.set_height(32.0);
            if folded {
                return fold_button(ui, app, checks);
            }
            ui.set_max_width(menus_w);
            ui.horizontal_centered(|ui| {
                egui::MenuBar::new()
                    .ui(ui, |ui| {
                        ui.spacing_mut().item_spacing.x = 14.0;
                        ui.spacing_mut().button_padding = egui::vec2(0.0, 4.0);
                        ui.visuals_mut().button_frame = false;
                        ui.visuals_mut().widgets.inactive.fg_stroke.color = p.text;
                        ui.visuals_mut().widgets.hovered.bg_fill = egui::Color32::TRANSPARENT;
                        ui.visuals_mut().widgets.hovered.weak_bg_fill = egui::Color32::TRANSPARENT;
                        ui.visuals_mut().widgets.open.bg_fill = egui::Color32::TRANSPARENT;
                        ui.visuals_mut().widgets.open.weak_bg_fill = egui::Color32::TRANSPARENT;
                        ui.visuals_mut().widgets.hovered.fg_stroke.color = crate::schemes::text_on(p.focus, p.chrome);
                        ui.visuals_mut().widgets.open.fg_stroke.color = crate::schemes::text_on(p.focus, p.chrome);
                        menus::show(ui, app, checks)
                    })
                    .inner
            })
            .inner
        })
        .inner
}

/// The folded menus: one icon button whose popup holds File…Help as submenus, built by the same
/// `menus::show` (so the same items and enable rules).
fn fold_button(ui: &mut egui::Ui, app: &mut Application, checks: Checks) -> Option<Ask> {
    let p = crate::theme::palette();
    ui.visuals_mut().button_frame = false;
    let mut asked = None;
    let image = crate::chrome::icon(ui.ctx(), "ListCollapse").map(|t| egui::Image::new(&t).fit_to_exact_size(egui::vec2(16.0, 16.0)).tint(p.text));
    let response = match image {
        Some(image) => ui.menu_image_button(image, |ui| asked = menus::show(ui, app, checks)).response,
        None => ui.menu_button("≡", |ui| asked = menus::show(ui, app, checks)).response,
    };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Menus"));
    response.on_hover_text("Menus");
    asked
}

/// Draws `add` inside `slot`, clipped to it, with its centre on `center_x` where it fits.
pub fn centered_in_slot(ui: &mut egui::Ui, slot: Rect, center_x: f32, add: impl FnOnce(&mut egui::Ui)) {
    let width = last_transport_rect(ui.ctx()).map_or(FIRST_FRAME_WIDTH, |r| r.width());
    ui.scope_builder(egui::UiBuilder::new().max_rect(slot), |ui| {
        ui.set_clip_rect(slot);
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space(centered_offset(slot.left(), slot.width(), width, center_x));
            let drawn = ui.scope(add).response.rect;
            ui.ctx().data_mut(|d| d.insert_temp(transport_id(), drawn));
            if (drawn.width() - width).abs() > 0.5 {
                ui.ctx().request_repaint();
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::{centered_offset, fold_menus};

    #[test]
    fn menus_fold_when_they_would_push_the_transport_off_centre_with_hysteresis() {
        // Menus 300 px wide from x=150: they, the gaps and the 120 px name end at 150+300+24+12+120+16 = 622.
        // A 528 px transport centred on 960 starts at 696: room 74, no fold.
        assert!(!fold_menus(false, 150.0, 300.0, 528.0, 960.0));
        // Centred on 800 (1600 px window) it starts at 536: no room, fold.
        assert!(fold_menus(false, 150.0, 300.0, 528.0, 800.0));
        // Room 10 px: an unfolded bar stays unfolded, a folded one stays folded (needs 16 px).
        assert!(!fold_menus(false, 150.0, 300.0, 528.0, 896.0));
        assert!(fold_menus(true, 150.0, 300.0, 528.0, 896.0));
        assert!(!fold_menus(true, 150.0, 300.0, 528.0, 904.0));
    }

    #[test]
    fn centered_offset_centres_when_it_fits_and_clamps_inside_the_slot() {
        // 1920 window: slot 700..1700, 528 px transport centred on 960 -> left edge 696, clamped to 700.
        assert_eq!(centered_offset(700.0, 1000.0, 528.0, 960.0), 0.0);
        // Slot 300..1700: left edge 696 -> offset 396.
        assert_eq!(centered_offset(300.0, 1400.0, 528.0, 960.0), 396.0);
        // Transport wider than the slot: pinned to the slot's left edge.
        assert_eq!(centered_offset(300.0, 400.0, 528.0, 960.0), 0.0);
        // Centre past the slot's right side: the transport ends at the slot's right edge.
        assert_eq!(centered_offset(0.0, 600.0, 528.0, 900.0), 72.0);
    }
}

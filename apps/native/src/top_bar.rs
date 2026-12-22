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

/// Space between the map name and the transport's slot.
const CHIP_GAP: f32 = 16.0;

/// The map name's narrowest width (`chip_and_search`'s floor).
const CHIP_FLOOR: f32 = 120.0;

/// Gap before the top-bar Command Palette Search trigger and its icon / full pill widths.
pub const SEARCH_GAP: f32 = 8.0;
pub const SEARCH_ICON_W: f32 = 30.0;
pub const SEARCH_FULL_W: f32 = 136.0;
const FULL_SEARCH_CHIP_MIN: f32 = 160.0;

/// Visual mode of the top-bar `Ctrl+K` Search trigger derived from actual available space.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchPillMode {
    Hidden,
    Icon,
    Full,
}

/// Computes `(search_mode, chip_max)` from the available width between `map_chip` and the
/// centered transport without ever shrinking `map_chip` below `CHIP_FLOOR` or forcing menu folds.
pub fn search_pill_layout(avail: f32, editor: bool) -> (SearchPillMode, f32) {
    if !editor {
        return (SearchPillMode::Hidden, avail.clamp(CHIP_FLOOR, 290.0));
    }
    if avail >= FULL_SEARCH_CHIP_MIN + SEARCH_GAP + SEARCH_FULL_W {
        (SearchPillMode::Full, (avail - SEARCH_GAP - SEARCH_FULL_W).clamp(CHIP_FLOOR, 290.0))
    } else if avail >= CHIP_FLOOR + SEARCH_GAP + SEARCH_ICON_W {
        (SearchPillMode::Icon, (avail - SEARCH_GAP - SEARCH_ICON_W).clamp(CHIP_FLOOR, 290.0))
    } else {
        (SearchPillMode::Hidden, avail.clamp(CHIP_FLOOR, 290.0))
    }
}

/// Computes both the `Search` trigger mode and the map chip's `max_width` jointly from the real
/// remaining width before the centered transport.
pub fn chip_and_search(ui: &egui::Ui, center_x: f32, editor: bool) -> (f32, SearchPillMode) {
    let width = last_transport_rect(ui.ctx()).map_or(FIRST_FRAME_WIDTH, |r| r.width());
    let room = ui.available_width() - 208.0 - crate::header::SAVE_ARROW - width - 24.0;
    let centred = center_x - width / 2.0 - CHIP_GAP - ui.cursor().left();
    let avail = room.min(centred);
    let (mode, chip) = search_pill_layout(avail, editor);
    // If even the title floor would push the transport off centre,
    // ellipsize that line before moving the clock.
    (if large_clock(ui.ctx()) { chip.min(centred.max(64.)) } else { chip }, mode)
}

/// Draws the top-bar `Ctrl+K` Search button when space permits. Returns `true` when clicked.
pub fn search_button(ui: &mut egui::Ui, mode: SearchPillMode) -> bool {
    if mode == SearchPillMode::Hidden {
        ui.ctx().data_mut(|d| d.insert_temp(search_extra_id(), 0.0_f32));
        return false;
    }
    let extra_gap = (SEARCH_GAP - ui.spacing().item_spacing.x).max(0.0);
    if extra_gap > 0.0 {
        ui.add_space(extra_gap);
    }
    let p = crate::theme::palette();
    let size = match mode {
        SearchPillMode::Full => egui::vec2(SEARCH_FULL_W, 32.0),
        SearchPillMode::Icon => egui::vec2(SEARCH_ICON_W, 32.0),
        SearchPillMode::Hidden => return false,
    };
    ui.ctx().data_mut(|d| d.insert_temp(search_extra_id(), extra_gap + ui.spacing().item_spacing.x + size.x));
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    crate::tour_targets::record_union(ui.ctx(), crate::tour_targets::TourTarget::BrandMenus, rect);
    let fill = if response.hovered() { p.control } else { egui::Color32::TRANSPARENT };
    crate::chrome::squircle(ui.painter(), rect, crate::theme::CONTROL, fill, egui::Stroke::NONE);
    let icon_tint = if response.hovered() { p.text } else { p.secondary };
    match mode {
        SearchPillMode::Icon => {
            if let Some(tex) = crate::chrome::icon(ui.ctx(), "Search") {
                let r = Rect::from_center_size(rect.center(), egui::vec2(14.0, 14.0));
                ui.painter().image(tex.id(), r, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), icon_tint);
            } else {
                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "?", crate::theme::semibold(13.0), icon_tint);
            }
        }
        SearchPillMode::Full => {
            let mut x = rect.left() + 10.0;
            if let Some(tex) = crate::chrome::icon(ui.ctx(), "Search") {
                let r = Rect::from_min_size(egui::pos2(x, rect.center().y - 6.5), egui::vec2(13.0, 13.0));
                ui.painter().image(tex.id(), r, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), icon_tint);
                x += 18.0;
            }
            ui.painter().text(egui::pos2(x, rect.center().y), egui::Align2::LEFT_CENTER, "Search…", egui::FontId::proportional(12.0), icon_tint);
            ui.painter().text(egui::pos2(rect.right() - 8.0, rect.center().y), egui::Align2::RIGHT_CENTER, "Ctrl+K", egui::FontId::proportional(10.5), p.muted);
        }
        SearchPillMode::Hidden => return false,
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Search commands"));
    response.on_hover_text("Search commands (Ctrl+K)").clicked()
}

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
    // Keep the dead band for small resizes. A jump to a different window preset
    // should pick the same menu layout as opening directly at that width.
    let was_folded =
        ui.ctx().data(|d| d.get_temp::<f32>(folded_id())).zip(center_x).is_some_and(|(previous, center)| (previous - center).abs() < FOLD_HYSTERESIS);
    let folded = center_x.is_some_and(|c| fold_menus(was_folded, ui.cursor().left(), menus_w, width, c));
    ui.ctx().data_mut(|d| {
        if let Some(center) = center_x.filter(|_| folded) {
            d.insert_temp(folded_id(), center);
        } else {
            d.remove::<f32>(folded_id());
        }
    });
    // The folded row: the 16 px Menus icon inside the frame's padding (the icon button adds none;
    // measured 40 px).
    let padding = if folded { 7. } else { MENU_PAD };
    let folded_w = FOLD_ICON + 14.;
    let shown = egui::Frame::new()
        .fill(if folded { p.panel } else { egui::Color32::TRANSPARENT })
        .stroke(egui::Stroke::new(1.0, if folded { p.border } else { egui::Color32::TRANSPARENT }))
        .corner_radius(crate::theme::RADIUS_PANEL)
        .inner_margin(egui::Margin::symmetric(padding as i8, 0))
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
                        ui.visuals_mut().widgets.inactive.fg_stroke.color = p.secondary;
                        ui.visuals_mut().widgets.hovered.bg_fill = egui::Color32::TRANSPARENT;
                        ui.visuals_mut().widgets.hovered.weak_bg_fill = egui::Color32::TRANSPARENT;
                        ui.visuals_mut().widgets.open.bg_fill = egui::Color32::TRANSPARENT;
                        ui.visuals_mut().widgets.open.weak_bg_fill = egui::Color32::TRANSPARENT;
                        ui.visuals_mut().widgets.hovered.fg_stroke.color = crate::schemes::text_on(p.focus, p.panel);
                        ui.visuals_mut().widgets.open.fg_stroke.color = crate::schemes::text_on(p.focus, p.panel);
                        menus::show(ui, app, checks)
                    })
                    .inner
            })
            .inner
        });
    // The header's fit counts the menus at their folded width (`record_header_fit`).
    crate::tour_targets::record_union(ui.ctx(), crate::tour_targets::TourTarget::BrandMenus, shown.response.rect);
    let unfolded_extra = if folded { 0.0 } else { (shown.response.rect.width() - folded_w).max(0.0) };
    ui.ctx().data_mut(|d| d.insert_temp(menus_extra_id(), unfolded_extra));
    shown.inner
}

/// The folded Menus button's icon size.
const FOLD_ICON: f32 = 16.0;

fn menus_extra_id() -> egui::Id {
    egui::Id::unique("dawsu-top-bar-menus-extra")
}

fn search_extra_id() -> egui::Id {
    egui::Id::unique("dawsu-top-bar-search-extra")
}

/// The folded menus: one icon button whose popup holds File…Help as submenus, built by the same
/// `menus::show` (so the same items and enable rules).
fn fold_button(ui: &mut egui::Ui, app: &mut Application, checks: Checks) -> Option<Ask> {
    let p = crate::theme::palette();
    ui.visuals_mut().button_frame = false;
    let mut asked = None;
    let image = crate::chrome::icon(ui.ctx(), "ListCollapse").map(|t| egui::Image::new(&t).fit_to_exact_size(egui::vec2(FOLD_ICON, FOLD_ICON)).tint(p.text));
    let response = match image {
        Some(image) => ui.menu_image_button(image, |ui| asked = menus::show(ui, app, checks)).response,
        None => ui.menu_button("≡", |ui| asked = menus::show(ui, app, checks)).response,
    };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Menus"));
    response.on_hover_text("Menus");
    asked
}

/// The header's narrow-window steps; see [`header_fit_level`].
pub const HEADER_FIT_LEVELS: usize = 7;

fn header_fit_id() -> egui::Id {
    egui::Id::unique("dawsu-top-bar-fit")
}

pub(crate) fn large_clock(ctx: &egui::Context) -> bool {
    ctx.content_rect().width() >= 1280.
}

/// The header's narrow-window steps (`fit.rs`): `0` full, `1` Overview / Export… as icons,
/// `2` also the logo without its word, `3` the Overview button moves to a `…` menu, `4` to `6` the
/// transport leaves out BPM and TIME, then SELECTION, then Go to start / Go to end
/// (`transport::show`'s `trim`); each part it leaves out is in the `…` menu (`header::right`). `overview` is whether the Overview button shows at full width.
pub fn header_fit_level(ctx: &egui::Context, editor: bool, overview: bool, bar_w: f32) -> usize {
    // Clock and title widths change across bands. Never carry the larger
    // measurements into a compact layout on the way back from a resize.
    let key = u64::from(editor)
        | (u64::from(overview) << 1)
        | (u64::from(large_clock(ctx)) << 2)
        | (u64::from(ctx.content_rect().width() < crate::ribbon::STACK_WIDTH) << 3)
        | (u64::from((900.0..=1100.0).contains(&ctx.content_rect().width())) << 4)
        | (u64::from(crate::strip::separate_panel_row(ctx)) << 5);
    crate::fit::level(ctx, header_fit_id(), key, HEADER_FIT_LEVELS, bar_w)
}

/// Records the bar width `level` needs: the transport's width more than its `slot_w` slot. The map
/// chip and the Search button (`flex_w` together) shrink with the window on their own, so they count
/// at the chip's floor: a wide window's long chip and full Search button do not make a narrower
/// window collapse more than a freshly opened one. The six menus fold on their own as well, so they
/// count at their folded width. Only a drawn transport counts (the first frame's
/// guess would stay as the level's width).
pub fn record_header_fit(ctx: &egui::Context, level: usize, slot_w: f32, flex_w: f32, bar_w: f32, right_w: f32) {
    if let Some(transport) = last_transport_rect(ctx) {
        let search_extra = ctx.data(|d| d.get_temp::<f32>(search_extra_id())).unwrap_or(0.0).min(flex_w);
        let chip_w = (flex_w - search_extra).max(0.0);
        let flex_extra = search_extra + (chip_w - CHIP_FLOOR).max(0.0);
        // The menus fold on their own (`fold_menus`) too: a wide window's unfolded row counts folded.
        let menus_extra = ctx.data(|d| d.get_temp::<f32>(menus_extra_id())).unwrap_or(0.0);
        let total_needed = bar_w - slot_w - flex_extra - menus_extra + transport.width();
        let center_needed = 2.0 * right_w + transport.width();
        crate::fit::record(ctx, header_fit_id(), level, total_needed.max(center_needed), bar_w);
    }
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
                ui.ctx().request_discard("recenter top-bar transport after width change");
                ui.ctx().request_repaint();
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::{CHIP_FLOOR, SEARCH_FULL_W, SEARCH_GAP, SEARCH_ICON_W, SearchPillMode, centered_offset, fold_menus, search_pill_layout};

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

    #[test]
    fn search_pill_shrinks_and_hides_before_squeezing_map_chip_below_floor() {
        // Overview (non-editor) always hides the command palette trigger.
        assert_eq!(search_pill_layout(500.0, false), (SearchPillMode::Hidden, 290.0));
        // Wide gap: full Search… Ctrl+K pill + generous map chip.
        let (mode, chip) = search_pill_layout(340.0, true);
        assert_eq!(mode, SearchPillMode::Full);
        assert!(chip >= 160.0 && chip + SEARCH_GAP + SEARCH_FULL_W <= 340.0 + 0.5);
        // Medium gap: icon-only button + map chip >= CHIP_FLOOR.
        let (mode, chip) = search_pill_layout(210.0, true);
        assert_eq!(mode, SearchPillMode::Icon);
        assert!(chip >= CHIP_FLOOR && chip + SEARCH_GAP + SEARCH_ICON_W <= 210.0 + 0.5);
        // Tight gap: hides before map chip would drop under CHIP_FLOOR.
        let (mode, chip) = search_pill_layout(140.0, true);
        assert_eq!(mode, SearchPillMode::Hidden);
        assert_eq!(chip, 140.0);
    }
}

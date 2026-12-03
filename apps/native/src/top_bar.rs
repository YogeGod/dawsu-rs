//! Top bar layout (FIX-09): the transport is centred on the window, not on the gap the map name
//! and Export leave, and never leaves that gap. Its width is measured each frame for the next one.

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
    use super::centered_offset;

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

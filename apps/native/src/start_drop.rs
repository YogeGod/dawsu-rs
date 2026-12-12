//! Non-blocking Start screen OS file drag-and-drop visual overlay (Wave 1 UX polish).
//!
//! Renders on the foreground painter layer whenever OS files are hovered over the Start screen
//! so mappers see clear feedback without intercepting pointer clicks or file drops.

use eframe::egui::{self, Align2, Color32, CornerRadius, Rect, Stroke, Vec2, pos2};

/// Copy rendered on the Start screen drop overlay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DropOverlayCopy {
    pub title: &'static str,
    pub subtitle: &'static str,
    pub busy: bool,
}

/// Returns `true` when the Start screen drop overlay should paint.
pub fn should_show_overlay(hovered_count: usize) -> bool {
    hovered_count > 0
}

/// Returns the plain-English overlay headline and helper line for idle vs. busy states.
pub fn overlay_copy(busy: bool) -> DropOverlayCopy {
    if busy {
        DropOverlayCopy {
            title: "Wait for the current operation to finish",
            subtitle: "Drop .osu, .osz, or mapset folders once the active job completes",
            busy: true,
        }
    } else {
        DropOverlayCopy { title: "Drop a .osu, .osz, or mapset folder to open", subtitle: "Release anywhere on this window to open immediately", busy: false }
    }
}

/// Paints a non-blocking translucent drop invitation over the Start screen while OS files are hovered.
pub fn paint_overlay(ctx: &egui::Context, busy: bool) {
    let hovered = ctx.input(|i| i.raw.hovered_files.len());
    if !should_show_overlay(hovered) {
        return;
    }
    let viewport = ctx.content_rect();
    if !viewport.is_positive() {
        return;
    }
    let p = crate::theme::palette();
    let copy = overlay_copy(busy);
    let accent = if copy.busy { p.muted } else { p.accent };
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("start-drop-overlay")));

    // Translucent scrim over the Start screen.
    painter.rect_filled(viewport, 0.0, Color32::from_black_alpha(150));

    // Centered dashed drop card clamped inside the viewport.
    let card_size = Vec2::new((viewport.width() - 48.0).clamp(220.0, 440.0), (viewport.height() - 48.0).clamp(96.0, 148.0));
    let card = Rect::from_center_size(viewport.center(), card_size);
    painter.rect_filled(card, CornerRadius::same(crate::theme::RADIUS_PANEL), p.chrome);
    crate::chrome::dashed_rect(&painter, card.shrink(8.0), Stroke::new(2.0, accent), 8.0, 6.0);

    painter.text(
        pos2(card.center().x, card.center().y - 12.0),
        Align2::CENTER_CENTER,
        copy.title,
        crate::theme::semibold(15.0),
        if copy.busy { p.secondary } else { p.text },
    );
    painter.text(pos2(card.center().x, card.center().y + 14.0), Align2::CENTER_CENTER, copy.subtitle, egui::FontId::proportional(12.0), p.muted);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlay_visibility_and_copy_match_hover_and_busy_states() {
        assert!(!should_show_overlay(0));
        assert!(should_show_overlay(1));
        assert!(should_show_overlay(3));

        let idle = overlay_copy(false);
        assert!(!idle.busy);
        assert!(idle.title.contains(".osu") && idle.title.contains(".osz") && idle.title.contains("folder"));

        let busy = overlay_copy(true);
        assert!(busy.busy);
        assert!(busy.title.contains("Wait"));
    }
}

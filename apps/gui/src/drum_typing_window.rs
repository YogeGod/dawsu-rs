//! Compact draggable `Alt+K` Musical Typing virtual keyboard for Drums & Hitsounds mode.
//!
//! Displays the `A S D F G H J K L ;` keys labeled with the mapped drum/hitsound lane names
//! (e.g. Kick R, Snare, Ghost Note, Hats) and lets users click or tap keys directly.

use crate::lanes::HeaderRow;
use crate::timeline::Lanes;
use dawsu_application::Application;
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, RichText, Sense, Stroke, vec2};

const KEY_LABELS: [&str; 10] = ["A", "S", "D", "F", "G", "H", "J", "K", "L", ";"];

/// Stable `egui::Id` for the floating `Alt+K` drum/hitsounds typing window (shared with the `frame_shortcuts.rs`
/// `over_graph` exemption so hovering the window never blocks keyboard triggers).
pub fn window_id() -> egui::Id {
    egui::Id::unique("dawsu-drum-typing-window")
}

/// Renders the compact floating `Alt+K` virtual keyboard when Musical Typing is active in
/// Drums/Hitsounds mode.
pub fn show(ctx: &egui::Context, app: &mut Application, lanes: &Lanes, drums_mode: bool, open: &mut bool) {
    if !*open {
        return;
    }
    let p = crate::theme::palette();
    let visible: Vec<&crate::timeline::Row> = lanes
        .header
        .iter()
        .filter_map(|h| match h {
            &HeaderRow::Lane(i) => lanes.rows.get(i),
            _ => None,
        })
        .take(KEY_LABELS.len())
        .collect();

    let title = if drums_mode { "Musical Typing — Drums (Alt+K)" } else { "Musical Typing (Alt+K)" };
    let mut keep_open = *open;
    egui::Window::new(title).id(window_id()).collapsible(false).resizable(false).default_pos(egui::pos2(280.0, 560.0)).open(&mut keep_open).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (slot, key_label) in KEY_LABELS.iter().enumerate() {
                let row = visible.get(slot).copied();
                let accent = row.and_then(|r| r.colour.as_deref()).map_or(p.accent, |hex| crate::colour::colour32(hex, 255));
                let (rect, resp) = ui.allocate_exact_size(vec2(64.0, 74.0), Sense::click());
                let hovered = resp.hovered();
                let pressed = resp.is_pointer_button_down_on();
                let fill = if row.is_none() {
                    p.panel
                } else if pressed {
                    accent.gamma_multiply(0.45)
                } else if hovered {
                    accent.gamma_multiply(0.25)
                } else {
                    p.control
                };
                let stroke_col = if row.is_some() && (hovered || pressed) { accent } else { p.border };
                ui.painter().rect(rect, CornerRadius::same(crate::theme::RADIUS_SMALL), fill, Stroke::new(1.0, stroke_col), egui::StrokeKind::Inside);

                // Top color strip
                if row.is_some() {
                    let strip = egui::Rect::from_min_size(rect.min + vec2(1.0, 1.0), vec2(rect.width() - 2.0, 3.0));
                    ui.painter().rect_filled(strip, CornerRadius::ZERO, accent);
                }

                // Keycap badge
                let badge = egui::Rect::from_center_size(egui::pos2(rect.center().x, rect.top() + 20.0), vec2(22.0, 20.0));
                ui.painter().rect(badge, CornerRadius::same(crate::theme::RADIUS_SMALL), p.chrome, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
                ui.painter().text(badge.center(), Align2::CENTER_CENTER, *key_label, FontId::monospace(11.5), if row.is_some() { p.text } else { p.muted });

                // Mapped drum / lane label
                let label = row.map_or("—", |r| r.name.as_str());
                let mut job = egui::text::LayoutJob::simple(
                    label.to_owned(),
                    FontId::proportional(10.0),
                    if row.is_some() { p.text } else { p.disabled },
                    rect.width() - 6.0,
                );
                job.wrap.max_rows = 2;
                job.halign = egui::Align::Center;
                let galley = ui.fonts_mut(|f| f.layout_job(job));
                ui.painter().galley(egui::pos2(rect.center().x, rect.top() + 36.0), galley, if row.is_some() { Color32::WHITE } else { p.disabled });

                let tip = row.map_or_else(|| format!("Key {key_label}: unassigned"), |r| format!("Key {key_label}: {} (press to play)", r.name));
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, row.is_some(), &tip));
                let pad_pressed = resp.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed());
                resp.on_hover_text(tip);
                if pad_pressed && let Some(r) = row {
                    app.tap_lane(r.scene_row);
                }
            }
        });
        ui.add_space(2.0);
        ui.label(RichText::new("Press A–; on your keyboard or click pads to play visible lanes. Press Alt+K to close.").size(10.0).color(p.muted));
    });
    *open = keep_open;
}

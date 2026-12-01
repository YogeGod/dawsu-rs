//! Tauri's chrome pieces in egui, measured from the running Tauri app (`rust/LOOK.md`): the icons,
//! the black "well" that groups pills, the 26 px pill and icon toggles inside it, the 32 px header
//! buttons and the 1 × 24 px dividers.

use eframe::egui::{self, Color32, CornerRadius, Sense, Vec2, vec2};
use std::collections::HashMap;
use std::sync::Mutex;

/// The black of Tauri's wells and chips (`#000`).
pub const WELL: Color32 = Color32::BLACK;

static TEXTURES: Mutex<Option<HashMap<&'static str, egui::TextureHandle>>> = Mutex::new(None);

/// An icon by its Tauri name (`Play`, `MousePointer2`), loaded once.
pub fn icon(ctx: &egui::Context, name: &str) -> Option<egui::TextureHandle> {
    let mut guard = TEXTURES.lock().unwrap_or_else(|e| e.into_inner());
    let map = guard.get_or_insert_with(HashMap::new);
    if let Some(t) = map.get(name) {
        return Some(t.clone());
    }
    let (key, bytes) = crate::icon_data::ICONS.iter().find(|(n, _)| *n == name)?;
    let data = eframe::icon_data::from_png_bytes(bytes).ok()?;
    let image = egui::ColorImage::from_rgba_unmultiplied([data.width as usize, data.height as usize], &data.rgba);
    let texture = ctx.load_texture(format!("icon-{key}"), image, egui::TextureOptions::LINEAR);
    map.insert(key, texture.clone());
    Some(texture)
}

/// A black, 6 px rounded well of `height` px holding a row of pills (Tauri `.ui-well`).
pub fn well<R>(ui: &mut egui::Ui, height: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new().fill(WELL).corner_radius(6).inner_margin(egui::Margin::symmetric(3, 3)).show(ui, |ui| {
        ui.set_height(height - 6.0);
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.horizontal_centered(add).inner
    }).inner
}

/// Tauri's toggle switch (an `input[type=checkbox]` styled as a switch): 28 × 16, grey off, the
/// light accent on, with a white knob.
pub fn switch(ui: &mut egui::Ui, on: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(28.0, 16.0), Sense::click());
    let fill = if on { Color32::from_rgb(119, 189, 250) } else { Color32::from_rgb(69, 69, 69) };
    ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
    let x = if on { rect.right() - 8.0 } else { rect.left() + 8.0 };
    ui.painter().circle_filled(egui::pos2(x, rect.center().y), 6.0, Color32::WHITE);
    response
}

/// A side panel's title row (Tauri `Browser` / `Inspector`): 13 px text and a 28 px fold button
/// with `icon` at the right end. Returns whether the fold button was clicked.
pub fn panel_title(ui: &mut egui::Ui, title: &str, icon_name: &str) -> bool {
    let p = crate::theme::palette();
    let mut fold = false;
    ui.horizontal(|ui| {
        ui.set_height(36.0);
        // Tauri's titles start 16 px in, whatever the panel's own margin.
        ui.add_space((16.0 - (ui.max_rect().left() - ui.ctx().content_rect().left()).min(16.0)).max(0.0));
        ui.label(egui::RichText::new(title).size(13.0).family(crate::theme::semi_family()).color(p.text));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            fold = icon_button(ui, icon_name, vec2(28.0, 28.0), 16.0, Color32::TRANSPARENT, p.selected, false, p.secondary).on_hover_text(format!("Hide the {title}")).clicked();
        });
    });
    fold
}

/// A 1 × 24 px divider (Tauri `.header-divider`).
pub fn divider(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(1.0, 24.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, crate::theme::palette().selected);
}

/// What a pill shows: an icon, text, or both.
pub struct Pill<'a> {
    pub icon: Option<&'a str>,
    pub text: &'a str,
    pub on: bool,
    pub height: f32,
    pub font: f32,
    pub icon_size: f32,
    pub semibold: bool,
}

impl<'a> Pill<'a> {
    pub fn new(icon: Option<&'a str>, text: &'a str, on: bool) -> Self {
        Pill { icon, text, on, height: 26.0, font: 13.0, icon_size: 14.0, semibold: false }
    }
}

/// A pill inside a well (Tauri `.ui-pill`): 4 px corners, `#3a3a41` and the accent when on, the
/// hover grey under the pointer, 12 px padding with 6 px between icon and text.
pub fn pill(ui: &mut egui::Ui, p: Pill<'_>) -> egui::Response {
    let pal = crate::theme::palette();
    let enabled = ui.is_enabled();
    let ink = if !enabled { pal.disabled } else if p.on { pal.accent } else { pal.text };
    let font = if p.semibold { crate::theme::semibold(p.font) } else { egui::FontId::proportional(p.font) };
    let galley = (!p.text.is_empty()).then(|| ui.painter().layout_no_wrap(p.text.to_string(), font.clone(), ink));
    let icon_w = if p.icon.is_some() { p.icon_size } else { 0.0 };
    let gap = if p.icon.is_some() && galley.is_some() { 6.0 } else { 0.0 };
    let text_w = galley.as_ref().map_or(0.0, |g| g.size().x);
    let pad = if galley.is_some() { 12.0 } else { (p.height - icon_w) / 2.0 };
    let (rect, response) = ui.allocate_exact_size(vec2(pad * 2.0 + icon_w + gap + text_w, p.height), Sense::click());
    let fill = if p.on { pal.selected } else if response.hovered() && enabled { pal.hover } else { Color32::TRANSPARENT };
    let painter = ui.painter_at(rect.expand(1.0));
    painter.rect_filled(rect, CornerRadius::same(4), fill);
    let mut x = rect.left() + pad;
    if let Some(name) = p.icon
        && let Some(tex) = icon(ui.ctx(), name)
    {
        let r = egui::Rect::from_min_size(egui::pos2(x, rect.center().y - icon_w / 2.0), Vec2::splat(icon_w));
        painter.image(tex.id(), r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), ink);
        x += icon_w + gap;
    }
    if let Some(g) = galley {
        painter.galley(egui::pos2(x, rect.center().y - g.size().y / 2.0), g, ink);
    }
    response
}

/// A square icon button of `size` px (the header's panel toggles, the transport buttons).
#[expect(clippy::too_many_arguments, reason = "each look the header, transport and playhead buttons differ by")]
pub fn icon_button(ui: &mut egui::Ui, name: &str, size: Vec2, icon_size: f32, fill: Color32, on_fill: Color32, on: bool, ink: Color32) -> egui::Response {
    let pal = crate::theme::palette();
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let enabled = ui.is_enabled();
    let bg = if on { on_fill } else if response.hovered() && enabled { pal.hover } else { fill };
    ui.painter().rect_filled(rect, CornerRadius::same(5), bg);
    if let Some(tex) = icon(ui.ctx(), name) {
        let r = egui::Rect::from_center_size(rect.center(), Vec2::splat(icon_size));
        ui.painter().image(tex.id(), r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), if enabled { ink } else { pal.disabled });
    }
    response
}

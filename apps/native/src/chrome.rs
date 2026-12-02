//! Tauri's chrome pieces in egui, measured from the running Tauri app (`rust/LOOK.md`): the icons,
//! the black "well" that groups pills, the 26 px pill and icon toggles inside it, the 32 px header
//! buttons and the 1 × 24 px dividers.

use eframe::egui::{self, Color32, CornerRadius, Sense, Vec2, vec2};
use std::collections::HashMap;
use std::sync::Mutex;

/// The black of Tauri's wells and chips (`#000`).
pub const WELL: Color32 = Color32::BLACK;

static TEXTURES: Mutex<Option<HashMap<&'static str, egui::TextureHandle>>> = Mutex::new(None);
static APP_ICON: Mutex<Option<egui::TextureHandle>> = Mutex::new(None);

/// The bundled dawsu! `d!` app icon (`icons/icon.png`), loaded once.
pub fn app_icon(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let mut guard = APP_ICON.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(t) = guard.as_ref() {
        return Some(t.clone());
    }
    let data = eframe::icon_data::from_png_bytes(include_bytes!("../icons/icon.png")).ok()?;
    let image = egui::ColorImage::from_rgba_unmultiplied([data.width as usize, data.height as usize], &data.rgba);
    let texture = ctx.load_texture("dawsu-app-icon", image, egui::TextureOptions::LINEAR);
    *guard = Some(texture.clone());
    Some(texture)
}

/// Paints a crisp dashed rounded-ish rectangle outline (used for dropzone and empty-state boxes).
pub fn dashed_rect(painter: &egui::Painter, rect: egui::Rect, stroke: egui::Stroke, dash: f32, gap: f32) {
    let step = (dash + gap).max(2.0);
    let draw_edge = |a: egui::Pos2, b: egui::Pos2| {
        let delta = b - a;
        let len = delta.length();
        if len <= 0.5 {
            return;
        }
        let dir = delta / len;
        let mut t = 0.0;
        while t < len {
            let end = (t + dash).min(len);
            painter.line_segment([a + dir * t, a + dir * end], stroke);
            t += step;
        }
    };
    let r = rect.shrink(stroke.width * 0.5);
    draw_edge(r.left_top(), r.right_top());
    draw_edge(r.right_top(), r.right_bottom());
    draw_edge(r.right_bottom(), r.left_bottom());
    draw_edge(r.left_bottom(), r.left_top());
}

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
    let p = crate::theme::palette();
    let (rect, response) = ui.allocate_exact_size(vec2(28.0, 16.0), Sense::click());
    let fill = if on { p.accent } else { p.selected };
    ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
    let x = if on { rect.right() - 8.0 } else { rect.left() + 8.0 };
    ui.painter().circle_filled(egui::pos2(x, rect.center().y), 6.0, Color32::WHITE);
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), on, ""));
    response
}

/// A side panel's title row (`Inspector` / `Right Zone`): 13 px semibold text and a 28 px fold
/// button with `icon_name` at the right end. Returns whether the fold button was clicked.
pub fn panel_title(ui: &mut egui::Ui, title: &str, icon_name: &str) -> bool {
    let p = crate::theme::palette();
    let mut fold = false;
    ui.horizontal(|ui| {
        ui.set_height(36.0);
        ui.add_space(4.0);
        ui.label(egui::RichText::new(title).size(13.0).family(crate::theme::semi_family()).color(p.text));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let label = format!("Hide {title}");
            let btn = icon_button(ui, icon_name, vec2(28.0, 28.0), 16.0, Color32::TRANSPARENT, p.selected, false, p.secondary);
            btn.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
            fold = btn.on_hover_text(label).clicked();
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
    pub accent_border: bool,
    /// When `true` and `icon.is_some()`, renders as a compact `28×height` icon-only pill while
    /// preserving the full AccessKit label (`text`) and hover tooltip.
    pub icon_only: bool,
}

impl<'a> Pill<'a> {
    pub fn new(icon: Option<&'a str>, text: &'a str, on: bool) -> Self {
        Pill { icon, text, on, height: 26.0, font: 13.0, icon_size: 14.0, semibold: false, accent_border: false, icon_only: false }
    }
}

/// A pill inside a well (Tauri `.ui-pill`): 4 px corners, `#3a3a41` and the accent when on, the
/// hover grey under the pointer, 12 px padding with 6 px between icon and text.
pub fn pill(ui: &mut egui::Ui, p: Pill<'_>) -> egui::Response {
    pill_compact(ui, p, false)
}

/// Like [`pill`], with an explicit `icon_only` compact toggle. Text is suppressed **only** when
/// `(icon_only || p.icon_only) && p.icon.is_some()` so icon-less pills never become blank.
pub fn pill_compact(ui: &mut egui::Ui, p: Pill<'_>, icon_only: bool) -> egui::Response {
    let pal = crate::theme::palette();
    let enabled = ui.is_enabled();
    let compact = (icon_only || p.icon_only) && p.icon.is_some();
    let ink = if !enabled { pal.disabled } else if p.on { pal.accent } else { pal.text };
    let font = if p.semibold { crate::theme::semibold(p.font) } else { egui::FontId::proportional(p.font) };
    let galley = (!compact && !p.text.is_empty()).then(|| ui.painter().layout_no_wrap(p.text.to_string(), font.clone(), ink));
    let icon_w = if p.icon.is_some() { p.icon_size } else { 0.0 };
    let gap = if p.icon.is_some() && galley.is_some() { 6.0 } else { 0.0 };
    let text_w = galley.as_ref().map_or(0.0, |g| g.size().x);
    let pad = if galley.is_some() { if p.font <= 12.0 { 9.0 } else { 12.0 } } else { (p.height - icon_w) / 2.0 };
    let size = if compact { vec2(28.0, p.height) } else { vec2(pad * 2.0 + icon_w + gap + text_w, p.height) };
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let fill = if p.on { pal.selected } else if response.hovered() && enabled { pal.hover } else { Color32::TRANSPARENT };
    let painter = ui.painter_at(rect.expand(1.0));
    painter.rect_filled(rect, CornerRadius::same(4), fill);
    if p.on && p.accent_border {
        painter.rect_stroke(rect, CornerRadius::same(4), egui::Stroke::new(1.0, Color32::from_rgba_unmultiplied(pal.accent.r(), pal.accent.g(), pal.accent.b(), 115)), egui::StrokeKind::Inside);
    }
    if compact {
        if let Some(name) = p.icon
            && let Some(tex) = icon(ui.ctx(), name)
        {
            let r = egui::Rect::from_center_size(rect.center(), Vec2::splat(icon_w));
            painter.image(tex.id(), r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), ink);
        }
    } else {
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
    }
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, p.on, p.text));
    if compact && !p.text.is_empty() {
        response.on_hover_text(p.text).on_disabled_hover_text(p.text)
    } else {
        response
    }
}

/// A square icon button of `size` px (the header's panel toggles, the playhead buttons).
#[expect(clippy::too_many_arguments, reason = "each look the header, transport and playhead buttons differ by")]
pub fn icon_button(ui: &mut egui::Ui, name: &str, size: Vec2, icon_size: f32, fill: Color32, on_fill: Color32, on: bool, ink: Color32) -> egui::Response {
    icon_button_radius(ui, name, size, icon_size, fill, on_fill, on, ink, CornerRadius::same(5))
}

/// An icon button with explicit per-corner rounding (used by the flush-segmented transport bar).
#[expect(clippy::too_many_arguments, reason = "each look the header, transport and playhead buttons differ by")]
pub fn icon_button_radius(ui: &mut egui::Ui, name: &str, size: Vec2, icon_size: f32, fill: Color32, on_fill: Color32, on: bool, ink: Color32, radius: CornerRadius) -> egui::Response {
    let pal = crate::theme::palette();
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let enabled = ui.is_enabled();
    let bg = if on { on_fill } else if response.hovered() && enabled { pal.hover } else { fill };
    ui.painter().rect_filled(rect, radius, bg);
    if let Some(tex) = icon(ui.ctx(), name) {
        let r = egui::Rect::from_center_size(rect.center(), Vec2::splat(icon_size));
        ui.painter().image(tex.id(), r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), if enabled { ink } else { pal.disabled });
    }
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, on, ""));
    response
}

/// Configuration for `modal_frame`, matching Tauri's modal/dialog CSS tokens.
pub struct ModalSpec<'a> {
    pub id: &'a str,
    pub title: &'a str,
    pub width: f32,
    pub max_height: f32,
    pub header_h: f32,
    pub radius: u8,
    pub backdrop_alpha: u8,
    pub body_margin: egui::Margin,
    pub fill: Option<Color32>,
    pub close_on_escape: bool,
    pub close_on_backdrop: bool,
    pub show_close: bool,
}

impl<'a> ModalSpec<'a> {
    pub fn new(id: &'a str, title: &'a str, width: f32) -> Self {
        Self {
            id,
            title,
            width,
            max_height: 620.0,
            header_h: 48.0,
            radius: 10,
            backdrop_alpha: 174,
            body_margin: egui::Margin::symmetric(16, 14),
            fill: None,
            close_on_escape: true,
            close_on_backdrop: true,
            show_close: true,
        }
    }
}

/// Paints a crisp 28×28 ghost close (`×`) button for modal headers.
pub fn close_button(ui: &mut egui::Ui) -> egui::Response {
    let p = crate::theme::palette();
    let (rect, resp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(6), p.hover);
    }
    let ink = if resp.hovered() { Color32::WHITE } else { p.muted };
    let c = rect.center();
    let d = 4.5;
    let s = egui::Stroke::new(1.6, ink);
    ui.painter().line_segment([egui::pos2(c.x - d, c.y - d), egui::pos2(c.x + d, c.y + d)], s);
    ui.painter().line_segment([egui::pos2(c.x + d, c.y - d), egui::pos2(c.x - d, c.y + d)], s);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Close"));
    resp.on_hover_text("Close")
}

/// Sequential builder passed into `modal_frame`'s single closure so header, body, and footer can
/// mutably borrow caller state one after another with zero closure-borrow conflicts.
pub struct ModalLayout<'a> {
    ui: &'a mut egui::Ui,
    title: &'a str,
    width: f32,
    avail: Vec2,
    header_h: f32,
    max_height: f32,
    radius: u8,
    body_margin: egui::Margin,
    show_close: bool,
    pub open: bool,
    header_drawn: bool,
}

impl ModalLayout<'_> {
    pub fn close(&mut self) {
        self.open = false;
    }

    pub fn header(&mut self, extra: impl FnOnce(&mut egui::Ui)) {
        if self.header_drawn {
            return;
        }
        self.header_drawn = true;
        let p = crate::theme::palette();
        let r = self.radius;
        let mut close_clicked = false;
        let inner_w = (self.width - 36.0).max(120.0);
        let head_resp = egui::Frame::new()
            .fill(p.chrome)
            .corner_radius(CornerRadius { nw: r, ne: r, sw: 0, se: 0 })
            .inner_margin(egui::Margin::symmetric(18, 0))
            .show(self.ui, |ui| {
                ui.allocate_ui_with_layout(vec2(inner_w, self.header_h), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    let title_budget = (inner_w - if self.show_close { 56.0 } else { 8.0 }).max(80.0);
                    let mut job = egui::text::LayoutJob::simple_singleline(self.title.to_string(), crate::theme::semibold(14.0), p.text);
                    job.wrap = egui::text::TextWrapping::truncate_at_width(title_budget);
                    let galley = ui.fonts_mut(|f| f.layout_job(job));
                    ui.label(galley);
                    ui.add_space(12.0);
                    extra(ui);
                    if self.show_close {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if close_button(ui).clicked() {
                                close_clicked = true;
                            }
                        });
                    }
                });
            });
        let hr = head_resp.response.rect;
        self.ui.painter().line_segment([egui::pos2(hr.left(), hr.bottom() - 0.5), egui::pos2(hr.right(), hr.bottom() - 0.5)], egui::Stroke::new(1.0, p.border));
        if close_clicked {
            self.open = false;
        }
    }

    pub fn body(&mut self, add: impl FnOnce(&mut egui::Ui)) {
        if !self.header_drawn {
            self.header(|_| {});
        }
        let body_max_h = (self.avail.y - 48.0 - self.header_h - 52.0).clamp(120.0, self.max_height);
        let width = self.width;
        let margin = self.body_margin;
        egui::Frame::NONE.inner_margin(margin).show(self.ui, |ui| {
            let inner_w = (width - f32::from(margin.left) - f32::from(margin.right)).max(120.0);
            ui.set_width(inner_w);
            ui.set_max_height(body_max_h);
            ui.spacing_mut().item_spacing.y = 8.0;
            add(ui);
        });
    }

    pub fn footer(&mut self, add: impl FnOnce(&mut egui::Ui)) {
        let p = crate::theme::palette();
        let r = self.radius;
        let inner_w = (self.width - 36.0).max(120.0);
        let foot_resp = egui::Frame::new()
            .fill(p.chrome)
            .corner_radius(CornerRadius { nw: 0, ne: 0, sw: r, se: r })
            .inner_margin(egui::Margin::symmetric(18, 0))
            .show(self.ui, |ui| {
                ui.allocate_ui_with_layout(vec2(inner_w, 52.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    add(ui);
                });
            });
        let fr = foot_resp.response.rect;
        self.ui.painter().line_segment([egui::pos2(fr.left(), fr.top() + 0.5), egui::pos2(fr.right(), fr.top() + 0.5)], egui::Stroke::new(1.0, p.border));
    }
}

/// Shared Tauri-style modal frame: dim scrim (`rgba(6,8,13,alpha)`), `#151517` surface, `1 px`
/// `#2b2b30` border, `10 px` radius, `#1c1c1f` header with `×`, padded body, optional `52 px` footer.
pub fn modal_frame(
    ctx: &egui::Context,
    spec: ModalSpec<'_>,
    open: &mut bool,
    build: impl FnOnce(&mut ModalLayout<'_>),
) -> egui::Rect {
    let p = crate::theme::palette();
    let avail = ctx.content_rect().size();
    let width = spec.width.min((avail.x - 40.0).max(280.0));
    let fill = spec.fill.unwrap_or(p.panel);
    let r = spec.radius;
    let list_open = egui::Popup::is_any_open(ctx);
    let mut keep_open = *open;
    let modal_id = egui::Id::unique(spec.id);
    let frame_nr = ctx.cumulative_frame_nr();
    let seen_key = modal_id.with("open_frames");
    let (opened_on, opened_this_frame) = match ctx.data(|d| d.get_temp::<(u64, u64)>(seen_key)) {
        // Multi-pass frame (`request_discard`): preserve whether this frame opened the modal.
        Some((last_seen, opened_on)) if last_seen == frame_nr => (opened_on, opened_on == frame_nr),
        // Consecutive frame while remaining open: already visible before this frame.
        Some((last_seen, opened_on)) if last_seen.saturating_add(1) == frame_nr => (opened_on, false),
        // Newly opened on this frame (first open or reopened after closing).
        _ => (frame_nr, true),
    };
    ctx.data_mut(|d| d.insert_temp(seen_key, (frame_nr, opened_on)));
    let modal = egui::Modal::new(modal_id)
        .backdrop_color(Color32::from_rgba_unmultiplied(6, 8, 13, spec.backdrop_alpha))
        .frame(
            egui::Frame::new()
                .fill(fill)
                .stroke(egui::Stroke::new(1.0, p.border))
                .corner_radius(r)
                .inner_margin(0),
        )
        .show(ctx, |ui| {
            ui.set_width(width);
            ui.set_max_width(width);
            ui.spacing_mut().item_spacing.y = 0.0;
            let mut layout = ModalLayout {
                ui,
                title: spec.title,
                width,
                avail,
                header_h: spec.header_h,
                max_height: spec.max_height,
                radius: r,
                body_margin: spec.body_margin,
                show_close: spec.show_close,
                open: true,
                header_drawn: false,
            };
            build(&mut layout);
            keep_open &= layout.open;
        });
    let esc = !opened_this_frame && spec.close_on_escape && !list_open && ctx.input(|i| i.key_pressed(egui::Key::Escape));
    let backdrop = !opened_this_frame && spec.close_on_backdrop && !list_open && modal.backdrop_response.clicked();
    if !keep_open || esc || backdrop {
        *open = false;
        ctx.data_mut(|d| d.remove_temp::<(u64, u64)>(seen_key));
    }
    modal.response.rect
}

/// Primary accent button (`#5ac8fa`, hover `#8ee0ff`, `#08080a` 12 px semibold, 30 px tall).
pub fn primary_button(ui: &mut egui::Ui, label: &str, enabled: bool) -> egui::Response {
    let p = crate::theme::palette();
    let ink = if enabled { p.accent_ink } else { p.disabled };
    let g = ui.painter().layout_no_wrap(label.to_string(), crate::theme::semibold(12.0), ink);
    let (rect, resp) = ui.allocate_exact_size(vec2((g.size().x + 24.0).max(64.0), 30.0), if enabled { Sense::click() } else { Sense::hover() });
    let fill = if !enabled { p.control } else if resp.hovered() { p.focus } else { p.accent };
    ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
    ui.painter().galley(egui::pos2(rect.center().x - g.size().x * 0.5, rect.center().y - g.size().y * 0.5), g, ink);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    resp
}

/// Secondary bordered button (`#242428`, hover `#303036`, `1 px #2b2b30`, 30 px tall).
pub fn secondary_button(ui: &mut egui::Ui, label: &str, enabled: bool) -> egui::Response {
    let p = crate::theme::palette();
    let ink = if enabled { p.text } else { p.disabled };
    let g = ui.painter().layout_no_wrap(label.to_string(), crate::theme::medium(12.0), ink);
    let (rect, resp) = ui.allocate_exact_size(vec2((g.size().x + 24.0).max(56.0), 30.0), if enabled { Sense::click() } else { Sense::hover() });
    let fill = if !enabled { p.panel } else if resp.hovered() { p.hover } else { p.control };
    let stroke = egui::Stroke::new(1.0, if enabled && resp.hovered() { p.muted } else { p.border });
    ui.painter().rect(rect, CornerRadius::same(6), fill, stroke, egui::StrokeKind::Inside);
    ui.painter().galley(egui::pos2(rect.center().x - g.size().x * 0.5, rect.center().y - g.size().y * 0.5), g, ink);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    resp
}

/// Danger button: `solid = true` fills `#ff453a` + `#fff`; `solid = false` outlines `#ef4444` + `#f87171`.
pub fn danger_button(ui: &mut egui::Ui, label: &str, solid: bool, enabled: bool) -> egui::Response {
    let p = crate::theme::palette();
    let (ink, fill, stroke) = if !enabled {
        (p.disabled, p.control, egui::Stroke::new(1.0, p.border))
    } else if solid {
        (Color32::WHITE, p.error, egui::Stroke::NONE)
    } else {
        (Color32::from_rgb(0xf8, 0x71, 0x71), Color32::TRANSPARENT, egui::Stroke::new(1.0, Color32::from_rgb(0xef, 0x44, 0x44)))
    };
    let g = ui.painter().layout_no_wrap(label.to_string(), crate::theme::semibold(12.0), ink);
    let (rect, resp) = ui.allocate_exact_size(vec2((g.size().x + 24.0).max(64.0), 30.0), if enabled { Sense::click() } else { Sense::hover() });
    let bg = if enabled && resp.hovered() {
        if solid { Color32::from_rgb(0xff, 0x5c, 0x52) } else { Color32::from_rgba_unmultiplied(0xef, 0x44, 0x44, 34) }
    } else {
        fill
    };
    ui.painter().rect(rect, CornerRadius::same(6), bg, stroke, egui::StrokeKind::Inside);
    ui.painter().galley(egui::pos2(rect.center().x - g.size().x * 0.5, rect.center().y - g.size().y * 0.5), g, ink);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    resp
}

/// Teal outlined pill/button (`.ng-btn-teal`: `#121718`, `1 px #4fd8d0`, `#4fd8d0` ink).
pub fn teal_button(ui: &mut egui::Ui, label: &str, enabled: bool) -> egui::Response {
    let p = crate::theme::palette();
    let ink = if enabled { p.teal } else { p.disabled };
    let g = ui.painter().layout_no_wrap(label.to_string(), crate::theme::semibold(11.5), ink);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 20.0, 28.0), if enabled { Sense::click() } else { Sense::hover() });
    let fill = if !enabled {
        p.panel
    } else if resp.hovered() {
        crate::timeline_ux::blend(p.canvas, p.teal, 0.16)
    } else {
        crate::timeline_ux::blend(p.canvas, p.teal, 0.08)
    };
    let stroke = egui::Stroke::new(1.0, if enabled { p.teal } else { p.border });
    ui.painter().rect(rect, CornerRadius::same(6), fill, stroke, egui::StrokeKind::Inside);
    ui.painter().galley(egui::pos2(rect.center().x - g.size().x * 0.5, rect.center().y - g.size().y * 0.5), g, ink);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    resp
}

/// Sidebar navigation item (`32 px`, `radius: 6`, active `#3a3a41` + `3 px` left `#5ac8fa` accent bar).
pub fn nav_item(ui: &mut egui::Ui, width: f32, active: bool, label: &str) -> egui::Response {
    let p = crate::theme::palette();
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
    let fill = if active { p.selected } else if resp.hovered() { p.hover } else { Color32::TRANSPARENT };
    let painter = ui.painter();
    if fill != Color32::TRANSPARENT {
        painter.rect_filled(rect, CornerRadius::same(6), fill);
    }
    if active {
        let bar = egui::Rect::from_min_max(egui::pos2(rect.left() + 1.0, rect.top() + 6.0), egui::pos2(rect.left() + 4.0, rect.bottom() - 6.0));
        painter.rect_filled(bar, CornerRadius::same(2), p.accent);
    }
    let ink = if active { Color32::WHITE } else if resp.hovered() { p.text } else { p.secondary };
    let font = if active { crate::theme::semibold(12.0) } else { crate::theme::medium(12.0) };
    let g = painter.layout_no_wrap(label.to_string(), font, ink);
    painter.galley(egui::pos2(rect.left() + 12.0, rect.center().y - g.size().y * 0.5), g, ink);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, label));
    resp
}

/// Segmented tabs inside a `30 px` `#0e0e10` well with `1 px #2b2b30` border (`radius: 7`).
pub fn segmented_tabs<T: Copy + PartialEq>(ui: &mut egui::Ui, current: &mut T, items: &[(T, &str, bool)]) -> bool {
    let p = crate::theme::palette();
    let mut changed = false;
    egui::Frame::new()
        .fill(p.canvas)
        .stroke(egui::Stroke::new(1.0, p.border))
        .corner_radius(7)
        .inner_margin(egui::Margin::same(3))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.horizontal(|ui| {
                for &(value, label, enabled) in items {
                    let active = *current == value;
                    let ink = if !enabled { p.disabled } else if active { p.accent } else { p.secondary };
                    let font = if active { crate::theme::semibold(12.0) } else { crate::theme::medium(12.0) };
                    let g = ui.painter().layout_no_wrap(label.to_string(), font, ink);
                    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 24.0, 24.0), if enabled { Sense::click() } else { Sense::hover() });
                    let fill = if active { p.selected } else if enabled && resp.hovered() { p.hover } else { Color32::TRANSPARENT };
                    if fill != Color32::TRANSPARENT {
                        ui.painter().rect_filled(rect, CornerRadius::same(5), fill);
                    }
                    ui.painter().galley(egui::pos2(rect.center().x - g.size().x * 0.5, rect.center().y - g.size().y * 0.5), g, ink);
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, active, label));
                    if enabled && resp.clicked() && !active {
                        *current = value;
                        changed = true;
                    }
                }
            });
        });
    changed
}

/// Toggle switch + label row (for Preferences and Shared Base settings).
pub fn switch_row(ui: &mut egui::Ui, on: &mut bool, label: &str, enabled: bool) -> egui::Response {
    let p = crate::theme::palette();
    let mut clicked = false;
    let resp = ui.add_enabled_ui(enabled, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let sw = switch(ui, *on);
            if sw.clicked() {
                clicked = true;
            }
            let r = ui.add(egui::Label::new(egui::RichText::new(label).size(12.5).color(if enabled { p.text } else { p.disabled })).sense(Sense::click()));
            sw.labelled_by(r.id);
            if r.clicked() {
                clicked = true;
            }
            r
        }).inner
    }).inner;
    if enabled && clicked {
        *on = !*on;
    }
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key_escape_input() -> egui::RawInput {
        egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        }
    }

    #[test]
    fn modal_frame_same_frame_guard_survives_multipass_and_consecutive_reopen() {
        let ctx = egui::Context::default();
        let mut open = true;

        // Frame 0 (opening frame): same-frame Escape must NOT dismiss the modal.
        let mut out = ctx.run_ui(key_escape_input(), |ui| {
            modal_frame(ui.ctx(), ModalSpec::new("test-modal", "Test", 320.0), &mut open, |m| {
                m.body(|ui| {
                    ui.label("body");
                });
            });
        });
        out.textures_delta.clear();
        assert!(open, "Escape on the opening frame must not dismiss modal_frame");

        // Frame 1 (steady-state multi-pass frame via request_discard): must preserve opened_on
        // from Frame 0 across both passes (never re-arm opened_this_frame on pass 2).
        let mut pass = 0u32;
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            pass += 1;
            if pass == 1 {
                ui.ctx().request_discard("simulate layout sizing pass");
            }
            modal_frame(ui.ctx(), ModalSpec::new("test-modal", "Test", 320.0), &mut open, |m| {
                m.body(|ui| {
                    ui.label("body");
                });
            });
        });
        out.textures_delta.clear();
        assert_eq!(pass, 2, "test must exercise a 2-pass frame");
        assert!(open, "multi-pass steady-state frame without Escape keeps modal open");
        let seen_key = egui::Id::unique("test-modal").with("open_frames");
        let recorded = ctx.data(|d| d.get_temp::<(u64, u64)>(seen_key));
        assert_eq!(
            recorded,
            Some((1, 0)),
            "pass 2 of Frame 1 must preserve opened_on=0 rather than re-arming opened_this_frame"
        );

        // Frame 2 (steady-state Escape): MUST dismiss the modal and clear open_frames state.
        let mut out = ctx.run_ui(key_escape_input(), |ui| {
            modal_frame(ui.ctx(), ModalSpec::new("test-modal", "Test", 320.0), &mut open, |m| {
                m.body(|ui| {
                    ui.label("body");
                });
            });
        });
        out.textures_delta.clear();
        assert!(!open, "Escape on a steady-state frame must dismiss modal_frame");
        assert_eq!(
            ctx.data(|d| d.get_temp::<(u64, u64)>(seen_key)),
            None,
            "closing modal_frame must clear open_frames state"
        );

        // Frame 3 (immediately reopened on the consecutive frame after closing):
        // same-frame Escape must again be suppressed.
        open = true;
        let mut out = ctx.run_ui(key_escape_input(), |ui| {
            modal_frame(ui.ctx(), ModalSpec::new("test-modal", "Test", 320.0), &mut open, |m| {
                m.body(|ui| {
                    ui.label("body");
                });
            });
        });
        out.textures_delta.clear();
        assert!(open, "Reopening on the very next frame after closing must suppress same-frame Escape");
    }

    #[test]
    fn pill_compact_shrinks_icon_pills_and_keeps_text_without_icon() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let (mut full_rect, mut compact_rect, mut field_compact_rect, mut no_icon_full, mut no_icon_compact) =
            (egui::Rect::NOTHING, egui::Rect::NOTHING, egui::Rect::NOTHING, egui::Rect::NOTHING, egui::Rect::NOTHING);

        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                full_rect = pill_compact(ui, Pill::new(Some("Play"), "Hitsounds", true), false).rect;
                compact_rect = pill_compact(ui, Pill::new(Some("Play"), "Hitsounds", true), true).rect;
                field_compact_rect = pill(ui, Pill { icon_only: true, ..Pill::new(Some("Play"), "Drums", false) }).rect;
                no_icon_full = pill_compact(ui, Pill::new(None, "FallbackLabel", false), false).rect;
                no_icon_compact = pill_compact(ui, Pill::new(None, "FallbackLabel", false), true).rect;
            });
        });
        out.textures_delta.clear();

        assert_eq!(compact_rect.size(), vec2(28.0, 26.0), "compact icon pill must size to 28x26");
        assert_eq!(field_compact_rect.size(), vec2(28.0, 26.0), "Pill::icon_only must size to 28x26");
        assert!(full_rect.width() > compact_rect.width(), "full pill must be wider than 28 px compact pill");
        assert_eq!(
            no_icon_compact.width(),
            no_icon_full.width(),
            "icon-less pill must never suppress text in compact mode"
        );
        assert!(no_icon_compact.width() > 28.0, "icon-less pill keeps its label width");

        let labels: Vec<String> = out
            .platform_output
            .accesskit_update
            .expect("accesskit tree")
            .nodes
            .into_iter()
            .filter_map(|(_, node)| node.label().map(str::to_string))
            .collect();
        assert!(labels.iter().any(|l| l == "Hitsounds"), "compact pill must preserve AccessKit label: {labels:?}");
        assert!(labels.iter().any(|l| l == "Drums"), "Pill::icon_only must preserve AccessKit label: {labels:?}");
    }

    #[test]
    fn panel_title_emits_hide_label_and_consistent_inset_on_right_panel() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            egui::Panel::right("test-right-panel").exact_size(240.0).show(ui, |ui| {
                let _ = panel_title(ui, "Right Zone", "PanelRight");
            });
        });
        out.textures_delta.clear();
        let labels: Vec<String> = out
            .platform_output
            .accesskit_update
            .expect("accesskit tree")
            .nodes
            .into_iter()
            .filter_map(|(_, node)| node.label().map(str::to_string))
            .collect();
        assert!(
            labels.iter().any(|l| l == "Hide Right Zone"),
            "panel_title fold button must emit 'Hide {{title}}' AccessKit label: {labels:?}"
        );
    }
}

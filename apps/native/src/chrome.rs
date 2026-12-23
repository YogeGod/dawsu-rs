//! Tauri's chrome pieces in egui, measured from the running Tauri app (`rust/LOOK.md`): the icons,
//! the black "well" that groups pills, the 26 px pill and icon toggles inside it, the 32 px header
//! buttons and the 1 × 24 px dividers.

use eframe::egui::{self, Color32, CornerRadius, Sense, Vec2, vec2};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

static WINDOW_ICON: OnceLock<Option<Arc<egui::IconData>>> = OnceLock::new();

/// Decoded window/dock icon (`icons/icon.png`), cached once per process for OS viewports.
pub(crate) fn window_icon() -> Option<Arc<egui::IconData>> {
    WINDOW_ICON.get_or_init(|| eframe::icon_data::from_png_bytes(include_bytes!("../icons/icon.png")).ok().map(Arc::new)).clone()
}

/// Inset control groups follow the current scheme.
pub fn well_fill() -> Color32 {
    crate::theme::palette().canvas
}

/// The icon textures live in each egui Context's own temp data: a texture id only means
/// something in the Context that made it, so a second Context (a test harness) loads its own.
type IconTextures = HashMap<&'static str, egui::TextureHandle>;

fn icon_textures_id() -> egui::Id {
    egui::Id::unique("chrome-icon-textures")
}

fn app_icon_id() -> egui::Id {
    egui::Id::unique("chrome-app-icon")
}

/// The bundled dawsu! app icon (`icons/icon.png`), loaded once per egui Context.
pub fn app_icon(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(app_icon_id())) {
        return Some(t);
    }
    let data = window_icon()?;
    let image = egui::ColorImage::from_rgba_unmultiplied([data.width as usize, data.height as usize], &data.rgba);
    // Loaded outside `data_mut`: `load_texture` takes the Context's own lock.
    let texture = ctx.load_texture("dawsu-app-icon", image, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(app_icon_id(), texture.clone()));
    Some(texture)
}

/// Paints a filled and/or inside-stroked continuous-corner squircle (superellipse corners).
pub fn squircle(painter: &egui::Painter, rect: egui::Rect, radius: CornerRadius, fill: Color32, stroke: egui::Stroke) {
    let has_stroke = stroke.width > 0.0 && stroke.color != Color32::TRANSPARENT;
    if fill == Color32::TRANSPARENT && !has_stroke {
        return;
    }
    let inset = if has_stroke { stroke.width * 0.5 } else { 0.0 };
    let inner = rect.shrink(inset);
    if !inner.is_positive() {
        return;
    }
    let points = squircle_points(inner, radius, inset);
    painter.add(egui::epaint::PathShape::convex_polygon(points, fill, if has_stroke { stroke } else { egui::Stroke::NONE }));
}

/// Paints a filled squircle.
pub fn squircle_filled(painter: &egui::Painter, rect: egui::Rect, radius: CornerRadius, fill: Color32) {
    squircle(painter, rect, radius, fill, egui::Stroke::NONE);
}

/// Paints an inside-stroked squircle outline.
pub fn squircle_stroke(painter: &egui::Painter, rect: egui::Rect, radius: CornerRadius, stroke: egui::Stroke) {
    squircle(painter, rect, radius, Color32::TRANSPARENT, stroke);
}

/// Clockwise polygon vertices for a continuous-corner squircle inside `rect`.
fn squircle_points(rect: egui::Rect, radius: CornerRadius, inset: f32) -> Vec<egui::Pos2> {
    const EXP: f32 = 2.0 / 3.6;
    const EXTENT: f32 = 1.55;
    const SEGMENTS: usize = 8;
    let max_e = (rect.width() * 0.5).min(rect.height() * 0.5);
    let corner_e = |r: u8| -> f32 { if r == 0 { 0.0 } else { ((f32::from(r) - inset).max(0.0) * EXTENT).min(max_e) } };
    let mut pts = Vec::with_capacity(4 * (SEGMENTS + 1));
    let mut push = |p: egui::Pos2| {
        if pts.last().is_none_or(|prev: &egui::Pos2| prev.distance_sq(p) > 1e-4) {
            pts.push(p);
        }
    };
    let add_corner = |push: &mut dyn FnMut(egui::Pos2), e: f32, sharp: egui::Pos2, pivot: egui::Pos2, map: &dyn Fn(f32, f32) -> egui::Pos2| {
        if e <= 0.05 {
            push(sharp);
            return;
        }
        for i in 0..=SEGMENTS {
            let theta = std::f32::consts::FRAC_PI_2 * (i as f32 / SEGMENTS as f32);
            let s = theta.sin().max(0.0).powf(EXP) * e;
            let c = theta.cos().max(0.0).powf(EXP) * e;
            let off = map(c, s);
            push(egui::pos2(pivot.x + off.x, pivot.y + off.y));
        }
    };
    let ne = corner_e(radius.ne);
    add_corner(&mut push, ne, rect.right_top(), egui::pos2(rect.right() - ne, rect.top() + ne), &|c, s| egui::pos2(s, -c));
    let se = corner_e(radius.se);
    add_corner(&mut push, se, rect.right_bottom(), egui::pos2(rect.right() - se, rect.bottom() - se), &|c, s| egui::pos2(c, s));
    let sw = corner_e(radius.sw);
    add_corner(&mut push, sw, rect.left_bottom(), egui::pos2(rect.left() + sw, rect.bottom() - sw), &|c, s| egui::pos2(-s, c));
    let nw = corner_e(radius.nw);
    add_corner(&mut push, nw, rect.left_top(), egui::pos2(rect.left() + nw, rect.top() + nw), &|c, s| egui::pos2(-c, -s));
    if pts.len() > 2 && pts.first().unwrap().distance_sq(*pts.last().unwrap()) <= 1e-4 {
        pts.pop();
    }
    pts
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

mod glyph;
pub(crate) use glyph::draw;

/// An icon by its Tauri name (`Play`, `MousePointer2`), loaded once per egui Context.
pub fn icon(ctx: &egui::Context, name: &str) -> Option<egui::TextureHandle> {
    // `get_temp` would clone the whole map; the mutable borrow clones only the one handle.
    if let Some(t) = ctx.data_mut(|d| d.get_temp_mut_or_default::<IconTextures>(icon_textures_id()).get(name).cloned()) {
        return Some(t);
    }
    let (key, bytes) = crate::icon_data::ICONS.iter().find(|(n, _)| *n == name)?;
    let data = eframe::icon_data::from_png_bytes(bytes).ok()?;
    let image = egui::ColorImage::from_rgba_unmultiplied([data.width as usize, data.height as usize], &data.rgba);
    // Loaded outside `data_mut`: `load_texture` takes the Context's own lock.
    let texture = ctx.load_texture(format!("icon-{key}"), image, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.get_temp_mut_or_default::<IconTextures>(icon_textures_id()).insert(key, texture.clone()));
    Some(texture)
}

/// A small-radius well of `height` px holding a row of pills (Tauri `.ui-well`).
pub fn well<R>(ui: &mut egui::Ui, height: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(well_fill())
        .corner_radius(crate::theme::RADIUS_SMALL)
        .inner_margin(egui::Margin::symmetric(3, 3))
        .show(ui, |ui| {
            ui.set_height(height - 6.0);
            ui.spacing_mut().item_spacing.x = crate::theme::CONTROL_GAP;
            ui.horizontal_centered(add).inner
        })
        .inner
}

/// Tauri's toggle switch (an `input[type=checkbox]` styled as a switch): 28 × 16, grey off, the
/// light accent on, with a white knob.
pub fn switch(ui: &mut egui::Ui, on: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(28.0, 16.0), Sense::click());
    paint_switch(ui.painter(), rect, on, true);
    crate::controls::focus_ring(ui, rect.expand(2.), &response);
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), on, ""));
    response
}

pub(crate) fn paint_switch(painter: &egui::Painter, rect: egui::Rect, on: bool, enabled: bool) {
    let p = crate::theme::palette();
    let fill = if on { p.accent } else { p.selected };
    painter.rect_filled(rect, crate::theme::radius_round(rect), if enabled { fill } else { fill.gamma_multiply(0.45) });
    let x = if on { rect.right() - 8.0 } else { rect.left() + 8.0 };
    painter.circle_filled(egui::pos2(x, rect.center().y), 6.0, if enabled { Color32::WHITE } else { p.muted });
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
    /// Lit like the tools while it is on (`ribbon::active_face`).
    pub lit: bool,
    /// When `true` and `icon.is_some()`, renders as a compact `28×height` icon-only pill while
    /// preserving the full AccessKit label (`text`) and hover tooltip.
    pub icon_only: bool,
}

impl<'a> Pill<'a> {
    pub fn new(icon: Option<&'a str>, text: &'a str, on: bool) -> Self {
        Pill { icon, text, on, height: 26.0, font: 13.0, icon_size: 14.0, semibold: false, lit: false, icon_only: false }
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
    let (lit_fill, lit_edge, lit_ink) = crate::ribbon::active_face(&pal);
    let ink = if !enabled {
        crate::theme::off_ink(ui)
    } else if p.on && p.lit {
        lit_ink
    } else if p.on {
        pal.accent_text_on(pal.selected)
    } else {
        pal.text
    };
    let font = if p.semibold { crate::theme::semibold(p.font) } else { egui::FontId::proportional(p.font) };
    let galley = (!compact && !p.text.is_empty()).then(|| ui.painter().layout_no_wrap(p.text.to_string(), font.clone(), ink));
    let icon_w = if p.icon.is_some() { p.icon_size } else { 0.0 };
    let gap = if p.icon.is_some() && galley.is_some() { 6.0 } else { 0.0 };
    let text_w = galley.as_ref().map_or(0.0, |g| g.size().x);
    let pad = if galley.is_some() { if p.font <= 12.0 { 9.0 } else { 12.0 } } else { (p.height - icon_w) / 2.0 };
    let compact_w = if p.icon_size <= 13.0 { 25.0 } else { 28.0 };
    let size = if compact { vec2(compact_w, p.height) } else { vec2(pad * 2.0 + icon_w + gap + text_w, p.height) };
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let fill = if p.on {
        if p.lit { lit_fill } else { pal.selected }
    } else if response.hovered() && enabled {
        pal.hover
    } else {
        Color32::TRANSPARENT
    };
    let painter = ui.painter_at(rect.expand(1.0));
    squircle_filled(&painter, rect, crate::theme::CONTROL, fill);
    if p.on && p.lit {
        squircle_stroke(&painter, rect, crate::theme::CONTROL, lit_edge);
    }
    let mut x = if compact { rect.center().x - icon_w / 2.0 } else { rect.left() + pad };
    if let Some(name) = p.icon {
        draw(ui, name, egui::pos2(x + icon_w / 2., rect.center().y), icon_w, ink);
        x += icon_w + gap;
    }
    if p.text == "▾" {
        chevron(&painter, egui::pos2(x + text_w * 0.5, rect.center().y), true, ink);
    } else if let Some(g) = galley {
        painter.galley(egui::pos2(x, rect.center().y - g.size().y / 2.0), g, ink);
    }
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, p.on, p.text));
    response
}

/// Draw direction indicators without relying on symbol coverage in the UI font.
pub fn chevron(painter: &egui::Painter, c: egui::Pos2, down: bool, ink: Color32) {
    crate::controls::paint_arrow(painter, c, if down { crate::controls::Way::Down } else { crate::controls::Way::Right }, ink);
}
/// A square icon button of `size` px (the header's panel toggles, the playhead buttons).
#[expect(clippy::too_many_arguments, reason = "each look the header, transport and playhead buttons differ by")]
pub fn icon_button(ui: &mut egui::Ui, name: &str, size: Vec2, icon_size: f32, fill: Color32, on_fill: Color32, on: bool, ink: Color32) -> egui::Response {
    icon_button_radius(ui, name, size, icon_size, fill, on_fill, on, ink, CornerRadius::same(crate::theme::RADIUS_SMALL))
}

/// An icon button with explicit per-corner rounding (used by the flush-segmented transport bar).
#[expect(clippy::too_many_arguments, reason = "each look the header, transport and playhead buttons differ by")]
pub fn icon_button_radius(
    ui: &mut egui::Ui,
    name: &str,
    size: Vec2,
    icon_size: f32,
    fill: Color32,
    on_fill: Color32,
    on: bool,
    ink: Color32,
    radius: CornerRadius,
) -> egui::Response {
    let pal = crate::theme::palette();
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let enabled = ui.is_enabled();
    // Every state keeps the button's own rect (owner, 2026-12-13: a lit transport button stood out
    // past the well): the base fill takes `radius`, and lit or hovered only adds a fill inset 2 px
    // inside it, with the small radius. No stroke, no expansion.
    squircle_filled(ui.painter(), rect, radius, fill);
    let lit = if on {
        Some(on_fill)
    } else if response.hovered() && enabled {
        Some(pal.hover)
    } else {
        None
    };
    if let Some(lit) = lit {
        squircle_filled(ui.painter(), rect.shrink(2.0), crate::theme::CONTROL, lit);
    }
    draw(ui, name, rect.center(), icon_size, if enabled { ink } else { crate::theme::off_ink(ui) });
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
    pub body_margin: egui::Margin,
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
            body_margin: egui::Margin::symmetric(16, 14),
            close_on_escape: true,
            close_on_backdrop: true,
            show_close: true,
        }
    }
}

/// The width and height of the X that closes something.
pub const CLOSE: f32 = 28.;

/// The 28×28 X of a window header.
pub fn close_button(ui: &mut egui::Ui) -> egui::Response {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(CLOSE), Sense::hover());
    close_at(ui, rect, Sense::click(), "Close", "Close")
}

/// The same X in the top right corner of a popup or message, level with its first line. `margin` is
/// the space the frame keeps around its contents, so the X takes no height of its own. A title on
/// the same line ends [`corner_room`] before the edge.
pub fn corner_close(ui: &mut egui::Ui, margin: f32, name: &str, tip: &str) -> egui::Response {
    let corner = ui.max_rect().right_top() + vec2(margin - corner_gap(margin), corner_gap(margin) - margin);
    close_at(ui, egui::Rect::from_min_size(corner - vec2(CLOSE, 0.), Vec2::splat(CLOSE)), Sense::click(), name, tip)
}

/// The space a title leaves free for [`corner_close`].
pub fn corner_room(margin: f32) -> f32 {
    CLOSE + corner_gap(margin) - margin
}

/// From the edges of the frame to the X: its middle is that of a first line of 18 px.
fn corner_gap(margin: f32) -> f32 {
    (margin + 9. - CLOSE * 0.5).max(4.)
}

/// The X in `rect`. `sense` is `Sense::CLICK` on a screen whose own keys a focused button would take.
pub fn close_at(ui: &mut egui::Ui, rect: egui::Rect, sense: Sense, name: &str, tip: &str) -> egui::Response {
    let p = crate::theme::palette();
    let resp = ui.interact(rect, ui.unique_id().with(("close", name)), sense);
    if resp.hovered() {
        squircle_filled(ui.painter(), rect, crate::theme::CONTROL, p.hover);
    }
    let ink = if resp.hovered() { Color32::WHITE } else { p.muted };
    let c = rect.center();
    let d = 4.5;
    let s = egui::Stroke::new(1.6, ink);
    ui.painter().line_segment([egui::pos2(c.x - d, c.y - d), egui::pos2(c.x + d, c.y + d)], s);
    ui.painter().line_segment([egui::pos2(c.x + d, c.y - d), egui::pos2(c.x - d, c.y + d)], s);
    crate::controls::focus_ring(ui, rect, &resp);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    resp.on_hover_text(tip)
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
        let r = crate::theme::DIALOG;
        let mut close_clicked = false;
        let inner_w = (self.width - 2. * f32::from(crate::theme::INSET)).max(120.0);
        let head_resp = egui::Frame::new()
            .fill(p.chrome)
            .corner_radius(CornerRadius { nw: r, ne: r, sw: 0, se: 0 })
            .inner_margin(egui::Margin::symmetric(crate::theme::INSET, 0))
            .show(self.ui, |ui| {
                ui.allocate_ui_with_layout(vec2(inner_w, self.header_h), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.set_min_size(vec2(inner_w, self.header_h));
                    let title_budget = (inner_w - if self.show_close { 56.0 } else { 8.0 }).max(80.0);
                    let mut job = egui::text::LayoutJob::simple_singleline(self.title.to_string(), crate::theme::semibold(15.0), p.text);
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
        let r = crate::theme::DIALOG;
        let inner_w = (self.width - 2. * f32::from(crate::theme::INSET)).max(120.0);
        let foot_resp = egui::Frame::new()
            .fill(p.chrome)
            .corner_radius(CornerRadius { nw: 0, ne: 0, sw: r, se: r })
            .inner_margin(egui::Margin::symmetric(crate::theme::INSET, 0))
            .show(self.ui, |ui| {
                ui.allocate_ui_with_layout(vec2(inner_w, 52.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    // The band always spans the dialog and is 52 px tall, whatever row `add` lays out.
                    ui.set_min_size(vec2(inner_w, 52.0));
                    ui.spacing_mut().item_spacing.x = 8.0;
                    add(ui);
                });
            });
        let fr = foot_resp.response.rect;
        self.ui.painter().line_segment([egui::pos2(fr.left(), fr.top() + 0.5), egui::pos2(fr.right(), fr.top() + 0.5)], egui::Stroke::new(1.0, p.border));
    }
}

/// Shared frame and scrim for native dialogs.
pub fn modal_frame(ctx: &egui::Context, spec: ModalSpec<'_>, open: &mut bool, build: impl FnOnce(&mut ModalLayout<'_>)) -> egui::Rect {
    let avail = ctx.content_rect().size();
    let width = spec.width.min((avail.x - 40.0).max(280.0));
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
    let modal = egui::Modal::new(modal_id).backdrop_color(crate::theme::scrim()).frame(crate::theme::surface().inner_margin(0)).show(ctx, |ui| {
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

/// What stays of a button you cannot click: only its thin line (owner, 2026-12-23). egui's own
/// buttons get the same from `controls::add_enabled` and `enabled_ui`.
pub fn off_edge(ui: &egui::Ui, rect: egui::Rect) {
    let p = crate::theme::palette();
    // egui fades a switched-off `ui` by half.
    let ink = if ui.is_enabled() { p.border } else { p.selected };
    squircle_stroke(ui.painter(), rect, crate::theme::CONTROL, egui::Stroke::new(1.0, ink));
}

/// Primary accent button (`#5ac8fa`, hover `#8ee0ff`, `#08080a` 12 px semibold, 30 px tall).
pub fn primary_button(ui: &mut egui::Ui, label: &str, enabled: bool) -> egui::Response {
    let enabled = enabled && ui.is_enabled();
    let p = crate::theme::palette();
    let ink = if enabled { p.accent_ink } else { crate::theme::off_ink(ui) };
    let g = ui.painter().layout_no_wrap(label.to_string(), crate::theme::semibold(12.0), ink);
    let (rect, resp) = crate::controls::enabled_ui(ui, enabled, |ui| {
        ui.allocate_exact_size(vec2((g.size().x + 24.0).max(64.0), crate::theme::BUTTON_H), if enabled { Sense::click() } else { Sense::hover() })
    })
    .inner;
    if enabled {
        squircle_filled(ui.painter(), rect, crate::theme::CONTROL, if resp.hovered() { p.focus } else { p.accent });
    } else {
        off_edge(ui, rect);
    }
    ui.painter().galley(egui::pos2(rect.center().x - g.size().x * 0.5, rect.center().y - g.size().y * 0.5), g, ink);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    resp
}

/// A round option button. Unchosen, it has the outline of an empty checkbox.
pub fn radio<'a>(ui: &mut egui::Ui, on: bool, label: impl egui::IntoAtoms<'a>) -> egui::Response {
    ui.scope(|ui| {
        let p = crate::theme::palette();
        let line = egui::Stroke::new(1., p.outline);
        let widgets = &mut ui.visuals_mut().widgets;
        widgets.inactive.bg_stroke = line;
        widgets.noninteractive.bg_stroke = line;
        for lit in [&mut widgets.hovered, &mut widgets.active] {
            if lit.bg_stroke.width == 0. {
                lit.bg_stroke = egui::Stroke::new(1., p.secondary);
            }
        }
        ui.radio(on, label)
    })
    .inner
}

/// Secondary bordered button (`#242428`, hover `#303036`, `1 px #2b2b30`, 30 px tall).
pub fn secondary_button(ui: &mut egui::Ui, label: &str, enabled: bool) -> egui::Response {
    let enabled = enabled && ui.is_enabled();
    let p = crate::theme::palette();
    let ink = if enabled { p.text } else { crate::theme::off_ink(ui) };
    let g = ui.painter().layout_no_wrap(label.to_string(), crate::theme::medium(12.0), ink);
    let (rect, resp) = crate::controls::enabled_ui(ui, enabled, |ui| {
        ui.allocate_exact_size(vec2((g.size().x + 24.0).max(56.0), crate::theme::BUTTON_H), if enabled { Sense::click() } else { Sense::hover() })
    })
    .inner;
    if enabled {
        let (fill, line) = if resp.hovered() { (p.hover, p.muted) } else { (p.control, p.border) };
        squircle(ui.painter(), rect, crate::theme::CONTROL, fill, egui::Stroke::new(1.0, line));
    } else {
        off_edge(ui, rect);
    }
    ui.painter().galley(egui::pos2(rect.center().x - g.size().x * 0.5, rect.center().y - g.size().y * 0.5), g, ink);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    resp
}

/// A solid danger button's ink and hover fill on the `error` fill: the ink is
/// white while it reads at 4.5:1, else black (which then always does), and hover moves the fill
/// away from that ink.
fn solid_danger_colors(error: Color32) -> (Color32, Color32) {
    let ink = crate::schemes::readable_ink(error, &[Color32::WHITE, Color32::BLACK]);
    let away = if ink == Color32::BLACK { Color32::WHITE } else { Color32::BLACK };
    (ink, error.lerp_to_gamma(away, 0.15))
}

/// Danger button: `solid = true` fills the error color with black or white ink, whichever reads
/// better; `solid = false` outlines `#ef4444` + `#f87171`.
pub fn danger_button(ui: &mut egui::Ui, label: &str, solid: bool, enabled: bool) -> egui::Response {
    let enabled = enabled && ui.is_enabled();
    let p = crate::theme::palette();
    let (solid_ink, solid_hover) = solid_danger_colors(p.error);
    let (ink, fill, stroke) = if !enabled {
        (crate::theme::off_ink(ui), Color32::TRANSPARENT, egui::Stroke::NONE)
    } else if solid {
        (solid_ink, p.error, egui::Stroke::NONE)
    } else {
        (crate::schemes::text_on(p.error, p.panel), Color32::TRANSPARENT, egui::Stroke::new(1., p.error))
    };
    let g = ui.painter().layout_no_wrap(label.to_string(), crate::theme::semibold(12.0), ink);
    let (rect, resp) = crate::controls::enabled_ui(ui, enabled, |ui| {
        ui.allocate_exact_size(vec2((g.size().x + 24.0).max(64.0), crate::theme::BUTTON_H), if enabled { Sense::click() } else { Sense::hover() })
    })
    .inner;
    let bg = if enabled && resp.hovered() { if solid { solid_hover } else { p.error.gamma_multiply(0.14) } } else { fill };
    if enabled {
        squircle(ui.painter(), rect, crate::theme::CONTROL, bg, stroke);
    } else {
        off_edge(ui, rect);
    }
    ui.painter().galley(egui::pos2(rect.center().x - g.size().x * 0.5, rect.center().y - g.size().y * 0.5), g, ink);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    resp
}

/// Sidebar navigation item (`32 px`, `radius: 6`, active `#3a3a41` + `3 px` left `#5ac8fa` accent bar).
pub fn nav_item(ui: &mut egui::Ui, width: f32, active: bool, label: &str) -> egui::Response {
    let p = crate::theme::palette();
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
    let fill = if active {
        p.selected
    } else if resp.hovered() {
        p.hover
    } else {
        Color32::TRANSPARENT
    };
    let painter = ui.painter();
    if fill != Color32::TRANSPARENT {
        squircle_filled(painter, rect, crate::theme::CONTROL, fill);
    }
    if active {
        let bar = egui::Rect::from_min_max(egui::pos2(rect.left() + 1.0, rect.top() + 6.0), egui::pos2(rect.left() + 4.0, rect.bottom() - 6.0));
        painter.rect_filled(bar, CornerRadius::same(crate::theme::RADIUS_MARK), p.accent);
    }
    let ink = if active {
        Color32::WHITE
    } else if resp.hovered() {
        p.text
    } else {
        p.secondary
    };
    let font = if active { crate::theme::semibold(12.0) } else { crate::theme::medium(12.0) };
    let g = painter.layout_no_wrap(label.to_string(), font, ink);
    painter.galley(egui::pos2(rect.left() + 12.0, rect.center().y - g.size().y * 0.5), g, ink);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, label));
    resp
}

/// Tabs, or a row where you pick one, in one frame.
pub fn segmented_tabs<T: Copy + PartialEq>(ui: &mut egui::Ui, current: &mut T, items: &[(T, &str, bool)]) -> bool {
    use crate::controls::{Choice, Pick};
    let choices: Vec<_> = items.iter().map(|&(value, label, enabled)| Choice::new(value, label, *current == value).enabled(enabled)).collect();
    match Pick::ROW.show(ui, &choices) {
        Some(next) if next != *current => {
            *current = next;
            true
        }
        _ => false,
    }
}

/// Toggle switch + label row: every setting that is on or off.
pub fn switch_row(ui: &mut egui::Ui, on: &mut bool, label: &str, enabled: bool) -> egui::Response {
    switch_text(ui, on, egui::RichText::new(label).size(12.5).color(crate::theme::palette().text), enabled)
}

/// [`switch_row`] with a label of your own size.
pub fn switch_text(ui: &mut egui::Ui, on: &mut bool, label: egui::RichText, enabled: bool) -> egui::Response {
    let mut clicked = false;
    let mut resp = crate::controls::enabled_ui(ui, enabled, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let sw = switch(ui, *on);
            if sw.clicked() {
                clicked = true;
            }
            let r = ui.add(egui::Label::new(label).sense(Sense::click()));
            let sw = sw.labelled_by(r.id);
            if r.clicked() {
                clicked = true;
            }
            // The tip shows over the switch too.
            r.union(sw)
        })
        .inner
    })
    .inner;
    if enabled && clicked {
        *on = !*on;
        // Callers test `.changed()`; the returned label response never reports it on its own.
        resp.mark_changed();
    }
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn squircle_buttons_stay_inside_rect_and_are_convex() {
        let rect = egui::Rect::from_min_size(egui::pos2(10.0, 20.0), vec2(100.0, 30.0));
        let left_only = CornerRadius { nw: crate::theme::RADIUS_SMALL, ne: 0, sw: crate::theme::RADIUS_SMALL, se: 0 };
        let right_only = CornerRadius { nw: 0, ne: crate::theme::RADIUS_SMALL, sw: 0, se: crate::theme::RADIUS_SMALL };
        for (radius, inset, min_pts) in [(crate::theme::CONTROL, 0.0, 16), (crate::theme::CONTROL, 0.5, 16), (left_only, 0.0, 10), (right_only, 0.0, 10)] {
            let inner = rect.shrink(inset);
            let pts = squircle_points(inner, radius, inset);
            assert!(pts.len() >= min_pts, "rounded squircle has smooth corners: {}", pts.len());
            let bounds = egui::Rect::from_points(&pts);
            assert!((bounds.left() - inner.left()).abs() < 0.01);
            assert!((bounds.right() - inner.right()).abs() < 0.01);
            assert!((bounds.top() - inner.top()).abs() < 0.01);
            assert!((bounds.bottom() - inner.bottom()).abs() < 0.01);
            // Clockwise winding in screen coordinates (+x right, +y down): every cross product >= 0.
            for i in 0..pts.len() {
                let a = pts[i];
                let b = pts[(i + 1) % pts.len()];
                let c = pts[(i + 2) % pts.len()];
                let cross = (b.x - a.x) * (c.y - b.y) - (b.y - a.y) * (c.x - b.x);
                assert!(cross >= -1e-4, "squircle must be convex at vertex {i}: cross={cross}");
            }
        }
    }

    #[test]
    fn switch_tracks_have_round_ends_in_both_states() {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            switch(ui, false);
            switch(ui, true);
        });
        out.textures_delta.clear();
        let tracks: Vec<_> = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.rect.size() == vec2(28.0, 16.0) => Some(r.corner_radius),
                _ => None,
            })
            .collect();
        assert_eq!(tracks, [CornerRadius::from(8u8); 2]);
    }

    /// A solid danger button's label reads at 4.5:1 on its fill and its hover fill, for the
    /// built-in error colors and a custom Reverse Cycle color at brightness 0.05 to 1.0.
    #[test]
    fn a_solid_danger_button_label_reads_on_any_error_color() {
        use crate::schemes::{ColorConfig, Hsb, SCHEMES, contrast32, native_palette};
        for (scheme, _, _) in SCHEMES {
            let mut errors = vec![native_palette(&ColorConfig { scheme: scheme.into(), ..ColorConfig::default() }).error];
            for b in [0.05, 0.2, 0.35, 0.5, 0.6, 0.8, 1.0] {
                for h in [0.0, 30.0, 200.0] {
                    let mut config = ColorConfig { scheme: scheme.into(), ..ColorConfig::default() };
                    config.rows.insert("rulerReverse".into(), Hsb { h, s: 0.9, b });
                    errors.push(native_palette(&config).error);
                }
            }
            for error in errors {
                let (ink, hover) = solid_danger_colors(error);
                assert!(contrast32(ink, error) >= 4.5, "{scheme}: ink {ink:?} on {error:?}");
                assert!(contrast32(ink, hover) >= 4.5, "{scheme}: ink {ink:?} on hover {hover:?}");
            }
        }
    }

    fn key_escape_input() -> egui::RawInput {
        egui::RawInput {
            events: vec![egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }],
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
        assert_eq!(recorded, Some((1, 0)), "pass 2 of Frame 1 must preserve opened_on=0 rather than re-arming opened_this_frame");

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
        assert_eq!(ctx.data(|d| d.get_temp::<(u64, u64)>(seen_key)), None, "closing modal_frame must clear open_frames state");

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
    fn bundled_window_icon_decodes_at_high_resolution() {
        let icon = window_icon().expect("bundled apps/native/icons/icon.png must decode");
        assert!(icon.width >= 256 && icon.height >= 256, "unexpected icon size {}x{}", icon.width, icon.height);
        assert_eq!(icon.rgba.len(), (icon.width * icon.height * 4) as usize);
    }

    #[test]
    fn buttons_report_enabled_state_for_disabled_hover_tooltips() {
        let mut out = egui::Context::default().run_ui(egui::RawInput::default(), |ui| {
            assert!(!primary_button(ui, "Primary", false).enabled());
            assert!(primary_button(ui, "Primary", true).enabled());
            assert!(!secondary_button(ui, "Secondary", false).enabled());
            assert!(secondary_button(ui, "Secondary", true).enabled());
            assert!(!danger_button(ui, "Danger", true, false).enabled());
            assert!(danger_button(ui, "Danger", true, true).enabled());
            crate::controls::enabled_ui(ui, false, |ui| {
                assert!(!primary_button(ui, "Primary", true).enabled());
                assert!(!secondary_button(ui, "Secondary", true).enabled());
                assert!(!danger_button(ui, "Danger", false, true).enabled());
            });
        });
        out.textures_delta.clear();
    }
}

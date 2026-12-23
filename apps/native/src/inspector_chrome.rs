//! Cubase-inspired Inspector chrome primitives styled to `shadcn-egui` `byHD6g8iA` dark tokens
//! derived dynamically from [`crate::theme::palette()`]:
//! - Full-width elevated collapsible section bars ([`cubase_section`]) with stable persistence IDs
//!   and integrated [`crate::dock::Dock`] drag initiation (no floating `⠿` grip overlap).
//! - Single-undo-step custom sliders ([`hit_volume_slider`], [`cyan_slider_f32`],
//!   [`cyan_slider_u8`]) with zero-width NaN guards, AccessKit `Role::Slider`, and keyboard steps.

use crate::dock::{Dock, Section};
use crate::theme;
use eframe::egui::{self, Align2, Color32, CornerRadius, Key, Modifiers, Pos2, Rect, Sense, Stroke, vec2};

/// Strict per-mode identity for the Left Inspector so Hitsounds, Drums, and Keysounds
/// never share or leak cards across modes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InspectorMode {
    #[default]
    Hitsounds,
    Drums,
    Keysounds,
}

impl InspectorMode {
    pub fn from_flags(keys_mode: bool, drums_mode: bool) -> Self {
        if keys_mode {
            Self::Keysounds
        } else if drums_mode {
            Self::Drums
        } else {
            Self::Hitsounds
        }
    }

    pub fn is_drums(self) -> bool {
        matches!(self, Self::Drums)
    }

    pub fn is_keysounds(self) -> bool {
        matches!(self, Self::Keysounds)
    }
}

/// Configuration for one Cubase-style collapsible Inspector section bar.
pub struct SectionHeaderSpec<'a> {
    /// Stable persistence ID (never embed dynamic hit counts here).
    pub id: &'a str,
    /// Display title shown in sentence-case inside the section bar.
    pub title: &'a str,
    /// Optional AccessKit label override (defaults to `title` when `None`).
    pub a11y_label: Option<&'a str>,
    /// Optional right-aligned Lucide icon name from [`crate::chrome::icon`].
    pub icon: Option<&'a str>,
    /// Whether the section starts expanded on first launch.
    pub default_open: bool,
    /// Optional dockable section identity so dragging the header reorders or floats it.
    pub dock: Option<Section>,
}

/// Leave space for the expanded Batch Volume controls on shorter desktop windows.
pub(crate) fn roomy(ui: &egui::Ui) -> bool {
    ui.ctx().content_rect().height() >= 920.
}

/// Renders a high-contrast full-width Cubase Inspector section bar + optional bordered body card.
///
/// Open state is keyed strictly on `("inspector-section", spec.id)` so dynamic titles like
/// `"Selection · 1 hit"` -> `"Selection · 92 hits"` preserve user collapse state without leaking
/// `egui::Memory` keys. Returns `true` when the section is currently expanded.
pub fn cubase_section(ui: &mut egui::Ui, spec: SectionHeaderSpec<'_>, mut dock: Option<&mut Dock>, body: impl FnOnce(&mut egui::Ui)) -> bool {
    let p = theme::palette();
    let persist_id = ui.make_persistent_id(("inspector-section", spec.id));
    let mut open = ui.data_mut(|d| *d.get_persisted_mut_or(persist_id, spec.default_open));

    let section_top = ui.cursor().top();
    let bar_w = ui.available_width().max(80.0);
    let sense = if spec.dock.is_some() { Sense::click_and_drag() } else { Sense::click() };
    let selected = spec.id == "selection-core" && spec.a11y_label.is_some();
    let tall = selected && crate::inspector_chrome::roomy(ui);
    let (bar_rect, resp) = ui.allocate_exact_size(vec2(bar_w, if tall { 34. } else { theme::BUTTON_H }), sense);

    let fill = if open {
        if resp.hovered() { p.hover } else { p.control }
    } else if resp.hovered() {
        p.hover
    } else {
        p.chrome
    };
    let accent = if selected { p.hit_selection_text(fill) } else { p.accent_text_on(fill) };
    let fill = if selected && !resp.hovered() { p.panel.lerp_to_gamma(accent, 0.10) } else { fill };
    // Keep the selected sound and hit count on one tinted card.
    let mut card = bar_rect;
    if selected && open {
        card.max.y += if ui.ctx().content_rect().height() < 740. { 27. } else { 36. };
    }
    ui.painter().rect_filled(card, theme::CONTROL, fill);
    ui.painter().hline(card.left()..=card.right(), card.bottom(), Stroke::new(1.0, p.border));
    if open {
        ui.painter().vline(bar_rect.left() + 1., bar_rect.top() + 6. ..=card.bottom() - 6., Stroke::new(if selected { 3. } else { 2. }, accent));
    }

    // Left chevron indicator.
    let chev_name = if open { "ChevronDown" } else { "ChevronRight" };
    let chev_tint = if open { accent } else { p.secondary };
    if selected && open && !resp.hovered() {
        let c = bar_rect.left_center() + vec2(13., 0.);
        ui.painter().add(egui::Shape::convex_polygon(vec![c - vec2(0., 5.), c + vec2(5., 0.), c + vec2(0., 5.), c - vec2(5., 0.)], accent, Stroke::NONE));
    } else if let Some(tex) = crate::chrome::icon(ui.ctx(), chev_name) {
        let chev_r = Rect::from_center_size(Pos2::new(bar_rect.left() + 13.0, bar_rect.center().y), vec2(12.0, 12.0));
        ui.painter().image(tex.id(), chev_r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), chev_tint);
    }

    // Right-aligned section icon (optional).
    let right_reserve = if let Some(icon_name) = spec.icon
        && let Some(tex) = crate::chrome::icon(ui.ctx(), icon_name)
    {
        let icon_r = Rect::from_center_size(Pos2::new(bar_rect.right() - 14.0, bar_rect.center().y), vec2(13.0, 13.0));
        let icon_tint = if open { accent } else { p.muted };
        ui.painter().image(tex.id(), icon_r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), icon_tint);
        26.0
    } else {
        8.0
    };

    // Sentence-case title truncated cleanly clear of right icon.
    let text_left = bar_rect.left() + 24.0;
    let text_budget = (bar_rect.right() - right_reserve - text_left).max(16.0);
    let title_color = if selected {
        accent
    } else if open || resp.hovered() {
        p.text
    } else {
        p.secondary
    };
    let mut job = egui::text::LayoutJob::simple_singleline(spec.title.to_string(), theme::semibold(12.0), title_color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(text_budget);
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    ui.painter().galley(Pos2::new(text_left, bar_rect.center().y - galley.size().y * 0.5), galley, title_color);

    let a11y = spec.a11y_label.unwrap_or(spec.title);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, a11y));

    if let (Some(sec), Some(dock_ref)) = (spec.dock, dock.as_deref_mut()) {
        dock_ref.begin_header_drag(ui, sec, section_top, &resp);
    }

    if resp.clicked() {
        open = !open;
        ui.data_mut(|d| d.insert_persisted(persist_id, open));
    }

    if open {
        ui.add_space(if selected { 0. } else { 3. });
        // No box inside the panel (declutter, owner 2026-12-13): the section header is the separator.
        egui::Frame::new().inner_margin(egui::Margin { left: 8, right: 8, top: 4, bottom: 8 }).show(ui, |ui| {
            ui.set_width((bar_w - 16.0).max(80.0));
            ui.spacing_mut().item_spacing.y = 4.0;
            body(ui);
        });
    }

    let section_bottom = ui.cursor().top();
    if let (Some(sec), Some(dock_ref)) = (spec.dock, dock)
        && section_bottom > section_top
    {
        dock_ref.record_section_span(sec, section_top, section_bottom);
    }

    ui.add_space(2.0);
    open
}

/// Output of a custom Inspector slider so callers preview live while dragging and commit once on release.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliderEvent<T> {
    pub value: T,
    pub dragging: bool,
    pub committed: bool,
}

/// Converts a pointer X coordinate to a clamped `[0.0, 1.0]` slider fraction without `NaN` at zero width.
pub fn slider_fraction(pos_x: f32, track_left: f32, track_width: f32) -> f32 {
    if !pos_x.is_finite() || !track_left.is_finite() || !track_width.is_finite() {
        return 0.0;
    }
    ((pos_x - track_left) / track_width.max(1.0)).clamp(0.0, 1.0)
}

/// Paints and handles a custom horizontal slider with either an osu! volume gradient or cyan fill.
#[expect(clippy::too_many_arguments, reason = "shared low-level slider painter")]
fn custom_slider(
    ui: &mut egui::Ui,
    id_salt: &str,
    enabled: bool,
    frac: f32,
    numeric_value: f64,
    label: &str,
    step_frac: f32,
    hit_volume: bool,
) -> SliderEvent<f32> {
    let p = theme::palette();
    let width = ui.available_width().max(48.0);
    let height = 20.0;
    let sense = if enabled { Sense::click_and_drag() } else { Sense::hover() };
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let resp = ui.interact(rect, ui.scope_id().with(id_salt), sense);

    let pad = 6.0;
    let track_left = rect.left() + pad;
    let track_w = (rect.width() - pad * 2.0).max(1.0);
    let track_rect = Rect::from_min_max(Pos2::new(track_left, rect.center().y - 3.0), Pos2::new(track_left + track_w, rect.center().y + 3.0));

    let mut next_frac = frac.clamp(0.0, 1.0);
    let mut dragging = false;
    let mut committed = false;

    if enabled {
        if (resp.dragged() || resp.clicked())
            && let Some(pos) = ui.input(|i| i.pointer.interact_pos())
        {
            next_frac = slider_fraction(pos.x, track_left, track_w);
            if resp.dragged() {
                dragging = true;
            }
            if resp.clicked() && !resp.dragged() {
                committed = true;
            }
        }
        if resp.drag_stopped() {
            if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                next_frac = slider_fraction(pos.x, track_left, track_w);
            }
            committed = true;
        }
        if resp.has_focus() {
            let mut key_delta = 0.0f32;
            let mut jump = None;
            ui.input_mut(|i| {
                if i.consume_key(Modifiers::NONE, Key::ArrowLeft) {
                    key_delta -= step_frac;
                }
                if i.consume_key(Modifiers::NONE, Key::ArrowRight) {
                    key_delta += step_frac;
                }
                if i.consume_key(Modifiers::NONE, Key::Home) {
                    jump = Some(0.0);
                }
                if i.consume_key(Modifiers::NONE, Key::End) {
                    jump = Some(1.0);
                }
            });
            if let Some(target) = jump {
                next_frac = target;
                committed = true;
            } else if key_delta != 0.0 {
                next_frac = (next_frac + key_delta).clamp(0.0, 1.0);
                committed = true;
            }
        }
    }

    // Track trough.
    ui.painter().rect_filled(track_rect, CornerRadius::same(crate::theme::RADIUS_SMALL), p.control);

    // Active track fill.
    let thumb_x = track_left + next_frac * track_w;
    let accent = if hit_volume { p.hit_selection_text(p.control) } else { p.accent };
    if thumb_x > track_left {
        let fill_rect = Rect::from_min_max(track_rect.min, Pos2::new(thumb_x, track_rect.bottom()));
        let fill_col = if enabled { accent } else { p.muted };
        ui.painter().rect_filled(fill_rect, CornerRadius::same(crate::theme::RADIUS_SMALL), fill_col);
    }

    // Thumb circle.
    let thumb_center = Pos2::new(thumb_x, rect.center().y);
    let thumb_r = if resp.hovered() || dragging { 6.5 } else { 5.5 };
    let thumb_fill = if !enabled {
        p.muted
    } else if dragging {
        p.text
    } else {
        accent
    };
    ui.painter().circle(thumb_center, thumb_r, thumb_fill, Stroke::new(1.2, p.canvas));

    resp.widget_info(|| egui::WidgetInfo::slider(enabled, numeric_value, label));

    SliderEvent { value: next_frac, dragging, committed }
}

/// Selection-pink hit volume slider (`5..=100%`) with single-undo-step commit semantics.
pub fn hit_volume_slider(ui: &mut egui::Ui, id_salt: &str, enabled: bool, value: i32, label: &str) -> SliderEvent<i32> {
    let clamped = value.clamp(5, 100);
    let frac = (clamped - 5) as f32 / 95.0;
    let ev = custom_slider(ui, id_salt, enabled, frac, f64::from(clamped), label, 5.0 / 95.0, true);
    let out = (5.0 + ev.value * 95.0).round().clamp(5.0, 100.0) as i32;
    SliderEvent { value: out, dragging: ev.dragging, committed: ev.committed }
}

/// Cyan-filled floating slider (`0.0..=2.0` gain, etc.) with single-commit and zero-width NaN safety.
pub fn cyan_slider_f32(ui: &mut egui::Ui, id_salt: &str, enabled: bool, value: f32, range: std::ops::RangeInclusive<f32>, label: &str) -> SliderEvent<f32> {
    let (lo, hi) = (*range.start(), *range.end());
    let span = (hi - lo).max(f32::EPSILON);
    let clamped = value.clamp(lo, hi);
    let frac = (clamped - lo) / span;
    let ev = custom_slider(ui, id_salt, enabled, frac, f64::from(clamped), label, 0.05, false);
    let out = (lo + ev.value * span).clamp(lo, hi);
    SliderEvent { value: out, dragging: ev.dragging, committed: ev.committed }
}

/// Cyan-filled integer slider (`1..=127` MIDI velocity) sharing the exact cyan slider painter.
pub fn cyan_slider_u8(ui: &mut egui::Ui, id_salt: &str, enabled: bool, value: u8, range: std::ops::RangeInclusive<u8>, label: &str) -> SliderEvent<u8> {
    let (lo, hi) = (*range.start(), *range.end());
    let span = f32::from(hi.saturating_sub(lo)).max(1.0);
    let clamped = value.clamp(lo, hi);
    let frac = f32::from(clamped.saturating_sub(lo)) / span;
    let ev = custom_slider(ui, id_salt, enabled, frac, f64::from(clamped), label, 4.0 / span, false);
    let out = (f32::from(lo) + ev.value * span).round().clamp(f32::from(lo), f32::from(hi)) as u8;
    SliderEvent { value: out, dragging: ev.dragging, committed: ev.committed }
}

/// Compact pill button for Selection actions or Track Header M/S/Aud switches.
#[expect(clippy::too_many_arguments, reason = "compact toggle chip display parameters")]
pub fn compact_toggle_chip(
    ui: &mut egui::Ui,
    enabled: bool,
    active: bool,
    active_fill: Color32,
    text: &str,
    size: egui::Vec2,
    a11y_label: &str,
    tooltip: &str,
) -> egui::Response {
    let p = theme::palette();
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let fill = if !enabled {
        p.chrome
    } else if active {
        active_fill
    } else if resp.hovered() {
        p.hover
    } else {
        p.control
    };
    let stroke = if active && enabled { Stroke::NONE } else { Stroke::new(1.0, p.border) };
    let ink = if !enabled {
        p.disabled
    } else if active {
        if active_fill == p.accent { p.accent_ink } else { Color32::BLACK }
    } else if resp.hovered() {
        p.text
    } else {
        p.secondary
    };
    ui.painter().rect(rect, CornerRadius::same(crate::theme::RADIUS_SMALL), fill, stroke, egui::StrokeKind::Inside);
    if text == "Aud" {
        crate::chrome::draw(ui, "Audition", rect.center(), 14., ink);
    } else {
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, theme::semibold(11.0), ink);
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, active, a11y_label));
    resp.on_hover_text(tooltip)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slider_fraction_clamps_and_never_produces_nan_at_zero_width() {
        assert_eq!(slider_fraction(10.0, 10.0, 0.0), 0.0);
        assert_eq!(slider_fraction(50.0, 10.0, -5.0), 1.0);
        assert_eq!(slider_fraction(f32::NAN, 10.0, 100.0), 0.0);
        assert_eq!(slider_fraction(60.0, 10.0, 100.0), 0.5);
        assert_eq!(slider_fraction(-50.0, 10.0, 100.0), 0.0);
        assert_eq!(slider_fraction(250.0, 10.0, 100.0), 1.0);
    }

    #[test]
    fn cubase_section_persists_collapse_state_across_dynamic_title_changes() {
        let ctx = egui::Context::default();
        let mut open_first = false;
        let mut out1 = ctx.run_ui(egui::RawInput::default(), |ui| {
            let persist_id = ui.make_persistent_id(("inspector-section", "selection-core"));
            ui.data_mut(|d| d.insert_persisted(persist_id, false));
            open_first = cubase_section(
                ui,
                SectionHeaderSpec { id: "selection-core", title: "Selection · 1 hit", a11y_label: None, icon: None, default_open: true, dock: None },
                None,
                |_| {},
            );
        });
        out1.textures_delta.clear();
        assert!(!open_first, "persisted collapsed state must hold for title 1");

        let mut open_second = true;
        let mut out2 = ctx.run_ui(egui::RawInput::default(), |ui| {
            open_second = cubase_section(
                ui,
                SectionHeaderSpec { id: "selection-core", title: "Selection · 92 hits", a11y_label: None, icon: None, default_open: true, dock: None },
                None,
                |_| {},
            );
        });
        out2.textures_delta.clear();
        assert!(!open_second, "dynamic title change must preserve collapsed state via stable spec.id");
    }
}

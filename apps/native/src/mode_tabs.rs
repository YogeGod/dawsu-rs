//! Palette C mode tabs (`Hitsounds | Drums | Keysounds`) with compact inline Drum Kit actions.
//!
//! Uses flat tinted active fills (`0.16` alpha, `0.48` border, 2 px bottom accent bar, no outer glow)
//! matching Palette C ("Coral · Amber · Teal") and hosts the compact `18×18` inline Kit trigger
//! directly inside the `Drums` pill so drum kit actions stay 1-click reachable without taking an
//! extra wide button in the scrollable instrument strip.

use dawsu_application::{Application, WorkspacePreset, drum_view::DrumView, drum_view::DrumViewSnapshot};
use eframe::egui::{self, Color32, CornerRadius, FontId, Rect, Sense, Stroke, StrokeKind, pos2, vec2};

/// Mode identity across the top workspace ribbon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Hitsounds,
    Drums,
    Keysounds,
}

/// Accent + high-contrast text color pair for an active mode pill (Palette C, dark well).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModePalette {
    pub accent: Color32,
    pub text: Color32,
}

impl Mode {
    /// Exact Palette C ("Coral · Amber · Teal") colors from the approved UI mockup.
    pub const fn palette(self) -> ModePalette {
        match self {
            Mode::Hitsounds => ModePalette { accent: Color32::from_rgb(251, 113, 133), text: Color32::from_rgb(254, 205, 211) },
            Mode::Drums => ModePalette { accent: Color32::from_rgb(245, 158, 11), text: Color32::from_rgb(253, 230, 138) },
            Mode::Keysounds => ModePalette { accent: Color32::from_rgb(45, 212, 191), text: Color32::from_rgb(153, 246, 228) },
        }
    }
}

/// Active mode fill (`rgba(accent, 0.16)`), flat with zero outer glow.
pub fn active_fill(accent: Color32) -> Color32 {
    Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 41)
}

/// Active mode 1 px inside border (`rgba(accent, 0.48)`).
pub fn active_border(accent: Color32) -> Color32 {
    Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 122)
}

/// Rect for the 2 px solid bottom accent bar inset inside `pill_rect`.
pub fn accent_bar_rect(pill_rect: Rect, compact: bool) -> Rect {
    let inset = if compact && pill_rect.width() < 40.0 { 4.0 } else { 7.0 };
    let left = (pill_rect.left() + inset).min(pill_rect.center().x);
    let right = (pill_rect.right() - inset).max(pill_rect.center().x);
    Rect::from_min_max(pos2(left, (pill_rect.bottom() - 2.0).max(pill_rect.top())), pos2(right, pill_rect.bottom()))
}

/// Whether the compact inline Kit icon sits inside the `Drums` pill.
///
/// Show the kit in Drums and when a loaded drum instrument is available in Hitsounds.
pub fn should_show_inline_kit(open: bool, drums_on: bool, keys: bool, _preset: WorkspacePreset, has_drum_vst: bool) -> bool {
    open && !keys && (drums_on || has_drum_vst)
}

const PILL_H: f32 = 28.0;
const ICON_PX: f32 = 14.0;
const KIT_SIDE: f32 = 18.0;
const KIT_ICON_PX: f32 = 11.0;

fn paint_pill_frame(ui: &egui::Ui, rect: Rect, mode: Mode, on: bool, hovered: bool, open: bool, compact: bool) {
    let pal = crate::theme::palette();
    let mode_pal = mode.palette();
    let painter = ui.painter_at(rect.expand(1.0));
    if on && mode == Mode::Hitsounds && pal == crate::theme::DARK {
        crate::chrome::squircle(&painter, rect, crate::theme::CONTROL, Color32::from_rgb(65, 38, 47), Stroke::new(1., Color32::from_rgb(112, 64, 85)));
        painter.rect_filled(accent_bar_rect(rect, compact), CornerRadius::same(crate::theme::RADIUS_MARK), mode_pal.accent);
        return;
    }
    let fill = if on {
        active_fill(mode_pal.accent)
    } else if hovered && open {
        pal.hover
    } else {
        Color32::TRANSPARENT
    };
    painter.rect_filled(rect, CornerRadius::same(crate::theme::RADIUS_SMALL), fill);
    if on {
        painter.rect_stroke(rect, CornerRadius::same(crate::theme::RADIUS_SMALL), Stroke::new(1.0, active_border(mode_pal.accent)), StrokeKind::Inside);
        painter.rect_filled(accent_bar_rect(rect, compact), CornerRadius::same(crate::theme::RADIUS_MARK), mode_pal.accent);
    }
}

fn mode_ink(mode: Mode, on: bool, open: bool) -> Color32 {
    let pal = crate::theme::palette();
    if !open {
        pal.disabled
    } else if on && mode == Mode::Hitsounds && pal == crate::theme::DARK {
        Color32::from_rgb(255, 121, 158)
    } else if on {
        mode.palette().text
    } else {
        pal.secondary
    }
}

fn paint_mode_content(ui: &egui::Ui, rect: Rect, icon_name: &str, pad_l: f32, galley: Option<std::sync::Arc<egui::Galley>>, ink: Color32) {
    let painter = ui.painter_at(rect);
    let icon_x = if galley.is_some() { rect.left() + pad_l } else { rect.center().x - ICON_PX * 0.5 };
    if let Some(tex) = crate::chrome::icon(ui.ctx(), icon_name) {
        let icon_rect = Rect::from_min_size(pos2(icon_x, rect.center().y - ICON_PX * 0.5), vec2(ICON_PX, ICON_PX));
        painter.image(tex.id(), icon_rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), ink);
    }
    if let Some(g) = galley {
        painter.galley(pos2(icon_x + ICON_PX + 6.0, rect.center().y - g.size().y * 0.5), g, ink);
    }
}

fn standard_mode_pill(ui: &mut egui::Ui, mode: Mode, icon_name: &str, text: &str, on: bool, open: bool, compact: bool) -> egui::Response {
    let ink = mode_ink(mode, on, open);
    let font = if on { crate::theme::semibold(13.0) } else { FontId::proportional(13.0) };
    let galley = (!compact && !text.is_empty()).then(|| ui.painter().layout_no_wrap(text.to_string(), font, ink));
    let pad_l = if ui.ctx().content_rect().width() >= 1680. {
        16.
    } else if crate::strip::separate_panel_row(ui.ctx()) {
        // Give the three named tabs equal breathing room as the full row becomes available.
        8. + ((ui.ctx().content_rect().width() - 950.) / 2.).clamp(0., 5.)
    } else {
        9.
    };
    let named = compact && on && matches!(mode, Mode::Hitsounds) && crate::ribbon::small_row(ui) && ui.ctx().content_rect().width() >= 600.;
    let width = if named {
        90.
    } else if compact && crate::ribbon::small_row(ui) {
        22.
    } else if compact {
        25.0
    } else {
        pad_l * 2.0 + ICON_PX + 6.0 + galley.as_ref().map_or(0.0, |g| g.size().x)
    };
    let (rect, response) = ui.allocate_exact_size(vec2(width, PILL_H), if open { Sense::click() } else { Sense::hover() });
    paint_pill_frame(ui, rect, mode, on, response.hovered(), open, compact);
    if named {
        crate::chrome::draw(ui, icon_name, rect.left_center() + vec2(13., 0.), 15., ink);
        ui.painter().text(rect.center() + vec2(9., 0.), egui::Align2::CENTER_CENTER, text, crate::theme::semibold(12.5), ink);
    } else {
        paint_mode_content(ui, rect, icon_name, pad_l, galley, ink);
    }
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, open, on, text));
    response
}

#[expect(clippy::too_many_arguments, reason = "ribbon Left Modes pill with integrated Drum Kit trigger")]
fn drums_with_inline_kit(
    ui: &mut egui::Ui,
    app: &mut Application,
    drums: &mut DrumView,
    state: &mut crate::drums::DrumUi,
    drums_on: bool,
    open: bool,
    has_drum_vst: bool,
    compact: bool,
    hint: &str,
) -> (bool, bool) {
    let pal = crate::theme::palette();
    let mode_pal = Mode::Drums.palette();
    let ink = mode_ink(Mode::Drums, drums_on, open);
    let font = if drums_on { crate::theme::semibold(13.0) } else { FontId::proportional(13.0) };
    let galley = (!compact).then(|| ui.painter().layout_no_wrap("Drums".to_string(), font, ink));

    let pad_l = if compact { 6.0 } else { 9.0 };
    let text_gap = if compact { 0.0 } else { 6.0 };
    let text_w = galley.as_ref().map_or(0.0, |g| g.size().x);
    let left_w = pad_l + ICON_PX + text_gap + text_w + 6.0;
    let divider_w = 1.0;
    let divider_gap_r = 4.0;
    let pad_r = 4.0;
    let total_w = left_w + divider_w + divider_gap_r + KIT_SIDE + pad_r;

    let (pill_rect, _) = ui.allocate_exact_size(vec2(total_w, PILL_H), Sense::hover());
    let drums_rect = Rect::from_min_max(pill_rect.left_top(), pos2(pill_rect.left() + left_w, pill_rect.bottom()));
    let kit_center_x = pill_rect.left() + left_w + divider_w + divider_gap_r + KIT_SIDE * 0.5;
    let kit_rect = Rect::from_center_size(pos2(kit_center_x, pill_rect.center().y), vec2(KIT_SIDE, KIT_SIDE));

    let sense = if open { Sense::click() } else { Sense::hover() };
    let drums_resp = ui.interact(drums_rect, ui.make_persistent_id("mode-pill-drums"), sense);
    // The whole part right of the line takes the click, not only the drawing.
    let kit_hit = Rect::from_min_max(pos2(drums_rect.right() + divider_w, pill_rect.top()), pill_rect.max);
    let kit_resp = ui.interact(kit_hit, ui.make_persistent_id("mode-pill-kit"), sense);

    paint_pill_frame(ui, pill_rect, Mode::Drums, drums_on, drums_resp.hovered(), open, compact);
    let icon_x = drums_rect.left() + pad_l;
    let drums_painter = ui.painter_at(drums_rect);
    if let Some(tex) = crate::chrome::icon(ui.ctx(), "ModeDrums") {
        let r = Rect::from_min_size(pos2(icon_x, drums_rect.center().y - ICON_PX * 0.5), vec2(ICON_PX, ICON_PX));
        drums_painter.image(tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), ink);
    }
    if let Some(g) = galley {
        drums_painter.galley(pos2(icon_x + ICON_PX + 6.0, drums_rect.center().y - g.size().y * 0.5), g, ink);
    }

    // Vertical 1 px divider between Drums button and compact inline Kit button.
    let div_x = pill_rect.left() + left_w + 0.5;
    let div_color = if drums_on { Color32::from_rgba_unmultiplied(mode_pal.accent.r(), mode_pal.accent.g(), mode_pal.accent.b(), 90) } else { pal.border };
    ui.painter().vline(div_x, (pill_rect.center().y - 6.5)..=(pill_rect.center().y + 6.5), Stroke::new(1.0, div_color));

    // Compact 18x18 Kit icon button.
    let kit_popup_id = egui::Popup::default_response_id(&kit_resp);
    let kit_open = egui::Popup::is_id_open(ui.ctx(), kit_popup_id);
    let kit_hot = (kit_resp.hovered() && open) || kit_open;
    let (kit_bg, kit_stroke, kit_ink) = if !open {
        (Color32::TRANSPARENT, Stroke::new(1.0, pal.border), pal.disabled)
    } else if drums_on {
        if kit_hot {
            (
                Color32::from_rgba_unmultiplied(mode_pal.accent.r(), mode_pal.accent.g(), mode_pal.accent.b(), 71),
                Stroke::new(1.0, Color32::from_rgba_unmultiplied(mode_pal.accent.r(), mode_pal.accent.g(), mode_pal.accent.b(), 140)),
                Color32::from_rgb(245, 245, 247),
            )
        } else {
            (
                Color32::from_rgba_unmultiplied(mode_pal.accent.r(), mode_pal.accent.g(), mode_pal.accent.b(), 31),
                Stroke::new(1.0, Color32::from_rgba_unmultiplied(mode_pal.accent.r(), mode_pal.accent.g(), mode_pal.accent.b(), 77)),
                mode_pal.text,
            )
        }
    } else if kit_hot {
        (pal.hover, Stroke::new(1.0, active_border(mode_pal.accent)), mode_pal.text)
    } else {
        (pal.control, Stroke::new(1.0, pal.border), pal.secondary)
    };
    let kit_painter = ui.painter_at(kit_rect.expand(1.0));
    kit_painter.rect(kit_rect, CornerRadius::same(crate::theme::RADIUS_SMALL), kit_bg, kit_stroke, StrokeKind::Inside);
    if let Some(tex) = crate::chrome::icon(ui.ctx(), "Package") {
        let r = Rect::from_center_size(kit_rect.center(), vec2(KIT_ICON_PX, KIT_ICON_PX));
        kit_painter.image(tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), kit_ink);
    }

    drums_resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, open, drums_on, "Drums"));
    let drums_clicked = drums_resp.on_hover_text(hint).clicked();

    kit_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, open, "Kit ▾"));
    let kit_resp = kit_resp.on_hover_text("Kit actions (Drum Map Setup, Rebuild, Hitsound Pack)");
    egui::Popup::menu(&kit_resp).show(|ui| {
        crate::theme::menu(ui);
        if has_drum_vst {
            if ui.button("Rebuild from instrument…").clicked() {
                state.open_rebuild_dialog(app, drums);
                ui.close();
            }
            if ui.button("Make hitsound pack from kit…").clicked() {
                state.open_pack_dialog(app, drums);
                ui.close();
            }
            ui.separator();
            if ui.button("Drum Map Setup…").clicked() {
                state.setup = true;
                ui.close();
            }
            if ui.button("Open plugin editor").clicked() {
                let result = app.open_drum_vst_editor();
                crate::drums::report(app, result);
                ui.close();
            }
        } else {
            if ui.button("Drum Map Setup…").clicked() {
                state.setup = true;
                ui.close();
            }
            ui.separator();
            crate::controls::add_enabled(ui, false, egui::Button::new("Rebuild from instrument…")).on_disabled_hover_text("Load a Drum VST3 instrument first.");
            crate::controls::add_enabled(ui, false, egui::Button::new("Make hitsound pack from kit…"))
                .on_disabled_hover_text("Load a Drum VST3 instrument first.");
        }
    });

    (drums_clicked, kit_open)
}

/// The Hitsounds / Drums / Keysounds switch (pinned Left Modes well in `ribbon.rs`).
/// When `compact` is `true`, renders icon-only pills while preserving tooltips and AccessKit labels.
/// True when Keysounds mode was just entered.
#[expect(clippy::too_many_arguments, reason = "mode switcher coordinates app, drum view, and ribbon state")]
pub fn mode_bar_compact(
    ui: &mut egui::Ui,
    app: &mut Application,
    drums: &mut DrumView,
    view: Option<&DrumViewSnapshot>,
    state: &mut crate::drums::DrumUi,
    keys: &mut bool,
    preset: WorkspacePreset,
    compact: bool,
) -> bool {
    if state.scanning {
        crate::drums::poll_scan(app, state);
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
    }
    let enabled = view.is_some_and(|v| v.enabled);
    let open = app.document().is_some();
    let has_drum_vst = app.drum_vst().is_some();

    let hs_tip = if compact { "Hitsounds: the hitsound lanes" } else { "The hitsound lanes" };
    if standard_mode_pill(ui, Mode::Hitsounds, "ModeHitsounds", "Hitsounds", !enabled && !*keys, open, compact).on_hover_text(hs_tip).clicked() {
        *keys = false;
        if enabled {
            crate::drums::set_view(app, drums, false);
        }
    }

    let drums_on = enabled && !*keys;
    let hint = match (compact, enabled) {
        (true, true) => "Drums: Drum Map Setup, which lane each drum plays",
        (true, false) => "Drums: show the lanes as drum rows",
        (false, true) => "Drum Map Setup: which lane each drum plays",
        (false, false) => "Show the lanes as drum rows",
    };
    let drums_clicked = if should_show_inline_kit(open, drums_on, *keys, preset, has_drum_vst) {
        drums_with_inline_kit(ui, app, drums, state, drums_on, open, has_drum_vst, compact, hint).0
    } else {
        standard_mode_pill(ui, Mode::Drums, "ModeDrums", "Drums", drums_on, open, compact).on_hover_text(hint).clicked()
    };
    if drums_clicked {
        if enabled && !*keys {
            state.setup = true;
        } else if !enabled {
            crate::drums::set_view(app, drums, true);
        }
        *keys = false;
    }

    let ks_tip = if compact { "Keysounds: melodic keysounding (piano roll)" } else { "Melodic keysounding (piano roll)" };
    let entered = standard_mode_pill(ui, Mode::Keysounds, "ModeKeysounds", "Keysounds", *keys, open, compact).on_hover_text(ks_tip).clicked() && !*keys;
    if entered {
        *keys = true;
    }
    entered
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_c_colors_match_mockup_and_use_flat_alpha_without_glow() {
        let hs = Mode::Hitsounds.palette();
        assert_eq!(hs.accent, Color32::from_rgb(251, 113, 133));
        assert_eq!(hs.text, Color32::from_rgb(254, 205, 211));

        let dr = Mode::Drums.palette();
        assert_eq!(dr.accent, Color32::from_rgb(245, 158, 11));
        assert_eq!(dr.text, Color32::from_rgb(253, 230, 138));

        let ks = Mode::Keysounds.palette();
        assert_eq!(ks.accent, Color32::from_rgb(45, 212, 191));
        assert_eq!(ks.text, Color32::from_rgb(153, 246, 228));

        assert_eq!(active_fill(dr.accent), Color32::from_rgba_unmultiplied(245, 158, 11, 41));
        assert_eq!(active_border(dr.accent), Color32::from_rgba_unmultiplied(245, 158, 11, 122));

        let pill = Rect::from_min_size(pos2(10.0, 20.0), vec2(80.0, 26.0));
        let bar = accent_bar_rect(pill, false);
        assert_eq!(bar.left(), 17.0);
        assert_eq!(bar.right(), 83.0);
        assert_eq!(bar.height(), 2.0);
        assert_eq!(bar.bottom(), pill.bottom());
    }

    #[test]
    fn inline_kit_visibility_respects_focus_studio_and_vst_presence() {
        assert!(!should_show_inline_kit(false, false, false, WorkspacePreset::Studio, true), "no map open");
        assert!(!should_show_inline_kit(true, false, true, WorkspacePreset::Studio, true), "hidden in Keysounds");
        assert!(should_show_inline_kit(true, false, false, WorkspacePreset::Focus, true), "legacy profiles also get Studio controls");
        assert!(should_show_inline_kit(true, false, false, WorkspacePreset::Studio, true), "shown in Studio Hitsounds when Drum VST loaded");
        assert!(should_show_inline_kit(true, true, false, WorkspacePreset::Focus, false), "shown in Focus Drums");
        assert!(should_show_inline_kit(true, true, false, WorkspacePreset::Studio, false), "shown in Studio Drums");
    }
}

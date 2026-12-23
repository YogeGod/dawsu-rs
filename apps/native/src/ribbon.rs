//! Edge-pinned compact/full workspace ribbon (Wave 2 `W2-Q4`):
//! - **Pinned Left** (outside horizontal scroll): `Modes` well (`Hitsounds | Drums | Keysounds`).
//! - **Center** (horizontal `ScrollArea`): conditional Drum VST3 slot -> `Event Color` swatch ->
//!   `Tools` -> `Vol` (always full, immediately after `Tools` per `M2`) -> `Audition` + `Object lines`
//!   -> `Playhead` -> `Snap` + Grid `▾` -> conditional Keysounds `Ghosts` + `Typing` well.
//! - **Pinned Right** (outside horizontal scroll): `Compact toolbar` (`30×30`) + `4 px` gap +
//!   3-zone switches well (`Left Inspector`, `Volume and Mixer`, `Right Zone`).
//! - **Narrow window** ([`RibbonFit`], R-TOOLBAR-COLLAPSE): labels become icons, then the snap
//!   slider gets shorter, then the least-used groups move to a `…` menu at the end of Center.
//!   `Vol` stays in the row at every width.

use crate::{chrome, color_popover, drums, keysounds, popovers, roll, snap, theme, timeline, tools, workspace_preset};
use dawsu_application::{
    Application,
    drum_view::{DrumView, DrumViewSnapshot},
    view::SceneSnapshot,
};
use eframe::egui::{self, Color32, CornerRadius, Rect, Sense, Stroke, Vec2, pos2, vec2};

mod overflow;
use overflow::overflow_menu;

/// Fixed ribbon bar height matching `#editor-ribbon`.
pub const RIBBON_HEIGHT: f32 = 44.0;
pub(crate) const STACK_WIDTH: f32 = 720.0;

pub(crate) fn ribbon_height(width: f32) -> f32 {
    if width < 580. { 2. * RIBBON_HEIGHT } else { RIBBON_HEIGHT }
}
const COMPACT_BTN_SIZE: Vec2 = vec2(30.0, 30.0);
const ZONE_BTN_SIZE: Vec2 = vec2(28.0, 26.0);
const RIGHT_INNER_GAP: f32 = 4.0;
/// Exact width of the pinned right group: `30×30` Compact button + `4 px` gap + the Zone well
/// (`3 px` margins + 3 × `28 px` toggles + 2 control gaps).
pub const RIGHT_GROUP_WIDTH: f32 = COMPACT_BTN_SIZE.x + RIGHT_INNER_GAP + (6.0 + 3.0 * ZONE_BTN_SIZE.x + 2.0 * theme::CONTROL_GAP);

/// The small editor keeps the toolbar on one line. Menus stay full size.
pub(crate) fn small_row(ui: &egui::Ui) -> bool {
    ui.ctx().content_rect().width() < STACK_WIDTH && !egui::containers::menu::is_in_menu(ui)
}

/// Keep the old grip and hit margins without painting nested black capsules.
pub(crate) fn group_row<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let small = small_row(ui) || crate::strip::separate_panel_row(ui.ctx());
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(if small { 0 } else { 3 }, 2))
        .show(ui, |ui| {
            ui.set_height(28.);
            ui.spacing_mut().item_spacing.x = if small { 2. } else { theme::CONTROL_GAP };
            ui.horizontal_centered(add).inner
        })
        .inner
}

/// A lit workspace button: a wash of the accent, its edge, and the accent for its icon and text,
/// which reads on that wash in every color scheme.
pub(crate) fn active_face(p: &theme::Palette) -> (Color32, Stroke, Color32) {
    if *p == theme::DARK {
        return (Color32::from_rgb(24, 52, 65), Stroke::new(1., Color32::from_rgb(47, 85, 104)), p.accent);
    }
    let fill = p.canvas.lerp_to_gamma(p.accent_mark(), 0.3);
    let ink = p.accent_text_on(fill);
    (fill, Stroke::new(1., fill.lerp_to_gamma(ink, 0.5)), ink)
}

/// Actions the workspace ribbon asks `Native` to perform after rendering.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct RibbonAsk {
    pub toggle_mixer: bool,
    pub entered_keysounds: bool,
    pub lanes_changed: bool,
}

/// Borrowed application and shell state needed to render the 3-region workspace ribbon.
pub struct RibbonCtx<'a> {
    pub app: &'a mut Application,
    pub scene: Option<&'a SceneSnapshot>,
    pub drums: &'a mut DrumView,
    pub drum_view: Option<&'a DrumViewSnapshot>,
    pub drum_ui: &'a mut drums::DrumUi,
    pub keys_mode: &'a mut bool,
    pub snap_group: Option<snap::Group>,
    pub lanes: &'a timeline::Lanes,
    pub lane_options: &'a mut popovers::LaneOptions,
    pub follow: &'a mut crate::follow_ui::FollowState,
    pub roll: &'a mut roll::Roll,
    pub color_popover: &'a mut color_popover::ColorPopoverState,
    pub mixer_active: bool,
}

/// Partitions `row_rect` into non-overlapping `(left_rect, center_rect, right_rect)` slices:
/// `right_rect` is anchored flush right, `left_rect` flush left (clamped before `right_rect`),
/// and `center_rect` spans the remaining middle region with non-negative width.
pub fn partition_ribbon_rects(row_rect: Rect, left_width: f32, right_width: f32, gap: f32) -> (Rect, Rect, Rect) {
    let left_w = left_width.max(0.0);
    let right_w = right_width.max(0.0);
    let gap = gap.max(0.0);
    let right_left = (row_rect.right() - right_w).max(row_rect.left());
    let right_rect = Rect::from_min_max(pos2(right_left, row_rect.top()), row_rect.right_bottom());
    let left_right = (row_rect.left() + left_w).min(right_rect.left());
    let left_rect = Rect::from_min_max(row_rect.left_top(), pos2(left_right, row_rect.bottom()));
    let center_left = (left_rect.right() + gap).min(right_rect.left());
    let center_right = if right_w == 0. { row_rect.right() } else { (right_rect.left() - gap).max(center_left) };
    let center_rect = Rect::from_min_max(pos2(center_left, row_rect.top()), pos2(center_right, row_rect.bottom()));
    (left_rect, center_rect, right_rect)
}

/// Renders the `44 px` top workspace ribbon panel with edge-pinned Left Modes, scrollable Center
/// toolbar, and edge-pinned Right Compact + Zone toggles.
pub fn show(ui: &mut egui::Ui, ctx: RibbonCtx<'_>) -> RibbonAsk {
    let p = theme::palette();
    let compact = ctx.app.preferences().compact_toolbar;
    let h_margin: i8 = if small_row(ui) {
        4
    } else if compact || ui.ctx().content_rect().width() < 1680.0 {
        8
    } else {
        12
    };
    let margin_px = f32::from(h_margin);
    egui::Panel::top("transport")
        .exact_size(ribbon_height(ui.available_width()))
        .frame(egui::Frame::new().fill(p.chrome).inner_margin(egui::Margin::symmetric(h_margin, 0)))
        .show(ui, |ui| {
            let ask = show_contents(ui, ctx);
            let bar = ui.max_rect();
            let y = bar.bottom() - 0.5;
            ui.painter().line_segment([pos2(bar.left() - margin_px, y), pos2(bar.right() + margin_px, y)], Stroke::new(1.0, p.toolbar_border()));
            ask
        })
        .inner
}

/// Renders the 3-region ribbon inside an already-allocated `row_rect` (used by [`show`] and unit tests).
pub(crate) fn show_contents(ui: &mut egui::Ui, mut ctx: RibbonCtx<'_>) -> RibbonAsk {
    let pref_compact = ctx.app.preferences().compact_toolbar;
    let preset = dawsu_application::WorkspacePreset::Studio;
    // Keep Vol, Snap and the Keysounds instrument available alongside the panel switches.
    let mut row_rect = ui.max_rect();
    let stacked = row_rect.height() >= 2. * RIBBON_HEIGHT - 1.;
    if stacked {
        row_rect.set_height(RIBBON_HEIGHT);
    }
    crate::toolbar_groups::load(ui.ctx(), ctx.app.data_root());
    // Narrow-window fit: the level comes from the widths measured for this content (`fit.rs`).
    let fit_id = egui::Id::unique("dawsu-ribbon-fit");
    let vis_before = ribbon_vis(&ctx, preset);
    let small = small_row(ui);
    let panel_row = ctx.scene.is_some() && crate::strip::separate_panel_row(ui.ctx());
    let allow_named_modes = stacked || (row_rect.width() >= 910. && !vis_before.drum_instrument && !vis_before.keysound_instrument);
    let fit_key = {
        use std::hash::{Hash, Hasher};
        let mut h = std::hash::DefaultHasher::new();
        (
            preset == dawsu_application::WorkspacePreset::Studio,
            *ctx.keys_mode,
            pref_compact,
            vis_before,
            stacked,
            allow_named_modes,
            panel_row,
            small,
            crate::fit::label_band(ui.ctx()),
            crate::toolbar_groups::fit_hash(ui.ctx()),
        )
            .hash(&mut h);
        h.finish()
    };
    let level = if (panel_row || small) && !stacked { FIT_LEVELS - 1 } else { crate::fit::level(ui.ctx(), fit_id, fit_key, FIT_LEVELS, row_rect.width()) };
    let fit = RibbonFit::at(level);
    // The last step moves the Compact toolbar button into the `…` menu.
    let compact_pinned = fit.overflow < 5;
    let zone_width = if panel_row {
        0.
    } else if small {
        3. * 23. + 2. * 2.
    } else {
        RIGHT_GROUP_WIDTH - COMPACT_BTN_SIZE.x - RIGHT_INNER_GAP
    };
    let right_w = zone_width + if compact_pinned { COMPACT_BTN_SIZE.x + RIGHT_INNER_GAP } else { 0. };
    let compact = pref_compact || fit.icons;
    let gap = if panel_row && allow_named_modes {
        7.
    } else if fit.overflow >= 5 {
        theme::SPACE_XS
    } else if ui.ctx().content_rect().width() < 1680.0 || vis_before.drum_instrument || vis_before.keysound_instrument {
        theme::CONTROL_GAP
    } else {
        15.
    };
    let (_, _, right_rect) = partition_ribbon_rects(row_rect, 0.0, right_w, gap);

    let mut ask = RibbonAsk::default();
    let mut measured_left_w = 0.0;

    // 1. Pinned Left: Modes well rendered directly on `ui` (OUTSIDE horizontal scroll).
    let left_cap = Rect::from_min_max(row_rect.left_top(), pos2(right_rect.left(), row_rect.bottom()));
    if left_cap.width() > 1.0 {
        // Keep the names when modes have their own row or the centre can
        // shrink first. Explicit Compact and per-group overrides still win.
        let mode_icons = pref_compact || (fit.icons && !allow_named_modes);
        let left_out = ui.scope_builder(egui::UiBuilder::new().id_salt("ribbon-left").max_rect(left_cap), |ui| {
            ui.set_clip_rect(left_cap);
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let entered = crate::toolbar_groups::group(ui, "modes", "Modes", mode_icons, gap, |ui, compact| {
                    group_row(ui, |ui| crate::mode_tabs::mode_bar_compact(ui, ctx.app, ctx.drums, ctx.drum_view, ctx.drum_ui, ctx.keys_mode, preset, compact))
                });
                (entered, (ui.min_rect().right() - row_rect.left()).max(0.0))
            })
            .inner
        });
        ask.entered_keysounds = left_out.inner.0;
        measured_left_w = left_out.inner.1;
    }

    let (left_rect, mut center_rect, right_rect) = partition_ribbon_rects(row_rect, measured_left_w, right_w, gap);
    if stacked {
        center_rect = row_rect.translate(egui::vec2(0., RIBBON_HEIGHT));
    }
    crate::tour_targets::record(ui.ctx(), crate::tour_targets::TourTarget::RibbonModes, left_rect);
    crate::tour_targets::record(ui.ctx(), crate::tour_targets::TourTarget::RibbonCenter, center_rect);
    crate::tour_targets::record(ui.ctx(), crate::tour_targets::TourTarget::RibbonPanels, right_rect);
    // Recompute visibility after `ribbon-left` so switching Modes swaps the instrument well on the same frame.
    let vis_after = ribbon_vis(&ctx, preset);
    let (mut vis, mut more) = fit.apply(vis_after);
    if panel_row && more.audition && !*ctx.keys_mode && !vis_before.drum_instrument {
        vis.audition = true;
        more.audition = false;
    }
    let mut content_w = 0.0;

    // 2. Center: Horizontally scrollable toolbar strip strictly clamped between Left and Right.
    if center_rect.width() > 1.0 {
        ui.scope_builder(egui::UiBuilder::new().id_salt("ribbon-center").max_rect(center_rect), |ui| {
            ui.set_clip_rect(center_rect);
            ui.style_mut().spacing.scroll.bar_width = 5.0;
            egui::ScrollArea::horizontal()
                .id_salt("editor-ribbon")
                .max_width(center_rect.width())
                .auto_shrink([false, false])
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
                .show(ui, |ui| {
                    ui.set_min_height(center_rect.height());
                    let row = ui.horizontal_centered(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        if vis.keysound_instrument {
                            let kr = ui
                                .scope(|ui| {
                                    let well = |ui: &mut egui::Ui, compact| roll::show_instrument_well(ui, ctx.app, ctx.roll, compact);
                                    crate::toolbar_groups::group(ui, "keysound-instrument", "Instrument", compact, gap, well);
                                })
                                .response
                                .rect;
                            crate::tour_targets::record(ui.ctx(), crate::tour_targets::TourTarget::RibbonKeysoundInstrument, kr);
                            ui.add_space(gap);
                        } else {
                            if vis.drum_instrument {
                                let mut drew = false;
                                let dr = ui
                                    .scope(|ui| {
                                        drew = drums::drum_instrument_well(ui, ctx.app, ctx.drums, ctx.drum_view, ctx.drum_ui, *ctx.keys_mode);
                                    })
                                    .response
                                    .rect;
                                if drew {
                                    crate::tour_targets::record(ui.ctx(), crate::tour_targets::TourTarget::RibbonDrumInstrument, dr);
                                    ui.add_space(gap);
                                }
                            }
                            if !more.default_mode {
                                let well = |ui: &mut egui::Ui, compact| default_hitsound_mode_well(ui, ctx.app, compact);
                                crate::toolbar_groups::group(ui, "default-mode", "Default hitsounding", compact, gap, well);
                                ui.add_space(gap);
                            }
                        }
                        if vis.event_color {
                            let color_r = ui
                                .scope(|ui| {
                                    crate::toolbar_groups::group(ui, "event-color", "Event Color", compact, gap, |ui, compact| {
                                        color_popover::toolbar_event_color_well(ui, ctx.app, ctx.scene, ctx.roll, *ctx.keys_mode, ctx.color_popover, compact)
                                    });
                                })
                                .response
                                .rect;
                            crate::tour_targets::record(ui.ctx(), crate::tour_targets::TourTarget::RibbonColor, color_r);
                            ui.add_space(gap);
                        }
                        if tools::show_compact(
                            ui,
                            ctx.app,
                            ctx.scene,
                            *ctx.keys_mode,
                            &mut ctx.roll.tool,
                            ctx.snap_group,
                            ctx.lanes,
                            ctx.lane_options,
                            ctx.follow,
                            compact,
                            vis,
                        ) {
                            ask.lanes_changed = true;
                        }
                        if *ctx.keys_mode && !more.keysound_toggles {
                            ui.add_space(gap);
                            let kt = ui
                                .scope(|ui| {
                                    let well = |ui: &mut egui::Ui, compact| keysounds_toggles_well(ui, ctx.app, ctx.roll, compact);
                                    crate::toolbar_groups::group(ui, "keysound-toggles", "Ghosts and Typing", compact, gap, well);
                                })
                                .response
                                .rect;
                            crate::tour_targets::record(ui.ctx(), crate::tour_targets::TourTarget::RibbonKeysoundToggles, kt);
                        }
                        if more.any() {
                            ui.add_space(gap);
                            overflow_menu(ui, &mut ctx, more);
                        }
                    });
                    content_w = row.response.rect.width();
                });
        });
    }
    let collapsing = if (panel_row || small) && !stacked {
        false
    } else if vis_after == vis_before {
        let pinned = measured_left_w + gap + right_w;
        let needed = if stacked { pinned.max(content_w) } else { pinned + gap + content_w };
        crate::fit::record(ui.ctx(), fit_id, level, needed, row_rect.width())
    } else {
        ui.ctx().request_repaint();
        false
    };
    // The drum instrument list asked to open (PR #174) opened at the step the row keeps: done.
    if std::mem::take(&mut ctx.drum_ui.opened_picker) && !collapsing && !ui.ctx().will_discard() {
        ctx.drum_ui.force_open_picker = false;
    }

    // 3. Pinned Right: Compact toggle + 3-zone switches well.
    if right_rect.width() > 1.0 {
        ui.scope_builder(egui::UiBuilder::new().id_salt("ribbon-right").max_rect(right_rect), |ui| {
            ui.set_clip_rect(right_rect);
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                // The toggle shows and flips the preference, not the narrow-window fit.
                if compact_pinned {
                    if compact_toggle_button(ui, pref_compact).clicked() {
                        ctx.app.set_compact_toolbar(!pref_compact);
                    }
                    ui.add_space(RIGHT_INNER_GAP);
                }
                if !panel_row && zone_switches_well(ui, ctx.app, ctx.mixer_active) {
                    ask.toggle_mixer = true;
                }
            });
        });
    }

    ask
}

fn ribbon_vis(ctx: &RibbonCtx<'_>, preset: dawsu_application::WorkspacePreset) -> workspace_preset::RibbonVisibility {
    workspace_preset::ribbon_visibility(
        preset,
        ctx.drum_view.is_some_and(|v| v.enabled),
        *ctx.keys_mode,
        ctx.app.drum_vst().is_some(),
        ctx.drum_ui.picker_wanted(),
    )
}

/// The ribbon's narrow-window steps, `0` (as the preferences say) to the most collapsed.
pub(crate) const FIT_LEVELS: usize = 8;

/// What one narrow-window step does: labels become icons with tooltips first, then the snap
/// slider gets shorter, then the least-used groups move to the `…` menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RibbonFit {
    pub icons: bool,
    pub narrow_snap: bool,
    /// `1`: the Playhead controls go to `…`; `2`: also Event Color and Object lines (with Playhead,
    /// Studio's extras); `3`: also Default hitsounding, Audition and Keysounds Ghosts / Typing;
    /// `4`: also the Drum VST3 slot; `5`: also the Compact toolbar button from the pinned right (the
    /// labels are icons already at that step). `Vol` never moves: it stays in the row at every
    /// width.
    pub overflow: u8,
}

/// The groups the `…` menu holds at the current step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Overflow {
    pub event_color: bool,
    pub object_lines: bool,
    pub playhead: bool,
    pub default_mode: bool,
    pub audition: bool,
    pub keysound_toggles: bool,
    pub drum_instrument: bool,
    pub compact_toggle: bool,
}

impl Overflow {
    pub(crate) fn any(self) -> bool {
        self != Overflow::default()
    }
}

impl RibbonFit {
    pub(crate) fn at(level: usize) -> Self {
        RibbonFit { icons: level >= 1, narrow_snap: level >= 2, overflow: level.saturating_sub(2).min(5) as u8 }
    }

    /// The toolbar's visibility at this step and the groups moved to the `…` menu.
    pub(crate) fn apply(self, vis: workspace_preset::RibbonVisibility) -> (workspace_preset::RibbonVisibility, Overflow) {
        let mut shown = workspace_preset::RibbonVisibility { narrow_snap: self.narrow_snap, tight: self.overflow >= 5, ..vis };
        let mut more = Overflow::default();
        if self.overflow >= 1 {
            (more.playhead, shown.playhead) = (vis.playhead, false);
        }
        if self.overflow >= 2 {
            (more.event_color, more.object_lines) = (vis.event_color, vis.object_lines);
            (shown.event_color, shown.object_lines) = (false, false);
        }
        if self.overflow >= 3 {
            more.default_mode = !vis.keysound_instrument;
            more.keysound_toggles = vis.keysound_instrument;
            (more.audition, shown.audition) = (vis.audition, false);
        }
        if self.overflow >= 4 {
            (more.drum_instrument, shown.drum_instrument) = (vis.drum_instrument, false);
        }
        more.compact_toggle = self.overflow >= 5;
        (shown, more)
    }
}

/// The screen-reader name of the toolbar's `…` button.
pub const MORE_TOOLBAR: &str = "More toolbar controls";

pub(super) fn default_hitsound_mode_well(ui: &mut egui::Ui, app: &mut Application, compact: bool) {
    let p = theme::palette();
    let on = app.default_hitsound_mode();
    let busy = app.is_busy() || app.is_stroke_open();
    let narrow = compact || (!egui::containers::menu::is_in_menu(ui) && ui.ctx().content_rect().width() < 1680.0);
    let mut draw_btn = |ui: &mut egui::Ui| {
        let label = "Default";
        let font = theme::semibold(13.0);
        let (lit, _, lit_ink) = active_face(&p);
        let ink = if busy {
            p.disabled
        } else if on {
            lit_ink
        } else {
            p.text
        };
        let galley = (!narrow).then(|| ui.painter().layout_no_wrap(label.into(), font, ink));
        let total_w = galley.as_ref().map_or(24.0, |g| g.size().x + 48.0);
        let (rect, resp) = ui.allocate_exact_size(vec2(total_w, 28.0), if busy { Sense::hover() } else { Sense::click() });
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, !busy, on, "Default hitsounding"));
        let fill = if on {
            lit
        } else if !busy && resp.hovered() {
            p.hover
        } else {
            p.control
        };
        if fill != Color32::TRANSPARENT {
            ui.painter().rect_filled(rect, CornerRadius::same(theme::RADIUS_SMALL), fill);
        }
        let stroke = if on {
            Stroke::new(1.0, lit_ink)
        } else if narrow {
            Stroke::new(1.0, p.border)
        } else {
            Stroke::NONE
        };
        if stroke != Stroke::NONE {
            ui.painter().rect_stroke(rect, CornerRadius::same(theme::RADIUS_SMALL), stroke, egui::StrokeKind::Inside);
        }
        let icon_center = if narrow { rect.center() } else { pos2(rect.left() + 19.0, rect.center().y) };
        if let Some(tex) = chrome::icon(ui.ctx(), "Layers") {
            ui.painter().image(
                tex.id(),
                Rect::from_center_size(icon_center, Vec2::splat(14.0)),
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                if on { lit_ink } else { ink },
            );
        }
        if let Some(g) = galley {
            ui.painter().galley(pos2(rect.left() + 32.0, rect.center().y - g.size().y * 0.5), g, ink);
        }
        let tip = if on {
            "Default hitsounding (on): uses osu!'s 12 built-in skin sounds only, no custom mixes, and Volume in Line mode"
        } else {
            "Default hitsounding: uses osu!'s 12 built-in skin sounds only, no custom mixes, and switches Volume to Line mode"
        };
        if resp.on_hover_text(tip).clicked() && !busy {
            app.set_default_hitsound_mode(!on);
        }
    };
    if narrow {
        draw_btn(ui);
    } else {
        group_row(ui, draw_btn);
    }
}

fn compact_toggle_button(ui: &mut egui::Ui, compact: bool) -> egui::Response {
    let p = theme::palette();
    let (lit_fill, lit_edge, lit_ink) = active_face(&p);
    let (rect, resp) = ui.allocate_exact_size(COMPACT_BTN_SIZE, Sense::click());
    let fill = if compact {
        lit_fill
    } else if resp.hovered() {
        p.hover
    } else {
        p.control
    };
    let stroke = if compact { lit_edge } else { Stroke::new(1.0, p.border) };
    let ink = if compact {
        lit_ink
    } else if resp.hovered() {
        p.text
    } else {
        p.secondary
    };
    ui.painter().rect(rect, CornerRadius::same(theme::RADIUS_SMALL), fill, stroke, egui::StrokeKind::Inside);
    if let Some(tex) = chrome::icon(ui.ctx(), "ChevronsDownUp") {
        let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(15.0));
        ui.painter().image(tex.id(), icon_rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), ink);
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, compact, "Compact toolbar"));
    let tip = if compact { "Compact toolbar (on): show full text labels" } else { "Compact toolbar: icon-only pills" };
    resp.on_hover_text(tip)
}

/// Pinned Right 3-zone switch well (`Inspector` | `Volume and Mixer` | `Right Zone`).
/// Returns `true` when the `"Volume and Mixer"` toggle was clicked.
fn zone_switches_well(ui: &mut egui::Ui, app: &mut Application, mixer_active: bool) -> bool {
    let p = theme::palette();
    let show_inspector = crate::panel_sizes::compact_visible(ui.ctx(), "inspector").unwrap_or(app.preferences().show_inspector);
    let show_browser = crate::panel_sizes::compact_visible(ui.ctx(), "browser").unwrap_or(app.preferences().show_browser);
    let mut toggle_mixer = false;

    group_row(ui, |ui| {
        let zones = [
            ("PanelLeft", show_inspector, "Left Inspector", "Toggle Left Inspector panel", 0u8),
            ("Sliders", mixer_active, "Volume and Mixer", "Toggle Volume and Mixer drawer", 1u8),
            ("PanelRight", show_browser, "Side Panel", "Toggle Side Panel (Media, History, Bookmarks, Difficulty)", 2u8),
        ];
        for (icon, on, label, tip, which) in zones {
            let (fill, stroke, lit) = active_face(&p);
            let ink = if on { lit } else { p.muted };
            let size = if small_row(ui) { vec2(23., 28.) } else { ZONE_BTN_SIZE };
            let btn = chrome::icon_button(ui, icon, size, 15.0, Color32::TRANSPARENT, fill, on, ink);
            if on {
                chrome::squircle_stroke(ui.painter(), btn.rect.shrink(2.), theme::CONTROL, stroke);
            }
            btn.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, label));
            let btn = btn.on_hover_text(tip);
            if btn.clicked() {
                if which != 1 && crate::panel_sizes::toggle_compact(ui.ctx(), if which == 0 { "inspector" } else { "browser" }, Some(btn.id)) {
                    continue;
                }
                match which {
                    0 => {
                        app.update_preferences(|pr| pr.show_inspector = !show_inspector);
                        app.save_preferences();
                    }
                    1 => toggle_mixer = true,
                    _ => {
                        app.update_preferences(|pr| pr.show_browser = !show_browser);
                        app.save_preferences();
                    }
                }
            }
        }
    });
    toggle_mixer
}

pub(super) fn keysounds_toggles_well(ui: &mut egui::Ui, app: &mut Application, roll: &mut roll::Roll, compact: bool) {
    let compact = compact || (!egui::containers::menu::is_in_menu(ui) && ui.ctx().content_rect().width() < 1680.0);
    group_row(ui, |ui| {
        let ghosts = chrome::pill_compact(
            ui,
            chrome::Pill { font: 12.0, icon_size: 13.0, lit: true, ..chrome::Pill::new(Some("Ghosts"), "Ghosts", roll.ghosts) },
            compact,
        );
        if ghosts.on_hover_text("The other tracks' notes, greyed").clicked() {
            roll.ghosts = !roll.ghosts;
        }
        let typing_readout = roll.typing.enabled.then(|| keysounds::typing_readout(&roll.typing));
        let typing_label = if !compact && let Some(ref r) = typing_readout { format!("Typing {r}") } else { "Typing".to_string() };
        let typing_tip = match typing_readout {
            Some(r) if compact => format!("Musical Typing ({r}, Alt+K): A to ' play white keys, W E T Y U O P black keys; Z X octave, C V velocity"),
            _ => "Musical Typing (Alt+K): A to ' play white keys, W E T Y U O P black keys; Z X octave, C V velocity".to_string(),
        };
        let typing = chrome::pill_compact(
            ui,
            chrome::Pill { font: 12.0, icon_size: 13.0, lit: true, ..chrome::Pill::new(Some("Keyboard"), &typing_label, roll.typing.enabled) },
            compact,
        );
        if typing.on_hover_text(typing_tip).clicked() {
            roll.toggle_typing(app);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_application::view::snapshot_scene;
    use dawsu_test_support::Scratch;

    fn assert_partition_invariants(width: f32, left_w: f32, right_w: f32, gap: f32) -> (Rect, Rect, Rect) {
        let row = Rect::from_min_size(pos2(12.0, 52.0), vec2(width, RIBBON_HEIGHT));
        let (left, center, right) = partition_ribbon_rects(row, left_w, right_w, gap);
        assert_eq!(left.left(), row.left(), "left must anchor flush left at width={width}");
        assert_eq!(right.right(), row.right(), "right must anchor flush right at width={width}");
        assert!(left.width() >= 0.0, "left width non-negative at width={width}");
        assert!(center.width() >= 0.0, "center width non-negative at width={width}");
        assert!(right.width() >= 0.0, "right width non-negative at width={width}");
        assert!(left.right() <= center.left() + 0.01, "left must not overlap center at width={width}");
        assert!(center.right() <= right.left() + 0.01, "center must not overlap right at width={width}");
        assert!(left.right() <= right.left() + 0.01, "left must not overlap right at width={width}");
        assert_eq!(left.height(), RIBBON_HEIGHT);
        assert_eq!(center.height(), RIBBON_HEIGHT);
        assert_eq!(right.height(), RIBBON_HEIGHT);
        (left, center, right)
    }

    #[test]
    fn partition_ribbon_rects_anchors_edges_and_never_overlaps_across_widths() {
        for width in [1600.0, 1024.0, 900.0, 400.0] {
            let (l, c, r) = assert_partition_invariants(width, 94.0, RIGHT_GROUP_WIDTH, 6.0);
            assert_eq!(l.width(), 94.0);
            assert_eq!(r.width(), RIGHT_GROUP_WIDTH);
            assert_eq!(c.width(), width - 94.0 - RIGHT_GROUP_WIDTH - 12.0);
        }
        // Ultra-narrow edge cases where left + right + 2*gap exceeds row width (full modes = 240 px).
        let (l400, c400, r400) = assert_partition_invariants(400.0, 240.0, RIGHT_GROUP_WIDTH, 8.0);
        assert_eq!(l400.width(), 240.0);
        assert_eq!(r400.width(), RIGHT_GROUP_WIDTH);
        assert_eq!(c400.width(), 400.0 - 240.0 - RIGHT_GROUP_WIDTH - 16.0);

        let (_l200, c200, r200) = assert_partition_invariants(200.0, 240.0, RIGHT_GROUP_WIDTH, 8.0);
        assert_eq!(r200.width(), RIGHT_GROUP_WIDTH);
        assert_eq!(c200.width(), 0.0, "center collapses cleanly to 0 when left+right exceeds row");
    }

    fn open_test_app(name: &str) -> (Scratch, Application) {
        let scratch = Scratch::new(name);
        let map = scratch.path("Artist - Song (Me) [Hard].osu");
        std::fs::write(
            &map,
            "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nVersion:Hard\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n",
        )
        .unwrap();
        let mut app = Application::with_data_root(scratch.path("data"));
        app.request_open(map);
        while app.is_busy() {
            app.poll();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        (scratch, app)
    }

    fn collect_button_rects(out: &egui::FullOutput) -> Vec<(String, Rect)> {
        let update = out.platform_output.accesskit_update.as_ref().expect("accesskit tree");
        update
            .nodes
            .iter()
            .filter_map(|(_, node)| {
                if node.role() != egui::accesskit::Role::Button {
                    return None;
                }
                let label = node.label()?.to_string();
                let bounds = node.bounds()?;
                Some((label, Rect::from_min_max(pos2(bounds.x0 as f32, bounds.y0 as f32), pos2(bounds.x1 as f32, bounds.y1 as f32))))
            })
            .collect()
    }

    #[test]
    fn compact_ribbon_fits_1024px_without_overflow_and_full_keeps_insert_vol_visible() {
        let (_scratch, mut app) = open_test_app("ribbon-layout-fit");
        let scene = snapshot_scene(&app, true).expect("scene");
        let lanes = timeline::lanes_of(&scene);
        let mut drums = DrumView::for_editor();
        let mut drum_ui = drums::DrumUi::default();
        let mut lane_options = popovers::LaneOptions::default();
        let mut follow = crate::follow_ui::FollowState::default();
        let mut roll = roll::Roll::default();
        let mut color_popover = color_popover::ColorPopoverState::default();
        let mut keys_mode = false;

        let ctx = egui::Context::default();
        theme::apply(&ctx);
        ctx.enable_accesskit();

        let mut render_at = |app: &mut Application, width: f32, keys_mode: &mut bool, roll: &mut roll::Roll| {
            let raw = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 640.0))), ..Default::default() };
            let mut out = ctx.run_ui(raw, |ui| {
                let _ = show(
                    ui,
                    RibbonCtx {
                        app,
                        scene: Some(&scene),
                        drums: &mut drums,
                        drum_view: None,
                        drum_ui: &mut drum_ui,
                        keys_mode,
                        snap_group: None,
                        lanes: &lanes,
                        lane_options: &mut lane_options,
                        follow: &mut follow,
                        roll,
                        color_popover: &mut color_popover,
                        mixer_active: false,
                    },
                );
            });
            out.textures_delta.clear();
            collect_button_rects(&out)
        };

        // 1. Full mode at 1024 px: "Insert volume presets" must lie cleanly inside viewport left of Pinned Right.
        app.set_compact_toolbar(false);
        let _ = render_at(&mut app, 1024.0, &mut keys_mode, &mut roll);
        let full_btns = render_at(&mut app, 1024.0, &mut keys_mode, &mut roll);
        let find_btn = |btns: &[(String, Rect)], label: &str| -> Rect {
            let found: Vec<Rect> = btns.iter().filter(|(l, _)| l == label).map(|(_, r)| *r).collect();
            assert_eq!(found.len(), 1, "expected exactly 1 button {label:?}, found {found:?} (all={btns:?})");
            found[0]
        };
        let vol_full = find_btn(&full_btns, "Insert volume presets");
        let compact_full = find_btn(&full_btns, "Compact toolbar");
        assert!(
            vol_full.right() <= compact_full.left(),
            "Full mode at 1024 px must keep Insert volume presets ({vol_full:?}) visible left of Compact ({compact_full:?})"
        );

        // 2. Compact mode at 1024 px (Hitsounds): every control fits cleanly left of Pinned Right with zero scroll!
        app.set_compact_toolbar(true);
        let _ = render_at(&mut app, 1024.0, &mut keys_mode, &mut roll);
        let compact_btns = render_at(&mut app, 1024.0, &mut keys_mode, &mut roll);
        let compact_btn = find_btn(&compact_btns, "Compact toolbar");
        let right_zone_btn = find_btn(&compact_btns, "Side Panel");
        assert!(right_zone_btn.right() <= 1024.0, "Right Zone must stay inside 1024 px: {right_zone_btn:?}");

        for label in [
            "Hitsounds",
            "Drums",
            "Keysounds",
            "Default hitsounding",
            "Event Color",
            "Select",
            "Draw",
            "Erase",
            "Insert volume presets",
            "Audition",
            "Object lines",
            "Follow",
            "Center",
            "Return on stop",
        ] {
            let r = find_btn(&compact_btns, label);
            assert!(r.right() <= compact_btn.left(), "Compact 1024 px: {label:?} ({r:?}) must sit strictly left of Pinned Right ({compact_btn:?})");
        }
        // Audition and Object lines remain adjacent inside one well (< 24 px apart).
        let aud = find_btn(&compact_btns, "Audition");
        let obj = find_btn(&compact_btns, "Object lines");
        assert!(
            obj.left() >= aud.right() - 1.0 && obj.left() - aud.right() < 24.0,
            "Audition ({aud:?}) and Object lines ({obj:?}) must stay adjacent in compact mode"
        );
        // Snap mode button ("Grid" or "Objects") must also fit completely left of Pinned Right!
        let snap_mode_rect = compact_btns.iter().find(|(l, _)| l == "Grid" || l == "Objects").map(|(_, r)| *r).expect("Snap Grid/Objects button must render");
        assert!(
            snap_mode_rect.right() <= compact_btn.left(),
            "Compact 1024 px: Snap mode ({snap_mode_rect:?}) must fit left of Pinned Right ({compact_btn:?})"
        );
        // Verify zero horizontal overflow in the ScrollArea: Grid options "▾" (rightmost item in Snap) fits!
        let rightmost_center = compact_btns
            .iter()
            .filter(|(l, _)| !matches!(l.as_str(), "Compact toolbar" | "Left Inspector" | "Volume and Mixer" | "Side Panel"))
            .map(|(_, r)| r.right())
            .fold(0.0f32, f32::max);
        assert!(
            rightmost_center <= compact_btn.left() - 4.0,
            "Compact 1024 px center strip must fit with zero horizontal scroll: rightmost={rightmost_center}, pinned_right_left={}",
            compact_btn.left()
        );

        // 3. Compact mode at 1024 px (Keysounds): Instrument well, Ghosts & Typing all fit cleanly left of Pinned Right!
        keys_mode = true;
        let _ = render_at(&mut app, 1024.0, &mut keys_mode, &mut roll);
        let ks_btns = render_at(&mut app, 1024.0, &mut keys_mode, &mut roll);
        let ks_compact = find_btn(&ks_btns, "Compact toolbar");
        for label in ["Track instrument", "Instrument", "Ghosts", "Typing"] {
            let r = find_btn(&ks_btns, label);
            assert!(r.right() <= ks_compact.left(), "Compact Keysounds 1024 px: {label:?} ({r:?}) must fit left of Pinned Right ({ks_compact:?})");
        }

        // 4. Compact mode at 1024 px (Keysounds) with a long 35-char VST3 name still fits without overflow!
        let _ = app.keysounds_action(&serde_json::json!({ "kind": "add_track", "name": "Lead" }));
        roll.refresh(&mut app);
        if let Some(summary) = roll.summary.as_mut()
            && let Some(t) = std::sync::Arc::make_mut(summary).tracks.first_mut()
        {
            t.has_vst3 = true;
            t.instrument = "Super Long Orchestral Kontakt Piano (vst3-1)".to_string();
        }
        let _ = render_at(&mut app, 1024.0, &mut keys_mode, &mut roll);
        let ks_long_btns = render_at(&mut app, 1024.0, &mut keys_mode, &mut roll);
        let ks_long_compact = find_btn(&ks_long_btns, "Compact toolbar");
        for label in ["Track instrument", "Instrument", "Ghosts", "Typing"] {
            let r = find_btn(&ks_long_btns, label);
            assert!(
                r.right() <= ks_long_compact.left(),
                "Compact Keysounds 1024 px (long VST3 name): {label:?} ({r:?}) must fit left of Pinned Right ({ks_long_compact:?})"
            );
        }
    }

    #[test]
    fn pinned_right_buttons_toggle_compact_zones_and_mixer_ask() {
        let (_scratch, mut app) = open_test_app("ribbon-right-actions");
        let scene = snapshot_scene(&app, true).expect("scene");
        let lanes = timeline::lanes_of(&scene);
        let mut drums = DrumView::for_editor();
        let mut drum_ui = drums::DrumUi::default();
        let mut lane_options = popovers::LaneOptions::default();
        let mut follow = crate::follow_ui::FollowState::default();
        let mut roll = roll::Roll::default();
        let mut color_popover = color_popover::ColorPopoverState::default();
        let mut keys_mode = false;

        let ctx = egui::Context::default();
        theme::apply(&ctx);
        ctx.enable_accesskit();

        let mut step = |app: &mut Application, events: Vec<egui::Event>| -> (RibbonAsk, Vec<(String, Rect)>) {
            let raw = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1280.0, 640.0))), events, ..Default::default() };
            let mut ask = RibbonAsk::default();
            let mut out = ctx.run_ui(raw, |ui| {
                ask = show(
                    ui,
                    RibbonCtx {
                        app,
                        scene: Some(&scene),
                        drums: &mut drums,
                        drum_view: None,
                        drum_ui: &mut drum_ui,
                        keys_mode: &mut keys_mode,
                        snap_group: None,
                        lanes: &lanes,
                        lane_options: &mut lane_options,
                        follow: &mut follow,
                        roll: &mut roll,
                        color_popover: &mut color_popover,
                        mixer_active: false,
                    },
                );
            });
            out.textures_delta.clear();
            (ask, collect_button_rects(&out))
        };

        let (_, btns) = step(&mut app, vec![]);
        let center_of = |label: &str| btns.iter().find(|(l, _)| l == label).map(|(_, r)| r.center()).unwrap_or_else(|| panic!("missing button {label:?}"));

        let click = |pos: egui::Pos2| {
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE },
                egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE },
            ]
        };

        let before_compact = app.preferences().compact_toolbar;
        let _ = step(&mut app, click(center_of("Compact toolbar")));
        assert_eq!(app.preferences().compact_toolbar, !before_compact, "Compact toolbar button must toggle pref");

        let before_insp = app.preferences().show_inspector;
        let _ = step(&mut app, click(center_of("Left Inspector")));
        assert_eq!(app.preferences().show_inspector, !before_insp, "Left Inspector button must toggle show_inspector");

        let (mixer_ask, _) = step(&mut app, click(center_of("Volume and Mixer")));
        assert!(mixer_ask.toggle_mixer, "Volume and Mixer button must set RibbonAsk::toggle_mixer");

        let before_rz = app.preferences().show_browser;
        let _ = step(&mut app, click(center_of("Side Panel")));
        assert_eq!(app.preferences().show_browser, !before_rz, "Right Zone button must toggle show_browser");
    }

    /// Build 3 findings 57/11 (T7) and 9 (T8), in the real window.
    mod chrome_journey {
        use crate::smoke_tests::{build_harness, copy_synthetic_multi_diff, open_copied_map};
        use dawsu_application::WorkspacePreset;
        use dawsu_test_support::Scratch;
        use eframe::egui::{self, accesskit::Role};
        use egui_kittest::kittest::Queryable;

        #[test]
        fn space_plays_after_a_button_click_and_does_not_press_the_button_again() {
            let scratch = Scratch::new("kittest-space-after-click");
            let (source, _) = copy_synthetic_multi_diff(&scratch);
            let mut harness = build_harness(&scratch);
            open_copied_map(&mut harness, source);
            harness.state_mut().app.set_simulated_playing_for_tests(Some(false));
            harness.get_by_label("Compact toolbar").click();
            harness.run_steps(2);
            // A real click on a button leaves it with the keyboard focus; the test pointer does not.
            harness.get_by_label("Compact toolbar").focus();
            harness.run_steps(2);
            let compact = harness.state().app.preferences().compact_toolbar;
            let button = harness.ctx.memory(|m| m.focused()).expect("the click leaves the button focused");
            // A held Space: one press, then key repeats while it stays down, then the release.
            let space =
                |pressed: bool, repeat: bool| egui::Event::Key { key: egui::Key::Space, physical_key: None, pressed, repeat, modifiers: egui::Modifiers::NONE };
            harness.event(space(true, false));
            harness.run_steps(2);
            assert!(harness.state().app.is_playing(), "Space plays");
            assert_eq!(harness.state().app.preferences().compact_toolbar, compact, "Space does not press the focused button again");
            assert_eq!(harness.ctx.memory(|m| m.focused()), Some(button), "the same button keeps its focus, so the Tab order stays");
            // One repeat: if it toggled, play would stop.
            harness.event(space(true, true));
            harness.step();
            harness.event(space(false, false));
            harness.run_steps(2);
            assert!(harness.state().app.is_playing(), "a held Space toggles play once");
            assert_eq!(harness.state().app.preferences().compact_toolbar, compact, "the repeats do not press the button");
        }

        /// Keysounds mode: plain Space plays with a button focused and keeps the focus; Shift+Space does not play.
        #[test]
        fn space_plays_in_keysounds_with_a_button_focused() {
            let scratch = Scratch::new("kittest-space-keysounds");
            let (source, _) = copy_synthetic_multi_diff(&scratch);
            let mut harness = build_harness(&scratch);
            open_copied_map(&mut harness, source);
            {
                let native = harness.state_mut();
                native.keys_mode = true;
                native.roll.refresh(&mut native.app);
                native.app.set_simulated_playing_for_tests(Some(false));
            }
            harness.run_steps(2);
            harness.get_by_label("Compact toolbar").focus();
            harness.run_steps(2);
            let compact = harness.state().app.preferences().compact_toolbar;
            let button = harness.ctx.memory(|m| m.focused()).expect("the button has the focus");
            harness.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Space);
            harness.run_steps(2);
            assert!(!harness.state().app.is_playing(), "Shift+Space does not play in Keysounds");
            harness.key_press(egui::Key::Space);
            harness.run_steps(2);
            assert!(harness.state().app.is_playing(), "Space plays in Keysounds");
            assert_eq!(harness.state().app.preferences().compact_toolbar, compact, "Space does not press the focused button");
            assert_eq!(harness.ctx.memory(|m| m.focused()), Some(button), "the same button keeps its focus");
        }

        /// Space in a text field types a space and does not play.
        #[test]
        fn space_in_a_text_field_types_and_does_not_play() {
            let scratch = Scratch::new("kittest-space-in-text");
            let (source, _) = copy_synthetic_multi_diff(&scratch);
            let mut harness = build_harness(&scratch);
            open_copied_map(&mut harness, source);
            harness.state_mut().app.set_simulated_playing_for_tests(Some(false));
            harness.state_mut().app.update_preferences(|p| p.show_browser = true);
            harness.run_steps(2);
            // The Browser's search field: a text field in the editor with no dialog open.
            harness.query_all_by_role(Role::TextInput).next().expect("a text field in the editor").focus();
            harness.run_steps(2);
            assert!(harness.ctx.text_edit_focused(), "a text field has the keyboard");
            harness.key_press(egui::Key::Space);
            harness.event(egui::Event::Text(" ".into()));
            harness.run_steps(2);
            assert!(!harness.state().app.is_playing(), "Space in a text field does not play");
            let text = harness.query_all_by_role(Role::TextInput).next().and_then(|n| n.value()).unwrap_or_default();
            assert_eq!(text, " ", "the text field gets the space");
            assert!(harness.ctx.text_edit_focused(), "the text field keeps the keyboard");
        }

        /// Keysounds on Studio keeps toolbar buttons expanded (labeled, not collapsed to icons) at
        /// 1600 px and 1920 px, following the same logic as Hitsounds and Drums.
        #[test]
        fn keysounds_studio_keeps_toolbar_buttons_expanded_at_1600_and_1920() {
            for width in [1600.0, 1920.0] {
                let scratch = Scratch::new(&format!("kittest-keysounds-studio-expanded-{width}"));
                let (source, _) = copy_synthetic_multi_diff(&scratch);
                let mut harness = crate::smoke_tests::build_harness_with_size(&scratch, egui::vec2(width, 900.0));
                harness.state_mut().app.set_workspace_preset(WorkspacePreset::Studio);
                open_copied_map(&mut harness, source);
                harness.run_steps(8);

                let btn_width = |h: &egui_kittest::Harness<'_, crate::Native>, label: &str| h.get_by_role_and_label(Role::Button, label).rect().width();

                // Hitsounds on Studio: expanded labels.
                for label in ["Hitsounds", "Drums", "Keysounds", "Select", "Draw", "Erase", "Audition"] {
                    let w = btn_width(&harness, label);
                    assert!(w > 40.0, "{width} Studio Hitsounds: {label:?} should stay expanded, got width {w}");
                }
                assert!(harness.query_by_label(crate::ribbon::MORE_TOOLBAR).is_none(), "{width} Studio Hitsounds: no overflow menu");

                // Drums on Studio: expanded labels.
                harness.get_by_role_and_label(Role::Button, "Drums").click();
                harness.run_steps(8);
                for label in ["Hitsounds", "Drums", "Keysounds", "Select", "Draw", "Erase", "Audition"] {
                    let w = btn_width(&harness, label);
                    assert!(w > 40.0, "{width} Studio Drums: {label:?} should stay expanded, got width {w}");
                }
                assert!(harness.query_by_label(crate::ribbon::MORE_TOOLBAR).is_none(), "{width} Studio Drums: no overflow menu");

                // Keysounds on Studio: expanded labels just like Hitsounds and Drums.
                harness.get_by_role_and_label(Role::Button, "Keysounds").click();
                harness.run_steps(8);
                assert!(harness.state().keys_mode, "{width}: Keysounds tab active");
                for label in ["Hitsounds", "Drums", "Keysounds", "Track instrument", "Select", "Scissor", "Draw", "Erase", "Audition"] {
                    let w = btn_width(&harness, label);
                    assert!(w > 40.0, "{width} Studio Keysounds: {label:?} should stay expanded, got width {w}");
                }
                assert!(harness.query_by_label("Open plugin editor").is_some(), "{width} Studio Keysounds: Open plugin editor renders in expanded mode");
                assert!(harness.query_by_label(crate::ribbon::MORE_TOOLBAR).is_none(), "{width} Studio Keysounds: no overflow menu");
                if width >= 1920.0 {
                    for label in ["Ghosts", "Typing", "Object lines"] {
                        let w = btn_width(&harness, label);
                        assert!(w > 40.0, "{width} Studio Keysounds: {label:?} should show full label, got width {w}");
                    }
                }
            }
        }
    }
}

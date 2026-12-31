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
pub(crate) use dawsu_ui::controls::active_face;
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
    /// labels are icons already at that step).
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
#[path = "../../../tests/apps/gui/unit/ribbon.rs"]
mod tests;

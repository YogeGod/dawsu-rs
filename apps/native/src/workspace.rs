//! Wave 2 Cubase 3-Zone workspace shell (`W2-Q1`, `W2-Q2`):
//! - Left Zone (`Panel::left("inspector")`, `panel_rects.0`): fold header, sticky Track Header
//!   Strip (`inspector_chrome::track_header_strip`), sticky Keysounds footer, scrollable
//!   Keysounds / Map Preview / Selection / Sample & Routing sections, and right-edge timeline grip.
//! - Right Zone (`Panel::right("right_zone")`, `panel_rects.1`): unified proportional 4-tab bar
//!   (`Media | History | Bookmarks | Difficulty`) via `right_zone::show`, and left-edge grip.
//! - Unconditional bookmark-step consumption & unsaved-colour flush even when Left Inspector is
//!   closed (`M5`), plus fold-button state sync without overwriting user folds.

use crate::{browser, chrome, drums, inspector, inspector_chrome, preview, right_zone, roll, theme, timeline};
use dawsu_application::{
    Application, RightZoneTab,
    drum_view::{DrumMapAction, DrumView, DrumViewSnapshot},
    view::SceneSnapshot,
};
use eframe::egui::{self, Pos2, Rect};

/// Fixed sidebar width matching the Cubase 3-zone layout budget (fits `1024×640` comfortably).
pub const SIDEBAR_WIDTH: f32 = 252.0;

/// Borrowed shell state required to draw the Left Inspector and Right Zone sidebars.
pub struct SidebarCtx<'a> {
    pub app: &'a mut Application,
    pub scene: Option<&'a SceneSnapshot>,
    pub lanes: &'a timeline::Lanes,
    pub drum_view: Option<&'a DrumViewSnapshot>,
    pub browser: &'a mut browser::Browser,
    pub inspector: &'a mut inspector::Inspector,
    pub track_strip: &'a mut inspector_chrome::TrackStripState,
    pub roll: &'a mut roll::Roll,
    pub preview: &'a mut preview::Preview,
    pub map_preview: bool,
    pub preview_window: &'a mut bool,
    pub keys_mode: bool,
}

/// Output produced by [`show_sidebars`] for `Native` to store and dispatch.
pub struct SidebarOutcome {
    /// `(left_inspector_rect, right_zone_rect)`.
    pub panel_rects: (Option<Rect>, Option<Rect>),
    pub right_ask: Option<inspector::Ask>,
    pub track_ask: Option<inspector_chrome::TrackStripAsk>,
}

/// Maps the live pointer position to the status bar's hover-hint zone (`hintZoneFromTarget`).
///
/// Right Zone (`panel_rects.1`) shows sample-browser hints only on the `Media` tab; on `History`,
/// `Bookmarks`, and `Difficulty` tabs it reports `"inspector"` (`m1`).
pub fn status_hover_zone(
    pointer: Option<Pos2>,
    mixer_rect: Option<Rect>,
    panel_rects: (Option<Rect>, Option<Rect>),
    right_tab: RightZoneTab,
) -> &'static str {
    let inside = |rect: Option<Rect>| pointer.zip(rect).is_some_and(|(pt, r)| r.contains(pt));
    if inside(mixer_rect) {
        "mixer"
    } else if inside(panel_rects.0) {
        "inspector"
    } else if inside(panel_rects.1) {
        if right_tab == RightZoneTab::Media { "browser" } else { "inspector" }
    } else if pointer.is_some() {
        "timeline"
    } else {
        ""
    }
}

/// Computes available timeline width after subtracting active Left and Right Zone widths.
pub fn timeline_available_width(
    total_width: f32,
    header_width: f32,
    panel_rects: (Option<Rect>, Option<Rect>),
    show_inspector: bool,
    show_browser: bool,
) -> f64 {
    let left_w = panel_rects.0.map_or(if show_inspector { SIDEBAR_WIDTH } else { 0.0 }, |r| r.width());
    let right_w = panel_rects.1.map_or(if show_browser { SIDEBAR_WIDTH } else { 0.0 }, |r| r.width());
    f64::from(total_width - header_width - left_w - right_w).max(200.0)
}

/// Draws the Left Inspector (`panel_rects.0`) and tabbed Right Zone (`panel_rects.1`), syncing
/// panel visibility preferences cleanly after both panels finish.
pub fn show_sidebars(ui: &mut egui::Ui, ctx: SidebarCtx<'_>) -> SidebarOutcome {
    // Run bookmark-step consumption & unsaved-colour flush unconditionally even when Left
    // Inspector is closed so keyboard stepping (`[`/`]`) and Right Zone Bookmarks stay live (M5).
    if let Some(time) = ctx.app.take_bookmark_step()
        && let Some(path) = ctx.scene.map(|s| s.path.clone())
    {
        ctx.inspector.bookmark_pick = Some((path, time));
    }
    if ctx.inspector.colour_unsaved && !ui.ctx().input(|i| i.pointer.any_down()) {
        ctx.inspector.colour_unsaved = false;
        if let Err(error) = ctx.app.save_session() {
            ctx.app.set_error(Some(error));
        }
    }

    let (mut show_inspector, mut show_browser) = (
        ctx.app.preferences().show_inspector,
        ctx.app.preferences().show_browser,
    );
    let grip_colour = theme::palette().canvas;
    let side = |left: i8, right: i8| {
        egui::Frame::new()
            .fill(theme::palette().panel)
            .inner_margin(egui::Margin { left, right, top: 0, bottom: 0 })
    };

    let mut track_ask = None;
    let mut fold_left = false;
    let inspector_panel = egui::Panel::left("inspector")
        .exact_size(SIDEBAR_WIDTH)
        .frame(side(6, 12))
        .show_collapsible(ui, &mut show_inspector, |ui| {
            // Timeline-facing 6 px canvas dock grip on the right inner edge of the Left Zone.
            let r = ui.max_rect();
            ui.painter().rect_filled(
                Rect::from_min_max(egui::pos2(r.right() + 6.0, r.top()), egui::pos2(r.right() + 12.0, r.bottom())),
                0.0,
                grip_colour,
            );
            if chrome::panel_title(ui, "Inspector", "PanelLeft") {
                fold_left = true;
            }
            // Sticky Cubase Track Header Strip above the scrollable sections.
            track_ask = inspector_chrome::track_header_strip(
                ui,
                &mut inspector_chrome::TrackStripCtx {
                    app: ctx.app,
                    scene: ctx.scene,
                    lanes: ctx.lanes,
                    drum_view: ctx.drum_view,
                    roll: ctx.roll,
                    keys_mode: ctx.keys_mode,
                },
                ctx.track_strip,
            );
            ui.add_space(4.0);

            if ctx.keys_mode {
                egui::Panel::bottom("inspector-ks-foot").frame(egui::Frame::NONE).show(ui, |ui| {
                    roll::inspector_footer(ui, ctx.app, ctx.roll);
                });
            }

            let inner = ui.style().clone();
            let style = ui.style_mut();
            style.spacing.scroll = egui::style::ScrollStyle {
                bar_width: 8.0,
                bar_inner_margin: 6.0,
                bar_outer_margin: 1.0,
                dormant_background_opacity: 1.0,
                active_background_opacity: 1.0,
                interact_background_opacity: 1.0,
                dormant_handle_opacity: 1.0,
                active_handle_opacity: 1.0,
                interact_handle_opacity: 1.0,
                ..egui::style::ScrollStyle::solid()
            };
            let p = theme::palette();
            style.visuals.extreme_bg_color = p.control;
            style.visuals.widgets.inactive.bg_fill = p.muted;
            egui::ScrollArea::vertical()
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                .show(ui, |ui| {
                    ui.set_style(inner);
                    if ctx.keys_mode {
                        roll::inspector(ui, ctx.app, ctx.roll, ctx.scene.is_some_and(|s| s.snap));
                    }
                    if ctx.map_preview {
                        let (app_ref, preview_state, window) = (&*ctx.app, &mut *ctx.preview, &mut *ctx.preview_window);
                        inspector_chrome::section_header(
                            ui,
                            "map-preview",
                            "Map preview",
                            Some("Map preview"),
                            true,
                            Some("ScanEye"),
                            None,
                            |ui| {
                                if *window {
                                    ui.label(egui::RichText::new("The map preview is in its own window.").color(theme::palette().secondary));
                                    if inspector::button(ui, true, "Show it here").clicked() {
                                        *window = false;
                                    }
                                } else {
                                    preview::show(ui, app_ref, preview_state, 176.0);
                                    if ui.add_sized([ui.available_width(), 26.0], egui::Button::new("Open in its own window")).clicked() {
                                        *window = true;
                                    }
                                }
                            },
                        );
                    }
                    let _ = inspector::show(ui, ctx.app, ctx.scene, ctx.lanes, ctx.inspector, ctx.keys_mode);
                });
        });
    if fold_left {
        show_inspector = false;
    }

    let mut right_ask = None;
    let mut fold_right = false;
    let right_panel = egui::Panel::right("right_zone")
        .exact_size(SIDEBAR_WIDTH)
        .frame(side(12, 6))
        .show_collapsible(ui, &mut show_browser, |ui| {
            // Timeline-facing 6 px canvas dock grip on the left inner edge of the Right Zone.
            let r = ui.max_rect();
            ui.painter().rect_filled(
                Rect::from_min_max(egui::pos2(r.left() - 12.0, r.top()), egui::pos2(r.left() - 6.0, r.bottom())),
                0.0,
                grip_colour,
            );
            right_ask = right_zone::show(
                ui,
                ctx.app,
                ctx.scene,
                ctx.browser,
                ctx.inspector,
                ctx.keys_mode,
                &mut fold_right,
            );
        });
    if fold_right {
        show_browser = false;
    }

    if (show_browser, show_inspector) != (ctx.app.preferences().show_browser, ctx.app.preferences().show_inspector) {
        ctx.app.update_preferences(|p| {
            p.show_browser = show_browser;
            p.show_inspector = show_inspector;
        });
        ctx.app.save_preferences();
    }

    SidebarOutcome {
        panel_rects: (
            inspector_panel.map(|r| r.response.rect),
            right_panel.map(|r| r.response.rect),
        ),
        right_ask,
        track_ask,
    }
}

/// Dispatches a [`inspector_chrome::TrackStripAsk`] emitted by the sticky Track Header Strip.
#[expect(clippy::too_many_arguments, reason = "dispatches TrackStripAsk across Native subsystems")]
pub fn dispatch_track_ask(
    ask: inspector_chrome::TrackStripAsk,
    app: &mut Application,
    scene: Option<&SceneSnapshot>,
    lanes: &timeline::Lanes,
    drums_view: &mut DrumView,
    drum_ui: &mut drums::DrumUi,
    roll: &mut roll::Roll,
    sound_sets: &mut crate::sound_sets::SoundSets,
) {
    match ask {
        inspector_chrome::TrackStripAsk::OpenSaveSoundSet => sound_sets.open_save(),
        inspector_chrome::TrackStripAsk::OpenDrumMapSetup => drum_ui.setup = true,
        inspector_chrome::TrackStripAsk::LoadDrumBuiltin(name) => {
            if let Some(map) = app.document().map(|d| d.path.clone())
                && let Err(error) = drums_view.apply_action_and_sync(app, &map, DrumMapAction::LoadBuiltin { name })
            {
                app.set_error(Some(error));
            }
        }
        inspector_chrome::TrackStripAsk::KeysoundsSend(value) => {
            roll.send(app, value);
        }
        inspector_chrome::TrackStripAsk::LoadKeysoundInstrument => {
            let track_id = roll.summary.as_ref().and_then(crate::keysounds::Summary::active).map(|t| t.id);
            #[cfg(not(test))]
            if let (Some(tid), Some(path)) = (
                track_id,
                rfd::FileDialog::new()
                    .set_title("Choose SoundFont or SFZ instrument")
                    .add_filter("SoundFont / SFZ", &["sf2", "sfz"])
                    .pick_file(),
            ) {
                roll.send(
                    app,
                    serde_json::json!({ "kind": "load_soundfont", "trackId": tid, "path": path.to_string_lossy(), "presetIndex": 0 }),
                );
            }
            #[cfg(test)]
            let _ = track_id;
        }
        inspector_chrome::TrackStripAsk::ReplaceLaneSample => {
            let active = app.active_lane();
            let row = lanes.rows.iter().find(|r| r.members.contains(&active) || r.scene_row == active);
            let lane = row.and_then(|r| {
                app.document()
                    .and_then(|d| d.composer.lanes.get(active).or_else(|| d.composer.lanes.get(r.scene_row)).cloned())
            });
            let map = scene.map(|s| s.path.clone());
            #[cfg(not(test))]
            if let (Some(lane), Some(map)) = (lane, map)
                && let Some(file) = rfd::FileDialog::new().add_filter("Sample", &["wav", "ogg", "mp3"]).pick_file()
                && let Err(error) = app.replace_lane_sample(&map, &lane, &file)
            {
                app.set_error(Some(error));
            }
            #[cfg(test)]
            let _ = (lane, map);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::pos2;

    #[test]
    fn status_hover_zone_maps_left_inspector_and_right_zone_tabs_accurately() {
        let left = Rect::from_min_max(pos2(0.0, 95.0), pos2(252.0, 600.0));
        let right = Rect::from_min_max(pos2(1000.0, 95.0), pos2(1252.0, 600.0));
        let mixer = Rect::from_min_max(pos2(252.0, 420.0), pos2(1000.0, 600.0));
        let rects = (Some(left), Some(right));

        assert_eq!(status_hover_zone(Some(pos2(50.0, 200.0)), Some(mixer), rects, RightZoneTab::Media), "inspector");
        assert_eq!(status_hover_zone(Some(pos2(1100.0, 200.0)), Some(mixer), rects, RightZoneTab::Media), "browser");
        assert_eq!(status_hover_zone(Some(pos2(1100.0, 200.0)), Some(mixer), rects, RightZoneTab::History), "inspector");
        assert_eq!(status_hover_zone(Some(pos2(1100.0, 200.0)), Some(mixer), rects, RightZoneTab::Bookmarks), "inspector");
        assert_eq!(status_hover_zone(Some(pos2(1100.0, 200.0)), Some(mixer), rects, RightZoneTab::Difficulty), "inspector");
        assert_eq!(status_hover_zone(Some(pos2(500.0, 500.0)), Some(mixer), rects, RightZoneTab::Media), "mixer");
        assert_eq!(status_hover_zone(Some(pos2(500.0, 200.0)), Some(mixer), rects, RightZoneTab::Media), "timeline");
        assert_eq!(status_hover_zone(None, Some(mixer), rects, RightZoneTab::Media), "");
    }

    #[test]
    fn timeline_available_width_uses_live_panel_rects_with_floor() {
        let left = Rect::from_min_max(pos2(0.0, 0.0), pos2(252.0, 600.0));
        let right = Rect::from_min_max(pos2(772.0, 0.0), pos2(1024.0, 600.0));
        assert!((timeline_available_width(1024.0, 140.0, (Some(left), Some(right)), true, true) - 380.0).abs() < 1e-6);
        assert!((timeline_available_width(1024.0, 140.0, (None, None), false, false) - 884.0).abs() < 1e-6);
        assert!((timeline_available_width(400.0, 200.0, (Some(left), Some(right)), true, true) - 200.0).abs() < 1e-6);
    }
}

//! Cubase 3-Zone workspace shell (Beta Batch Wave 2, W2-Q1):
//! - Left edge: **Inspector** (`Selection`, `Lane`, `Map preview`, plus `Keysounds` in Keysounds mode).
//! - Right edge: **Right Zone** with a top horizontal tab bar (`Media | History | Bookmarks | Difficulty`).
//!
//! Owns panel collapse commit (avoiding `show_collapsible` stale-local clobber), tab persistence
//! through `Application::preferences()`, and hover-zone attribution for the status bar.

use crate::{browser, chrome, inspector, inspector_chrome, inspector_track_header, preview, roll, theme, timeline};
use dawsu_application::{Application, normalize_right_zone_tab, view::SceneSnapshot};
use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, RichText, Sense, Stroke, vec2};

/// Fixed widths for the two side zones (532 px total -> 492 px timeline at 1024x640).
pub const LEFT_INSPECTOR_W: f32 = 264.0;
pub const RIGHT_ZONE_W: f32 = 268.0;

/// Active tab inside the Right Zone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RightZoneTab {
    #[default]
    Media,
    History,
    Bookmarks,
    Difficulty,
}

impl RightZoneTab {
    pub const ALL: [Self; 4] = [Self::Media, Self::History, Self::Bookmarks, Self::Difficulty];

    pub fn id(self) -> &'static str {
        match self {
            Self::Media => "media",
            Self::History => "history",
            Self::Bookmarks => "bookmarks",
            Self::Difficulty => "difficulty",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Media => "Media",
            Self::History => "History",
            Self::Bookmarks => "Bookmarks",
            Self::Difficulty => "Difficulty",
        }
    }

    pub fn from_pref(raw: &str) -> Self {
        match normalize_right_zone_tab(raw) {
            "history" => Self::History,
            "bookmarks" => Self::Bookmarks,
            "difficulty" => Self::Difficulty,
            _ => Self::Media,
        }
    }
}

/// Screen rects painted for the Left Inspector and Right Zone on the last frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ZoneRects {
    pub left_inspector: Option<Rect>,
    pub right_zone: Option<Rect>,
}

/// Inputs borrowed from `Native` to draw both side zones in one clean seam.
pub struct ZoneContext<'a> {
    pub app: &'a mut Application,
    pub scene: Option<&'a SceneSnapshot>,
    pub lanes: &'a timeline::Lanes,
    pub inspector: &'a mut inspector::Inspector,
    pub browser: &'a mut browser::Browser,
    pub roll: &'a mut roll::Roll,
    pub preview: &'a mut preview::Preview,
    pub map_preview: bool,
    pub preview_window: &'a mut bool,
    pub mode: inspector::InspectorMode,
}

/// Result returned by [`show`] back to `main.rs`.
pub struct ZoneOutcome {
    pub rects: ZoneRects,
    pub inspector_ask: Option<inspector::Ask>,
    pub track_ask: Option<inspector_track_header::TrackHeaderAsk>,
}

/// Maps pointer location to a status-bar hint zone (`"mixer"`, `"browser"`, `"inspector"`, `"timeline"`).
pub fn hover_zone(
    pointer: Option<Pos2>,
    mixer_rect: Option<Rect>,
    rects: ZoneRects,
    right_tab: RightZoneTab,
) -> &'static str {
    let inside = |r: Option<Rect>| pointer.zip(r).is_some_and(|(p, r)| r.contains(p));
    if inside(mixer_rect) {
        "mixer"
    } else if inside(rects.left_inspector) {
        "inspector"
    } else if inside(rects.right_zone) {
        if right_tab == RightZoneTab::Media { "browser" } else { "inspector" }
    } else if pointer.is_some() {
        "timeline"
    } else {
        ""
    }
}

/// Renders the Left Inspector and tabbed Right Zone panels, committing any panel-fold clicks once
/// after both `show_collapsible` closures return so local booleans never overwrite preference updates.
pub fn show(ui: &mut egui::Ui, ctx: ZoneContext<'_>) -> ZoneOutcome {
    let ZoneContext {
        app,
        scene,
        lanes,
        inspector,
        browser,
        roll,
        preview,
        map_preview,
        preview_window,
        mode,
    } = ctx;

    inspector.mode = mode;
    let keys_mode = mode.is_keysounds();

    let path = app.document().map(|d| d.path.clone());
    // Always sync bookmark steps and flush any pending lane-colour drag even when panels are folded.
    inspector.sync_bookmark_step(app, path.as_deref());
    inspector.flush_unsaved_colour(app, ui.ctx());

    let p = theme::palette();
    let grip_colour = p.canvas;
    let side = |left: i8, right: i8| {
        egui::Frame::new()
            .fill(p.panel)
            .inner_margin(egui::Margin { left, right, top: 0, bottom: 0 })
    };

    let (mut show_inspector, mut show_browser) = (
        app.preferences().show_inspector,
        app.preferences().show_browser,
    );
    let mut active_tab = RightZoneTab::from_pref(&app.preferences().right_zone_tab);
    let (mut fold_left, mut fold_right) = (false, false);
    let mut inspector_ask = None;
    let mut track_ask = None;

    let left_panel = egui::Panel::left("inspector")
        .exact_size(LEFT_INSPECTOR_W)
        .frame(side(8, 12))
        .show_collapsible(ui, &mut show_inspector, |ui| {
            let r = ui.max_rect();
            ui.painter().rect_filled(
                Rect::from_min_max(Pos2::new(r.right() + 6.0, r.top()), Pos2::new(r.right() + 12.0, r.bottom())),
                0.0,
                grip_colour,
            );
            fold_left = left_header(ui, "Inspector", "PanelLeft", "Hide Left Inspector");
            track_ask = inspector_track_header::show(ui, app, scene, lanes, roll, mode);

            if mode.is_keysounds() {
                egui::Panel::bottom("inspector-ks-foot").frame(egui::Frame::NONE).show(ui, |ui| {
                    roll::inspector_footer(ui, app, roll);
                });
            }

            let inner_style = ui.style().clone();
            let style = ui.style_mut();
            style.spacing.scroll = egui::style::ScrollStyle {
                bar_width: 6.0,
                bar_inner_margin: 4.0,
                bar_outer_margin: 1.0,
                ..egui::style::ScrollStyle::solid()
            };
            style.visuals.extreme_bg_color = p.control;
            style.visuals.widgets.inactive.bg_fill = p.muted;

            egui::ScrollArea::vertical()
                .id_salt("left-inspector-scroll")
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
                .show(ui, |ui| {
                    ui.set_style(inner_style);
                    match mode {
                        inspector::InspectorMode::Keysounds => {
                            roll::inspector(ui, app, roll, scene.is_some_and(|s| s.snap));
                        }
                        inspector::InspectorMode::Hitsounds | inspector::InspectorMode::Drums => {
                            inspector_ask = inspector_ask.take().or(inspector::show_left(ui, app, scene, lanes, inspector));
                        }
                    }
                    if map_preview {
                        inspector_chrome::cubase_section(
                            ui,
                            inspector_chrome::SectionHeaderSpec {
                                id: "map-preview",
                                title: "Map Preview",
                                a11y_label: None,
                                icon: Some("ScanEye"),
                                default_open: false,
                                dock: None,
                            },
                            None,
                            |ui| {
                                if *preview_window {
                                    ui.label(RichText::new("The map preview is in its own window.").color(theme::palette().secondary));
                                    if inspector::button(ui, true, "Show it here").clicked() {
                                        *preview_window = false;
                                    }
                                } else {
                                    preview::show(ui, app, preview, 176.0);
                                    if ui.add_sized([ui.available_width(), 26.0], egui::Button::new("Open in its own window")).clicked() {
                                        *preview_window = true;
                                    }
                                }
                            },
                        );
                    }
                });
        });

    let right_panel = egui::Panel::right("right-zone")
        .exact_size(RIGHT_ZONE_W)
        .frame(side(12, 6))
        .show_collapsible(ui, &mut show_browser, |ui| {
            let r = ui.max_rect();
            ui.painter().rect_filled(
                Rect::from_min_max(Pos2::new(r.left() - 12.0, r.top()), Pos2::new(r.left() - 6.0, r.bottom())),
                0.0,
                grip_colour,
            );
            let (next_tab, fold) = right_zone_tab_bar(ui, active_tab);
            if let Some(tab) = next_tab
                && tab != active_tab
            {
                if active_tab == RightZoneTab::Media {
                    app.cancel_media_preview();
                    browser.row_focused = false;
                }
                active_tab = tab;
                app.update_preferences(|pr| pr.right_zone_tab = tab.id().into());
                app.save_preferences();
            }
            fold_right = fold;

            ui.add_space(4.0);
            match active_tab {
                RightZoneTab::Media => browser::show(ui, app, scene, browser),
                RightZoneTab::History => inspector::show_history_body(ui, app, scene, inspector, keys_mode),
                RightZoneTab::Bookmarks => inspector::show_bookmarks_body(ui, app, inspector, keys_mode),
                RightZoneTab::Difficulty => {
                    inspector_ask = inspector_ask.take().or(inspector::show_difficulty_body(ui, app, scene, inspector, keys_mode));
                }
            }
        });

    // Commit fold button clicks & collapsible edge flips in one single preference update.
    if fold_left {
        show_inspector = false;
    }
    if fold_right {
        show_browser = false;
        app.cancel_media_preview();
        browser.row_focused = false;
    }
    if (show_browser, show_inspector) != (app.preferences().show_browser, app.preferences().show_inspector) {
        app.update_preferences(|pr| {
            pr.show_browser = show_browser;
            pr.show_inspector = show_inspector;
        });
        app.save_preferences();
    }

    ZoneOutcome {
        rects: ZoneRects {
            left_inspector: left_panel.map(|r| r.response.rect),
            right_zone: right_panel.map(|r| r.response.rect),
        },
        inspector_ask,
        track_ask,
    }
}

/// Flush Left Inspector title row (`36 px`) with explicit accessible fold button.
fn left_header(ui: &mut egui::Ui, title: &str, icon_name: &str, fold_label: &str) -> bool {
    let p = theme::palette();
    let mut fold = false;
    ui.horizontal(|ui| {
        ui.set_height(36.0);
        ui.add_space(4.0);
        ui.label(RichText::new(title).size(13.0).family(theme::semi_family()).color(p.text));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let btn = chrome::icon_button(ui, icon_name, vec2(26.0, 26.0), 15.0, Color32::TRANSPARENT, p.selected, false, p.secondary);
            btn.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, fold_label));
            if btn.on_hover_text(fold_label).clicked() {
                fold = true;
            }
        });
    });
    let line_rect = ui.available_rect_before_wrap();
    ui.painter().hline(line_rect.left()..=line_rect.right(), line_rect.top(), Stroke::new(1.0, p.border));
    ui.add_space(2.0);
    fold
}

/// Top horizontal `32 px` tab bar (`Media | History | Bookmarks | Difficulty`) + right-pinned
/// `24 px` fold button (`"Hide Right Zone"`).
fn right_zone_tab_bar(ui: &mut egui::Ui, active: RightZoneTab) -> (Option<RightZoneTab>, bool) {
    let p = theme::palette();
    let mut picked = None;
    let mut fold = false;
    let avail = ui.available_width().max(120.0);
    let (bar_rect, _) = ui.allocate_exact_size(vec2(avail, 32.0), Sense::hover());

    // Bottom 1 px border separating tab strip from tab body.
    ui.painter().hline(bar_rect.left()..=bar_rect.right(), bar_rect.bottom() - 0.5, Stroke::new(1.0, p.border));

    // Right-pinned 24x24 fold button inside the tab strip.
    let fold_w = 24.0;
    let fold_rect = Rect::from_center_size(
        Pos2::new(bar_rect.right() - fold_w * 0.5, bar_rect.center().y),
        vec2(fold_w, 24.0),
    );
    let fold_resp = ui.interact(fold_rect, ui.scope_id().with("right-zone-fold"), Sense::click());
    if fold_resp.hovered() {
        ui.painter().rect_filled(fold_rect, CornerRadius::same(4), p.hover);
    }
    if let Some(tex) = chrome::icon(ui.ctx(), "PanelRight") {
        let icon_r = Rect::from_center_size(fold_rect.center(), vec2(14.0, 14.0));
        ui.painter().image(tex.id(), icon_r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), p.secondary);
    }
    fold_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Hide Right Zone"));
    if fold_resp.on_hover_text("Hide Right Zone").clicked() {
        fold = true;
    }

    // Measure and distribute the 4 tabs across the remaining strip width.
    let tabs_right = (fold_rect.left() - 2.0).max(bar_rect.left() + 40.0);
    let tabs_w = (tabs_right - bar_rect.left()).max(40.0);
    let font = theme::semibold(11.0);
    let mut galleys = Vec::with_capacity(RightZoneTab::ALL.len());
    let mut text_sum = 0.0f32;
    for tab in RightZoneTab::ALL {
        let is_active = tab == active;
        let g = ui.painter().layout_no_wrap(tab.label().to_string(), font.clone(), Color32::PLACEHOLDER);
        text_sum += g.size().x;
        galleys.push((tab, is_active, g));
    }
    let extra_each = (tabs_w - text_sum) / RightZoneTab::ALL.len() as f32;
    let mut x = bar_rect.left();
    for (tab, is_active, g) in galleys {
        let ideal_w = if extra_each >= 0.0 {
            g.size().x + extra_each
        } else {
            tabs_w * (g.size().x / text_sum.max(1.0))
        };
        let w = ideal_w.min((tabs_right - x).max(0.0));
        let tab_rect = Rect::from_min_max(Pos2::new(x, bar_rect.top()), Pos2::new(x + w, bar_rect.bottom()));
        let resp = ui.interact(tab_rect, ui.scope_id().with(("right-zone-tab", tab.id())), Sense::click());
        if resp.hovered() && !is_active {
            ui.painter().rect_filled(tab_rect.shrink2(vec2(1.0, 3.0)), CornerRadius::same(4), p.hover);
        }
        let text_color = if is_active || resp.hovered() { p.text } else { p.secondary };
        let gx = tab_rect.center().x - g.size().x * 0.5;
        let gy = tab_rect.center().y - g.size().y * 0.5;
        ui.painter().galley(Pos2::new(gx, gy), g, text_color);
        if is_active {
            let line = Rect::from_min_max(
                Pos2::new(tab_rect.left() + 3.0, bar_rect.bottom() - 2.0),
                Pos2::new(tab_rect.right() - 3.0, bar_rect.bottom()),
            );
            ui.painter().rect_filled(line, CornerRadius::same(1), p.accent);
        }
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, is_active, tab.label()));
        if resp.on_hover_text(tab.label()).clicked() {
            picked = Some(tab);
        }
        x += w;
    }

    (picked, fold)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn right_zone_tab_parses_and_falls_back_to_media() {
        assert_eq!(RightZoneTab::from_pref("media"), RightZoneTab::Media);
        assert_eq!(RightZoneTab::from_pref("history"), RightZoneTab::History);
        assert_eq!(RightZoneTab::from_pref("bookmarks"), RightZoneTab::Bookmarks);
        assert_eq!(RightZoneTab::from_pref("difficulty"), RightZoneTab::Difficulty);
        assert_eq!(RightZoneTab::from_pref("unknown"), RightZoneTab::Media);
    }

    #[test]
    fn hover_zone_attributes_left_inspector_and_right_zone_tabs_accurately() {
        let left = Rect::from_min_max(Pos2::new(0.0, 95.0), Pos2::new(264.0, 868.0));
        let right = Rect::from_min_max(Pos2::new(1332.0, 95.0), Pos2::new(1600.0, 868.0));
        let rects = ZoneRects { left_inspector: Some(left), right_zone: Some(right) };
        assert_eq!(hover_zone(Some(Pos2::new(100.0, 200.0)), None, rects, RightZoneTab::Media), "inspector");
        assert_eq!(hover_zone(Some(Pos2::new(1400.0, 200.0)), None, rects, RightZoneTab::Media), "browser");
        assert_eq!(hover_zone(Some(Pos2::new(1400.0, 200.0)), None, rects, RightZoneTab::History), "inspector");
        assert_eq!(hover_zone(Some(Pos2::new(1400.0, 200.0)), None, rects, RightZoneTab::Bookmarks), "inspector");
        assert_eq!(hover_zone(Some(Pos2::new(1400.0, 200.0)), None, rects, RightZoneTab::Difficulty), "inspector");
        assert_eq!(hover_zone(Some(Pos2::new(700.0, 200.0)), None, rects, RightZoneTab::Media), "timeline");
        assert_eq!(hover_zone(None, None, rects, RightZoneTab::Media), "");
    }
}

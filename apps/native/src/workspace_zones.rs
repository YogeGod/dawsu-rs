//! Cubase 3-Zone workspace shell (Beta Batch Wave 2, W2-Q1):
//! - Left edge: **Inspector** (`Selection`, `Lane`, `Map preview`, plus `Keysounds` in Keysounds mode).
//! - Right edge: **Right Zone** with a top horizontal tab bar (`Media | History | Bookmarks | Difficulty`).
//!
//! Owns panel collapse commit (avoiding `show_collapsible` stale-local clobber), tab persistence
//! through `Application::preferences()`, and hover-zone attribution for the status bar.

use crate::{browser, chrome, inspector, inspector_chrome, inspector_track_header, preview, roll, theme, timeline};
use dawsu_application::{Application, normalize_right_zone_tab, view::SceneSnapshot};
use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, RichText, Sense, Stroke, vec2};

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
    /// Resizable panel widths (`panel_sizes`), saved when a drag ends.
    pub sizes: &'a mut crate::panel_sizes::PanelSizes,
    pub mixer_expanded: Option<bool>,
}

/// Result returned by [`show`] back to `main.rs`.
pub struct ZoneOutcome {
    pub rects: ZoneRects,
    pub inspector_ask: Option<inspector::Ask>,
    pub track_ask: Option<inspector_track_header::TrackHeaderAsk>,
}

/// Maps pointer location to a status-bar hint zone (`"mixer"`, `"browser"`, `"inspector"`, `"timeline"`).
pub fn hover_zone(pointer: Option<Pos2>, mixer_rect: Option<Rect>, rects: ZoneRects, right_tab: RightZoneTab) -> &'static str {
    let inside = |r: Option<Rect>| pointer.zip(r).is_some_and(|(p, r)| r.contains(p));
    if inside(rects.left_inspector) {
        "inspector"
    } else if inside(rects.right_zone) {
        if right_tab == RightZoneTab::Media { "browser" } else { "inspector" }
    } else if inside(mixer_rect) {
        "mixer"
    } else if pointer.is_some() {
        "timeline"
    } else {
        ""
    }
}

// Compact docks swap places in a single frame. Sliding them over the grid would
// leave Fit and pointer positions using different widths during the animation.
fn show_dock(
    ui: &mut egui::Ui,
    panel: egui::Panel,
    compact: bool,
    open: &mut bool,
    overlay: Option<Rect>,
    draw: impl FnOnce(&mut egui::Ui),
) -> Option<egui::InnerResponse<()>> {
    if let Some(rect) = overlay {
        let bounds = ui.available_rect_before_wrap();
        let left = rect.left() == bounds.left();
        // A separate layer owns pointer gestures and wheel input without allocating grid space.
        return Some(
            egui::Area::new(egui::Id::unique("editor-panel-overlay").with(left))
                .order(egui::Order::Middle)
                .fixed_pos(rect.min)
                .movable(false)
                .sense(Sense::click_and_drag())
                .fade_in(false)
                .constrain_to(ui.available_rect_before_wrap())
                .default_size(rect.size())
                .show(ui.ctx(), |ui| {
                    let mut dim = bounds;
                    dim.min.y = rect.top();
                    dim.max.y = rect.bottom();
                    let shade = ui.ctx().layer_painter(ui.layer_id());
                    shade.rect_filled(dim, 0., Color32::from_rgba_unmultiplied(4, 5, 6, 80));
                    shade.rect_filled(rect.translate(vec2(if left { 6. } else { -6. }, 0.)), 0., Color32::from_black_alpha(102));
                    ui.set_clip_rect(rect);
                    ui.set_min_size(rect.size());
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
                    egui::Frame::new().fill(theme::palette().panel).inner_margin(egui::Margin::symmetric(8, 0)).show(&mut child, |ui| {
                        ui.set_min_size(ui.available_size());
                        draw(ui);
                    });
                }),
        );
    }
    if !compact {
        return panel.show_collapsible(ui, open, draw);
    }
    // A wide child must not move the panel's outer edge beyond the viewport.
    (*open).then(|| {
        panel.show(ui, |ui| {
            let rect = ui.max_rect();
            let mut content = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(*ui.layout()));
            content.shrink_clip_rect(rect);
            draw(&mut content);
        })
    })
}

/// Renders the Left Inspector and tabbed Right Zone panels, committing any panel-fold clicks once
/// after both `show_collapsible` closures return so local booleans never overwrite preference updates.
pub fn show(ui: &mut egui::Ui, ctx: ZoneContext<'_>) -> ZoneOutcome {
    let ZoneContext { app, scene, lanes, inspector, browser, roll, preview, map_preview, preview_window, mode, sizes, mixer_expanded } = ctx;
    let requested = (app.preferences().show_inspector, app.preferences().show_browser);
    let layout = sizes.measure(ui, requested.0, requested.1);
    let (left_w, right_w) = (layout.left, layout.right);
    let mut bounds = ui.available_rect_before_wrap();
    if scene.is_some() && !crate::strip::separate_panel_row(ui.ctx()) {
        bounds.min.y += crate::strip::HEIGHT;
    }
    let overlay = |id, dock, width: f32| {
        (layout.compact && dock == 0. && crate::panel_sizes::compact_visible(ui.ctx(), id) == Some(true)).then(|| {
            let reserve = sizes.overview_height(bounds.height())
                + mixer_expanded.map_or(0., |expanded| sizes.lower_height(true, expanded, bounds.height(), bounds.width()));
            let size = vec2(width.min(bounds.width()), (bounds.height() - reserve).max(0.));
            let left = if id == "inspector" { bounds.left() } else { bounds.right() - size.x };
            Rect::from_min_size(Pos2::new(left, bounds.top()), size)
        })
    };
    let left_overlay = overlay("inspector", left_w, 242.);
    let right_overlay = overlay("browser", right_w, 238.);

    inspector.mode = mode;
    let keys_mode = mode.is_keysounds();

    let path = app.document().map(|d| d.path.clone());
    // Always sync bookmark steps and flush any pending lane-colour drag even when panels are folded.
    inspector.sync_bookmark_step(app, path.as_deref());
    inspector.flush_unsaved_colour(app, ui.ctx());

    let p = theme::palette();
    let grip_colour = p.canvas;
    let side = |left: i8, right: i8| {
        let (left, right) = if layout.compact { (4, 4) } else { (left, right) };
        egui::Frame::new().fill(p.panel).inner_margin(egui::Margin { left, right, top: 0, bottom: 0 })
    };

    let (mut show_inspector, mut show_browser) = (left_w > 0.0, right_w > 0.0);
    let mut active_tab = RightZoneTab::from_pref(&app.preferences().right_zone_tab);
    let (mut fold_left, mut fold_right) = (false, false);
    let mut inspector_ask = None;
    let mut track_ask = None;

    let left = egui::Panel::left("inspector").exact_size(left_w).frame(side(theme::PANEL_PAD, 12));
    let left_panel = show_dock(ui, left, layout.compact, &mut show_inspector, left_overlay, |ui| {
        let r = ui.max_rect();
        ui.painter().rect_filled(Rect::from_min_max(Pos2::new(r.right() + 6.0, r.top()), Pos2::new(r.right() + 12.0, r.bottom())), 0.0, grip_colour);
        fold_left = left_header(ui, "Inspector", "PanelLeft", "Hide Left Inspector");
        track_ask = inspector_track_header::show(ui, app, scene, lanes, roll, mode);

        if mode.is_keysounds() {
            egui::Panel::bottom("inspector-ks-foot").frame(egui::Frame::NONE).show(ui, |ui| {
                roll::inspector_footer(ui, app, roll);
            });
        }

        let inner_style = ui.style().clone();
        let style = ui.style_mut();
        style.spacing.scroll = egui::style::ScrollStyle { bar_width: 6.0, bar_inner_margin: 4.0, bar_outer_margin: 1.0, ..egui::style::ScrollStyle::solid() };
        style.visuals.extreme_bg_color = p.control;
        style.visuals.widgets.inactive.bg_fill = p.muted;

        egui::ScrollArea::vertical().id_salt("left-inspector-scroll").scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded).show(
            ui,
            |ui| {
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
                                if let Some(next_skin) = preview::show(ui, app, preview, 176.0) {
                                    app.set_preview_skin_audio(next_skin);
                                }
                                if ui.add_sized([ui.available_width(), 26.0], egui::Button::new("Open in its own window")).clicked() {
                                    *preview_window = true;
                                }
                            }
                        },
                    );
                }
            },
        );
    });

    let right = egui::Panel::right("right-zone").exact_size(right_w).frame(side(12, theme::PANEL_PAD));
    let right_panel = show_dock(ui, right, layout.compact, &mut show_browser, right_overlay, |ui| {
        let r = ui.max_rect();
        ui.painter().rect_filled(Rect::from_min_max(Pos2::new(r.left() - 12.0, r.top()), Pos2::new(r.left() - 6.0, r.bottom())), 0.0, grip_colour);
        let (next_tab, fold) = right_zone_tab_bar(ui, active_tab);
        if let Some(tab) = next_tab
            && tab != active_tab
        {
            // The browser window keeps its preview when the tab changes, while docked focus clears.
            if active_tab == RightZoneTab::Media {
                if !browser.window_open {
                    app.cancel_media_preview();
                }
                browser.row_focused = false;
            }
            active_tab = tab;
            app.update_preferences(|pr| pr.right_zone_tab = tab.id().into());
            app.save_preferences();
        }
        fold_right = fold;

        ui.add_space(4.0);
        browser.editor_mode = inspector.mode;
        match active_tab {
            RightZoneTab::Media => browser::show(ui, app, scene, browser),
            RightZoneTab::History => inspector::show_history_body(ui, app, scene, inspector, keys_mode),
            RightZoneTab::Bookmarks => inspector::show_bookmarks_body(ui, app, inspector),
            RightZoneTab::Difficulty => {
                inspector_ask = inspector_ask.take().or(inspector::show_difficulty_body(ui, app, scene, inspector, keys_mode));
            }
        }
    });

    // Drag handles on both panels' inner edges (after the panels, so they win the press there).
    if let Some(r) = &left_panel
        && !layout.compact
    {
        crate::panel_sizes::side_grip(ui, app, sizes, crate::panel_sizes::Edge::Inspector, r.response.rect);
    }
    if let Some(r) = &right_panel
        && !layout.compact
    {
        crate::panel_sizes::side_grip(ui, app, sizes, crate::panel_sizes::Edge::Side, r.response.rect);
    }

    // A temporary fold must not replace the user's preferences or cancel a preview.
    let mut show_inspector = if left_w > 0.0 { show_inspector } else { requested.0 };
    let mut show_browser = if right_w > 0.0 { show_browser } else { requested.1 };
    if fold_left {
        crate::panel_sizes::toggle_compact(ui.ctx(), "inspector", None);
        show_inspector = false;
    }
    if fold_right {
        crate::panel_sizes::toggle_compact(ui.ctx(), "browser", None);
        show_browser = false;
        if !browser.window_open {
            app.cancel_media_preview();
        }
        browser.row_focused = false;
    }
    if !layout.compact && (show_browser, show_inspector) != (app.preferences().show_browser, app.preferences().show_inspector) {
        app.update_preferences(|pr| {
            pr.show_browser = show_browser;
            pr.show_inspector = show_inspector;
        });
        app.save_preferences();
    }

    ZoneOutcome {
        rects: ZoneRects { left_inspector: left_panel.map(|r| r.response.rect), right_zone: right_panel.map(|r| r.response.rect) },
        inspector_ask,
        track_ask,
    }
}

/// Flush Left Inspector title row (`36 px`) with explicit accessible fold button.
fn left_header(ui: &mut egui::Ui, title: &str, icon_name: &str, fold_label: &str) -> bool {
    let p = theme::palette();
    let mut fold = false;
    ui.horizontal(|ui| {
        ui.set_height(theme::PANEL_HEADER);
        ui.add_space(4.0);
        ui.label(RichText::new(title).size(14.0).family(theme::semi_family()).color(p.text));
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
/// `24 px` fold button (`"Hide Side Panel"`).
fn right_zone_tab_bar(ui: &mut egui::Ui, active: RightZoneTab) -> (Option<RightZoneTab>, bool) {
    let p = theme::palette();
    let mut picked = None;
    let mut fold = false;
    let avail = ui.available_width().max(120.0);
    let (bar_rect, _) = ui.allocate_exact_size(vec2(avail, theme::PANEL_HEADER), Sense::hover());

    // Bottom 1 px border separating tab strip from tab body.
    ui.painter().hline(bar_rect.left()..=bar_rect.right(), bar_rect.bottom() - 0.5, Stroke::new(1.0, p.border));

    // Right-pinned 24x24 fold button inside the tab strip.
    let fold_w = 24.0;
    let fold_rect = Rect::from_center_size(Pos2::new(bar_rect.right() - fold_w * 0.5, bar_rect.center().y), vec2(fold_w, 24.0));
    let fold_resp = ui.interact(fold_rect, ui.scope_id().with("right-zone-fold"), Sense::click());
    if fold_resp.hovered() {
        chrome::squircle_filled(ui.painter(), fold_rect, theme::CONTROL, p.hover);
    }
    if let Some(tex) = chrome::icon(ui.ctx(), "PanelRight") {
        let icon_r = Rect::from_center_size(fold_rect.center(), vec2(14.0, 14.0));
        ui.painter().image(tex.id(), icon_r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), p.secondary);
    }
    fold_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Hide Side Panel"));
    if fold_resp.on_hover_text("Hide Side Panel").clicked() {
        fold = true;
    }

    // Measure and distribute the 4 tabs across the remaining strip width.
    let tabs_right = (fold_rect.left() - 2.0).max(bar_rect.left() + 40.0);
    let tabs_w = (tabs_right - bar_rect.left()).max(40.0);
    let font = theme::semibold(if tabs_w < 180.0 { 10.0 } else { 11.0 });
    let mut galleys = Vec::with_capacity(RightZoneTab::ALL.len());
    let mut text_sum = 0.0f32;
    for tab in RightZoneTab::ALL {
        let is_active = tab == active;
        let title = match tab {
            RightZoneTab::Bookmarks if tabs_w < 180.0 => "Marks",
            RightZoneTab::Difficulty if tabs_w < 180.0 => "Diff",
            _ => tab.label(),
        };
        let g = ui.painter().layout_no_wrap(title.to_string(), font.clone(), Color32::PLACEHOLDER);
        text_sum += g.size().x;
        galleys.push((tab, is_active, g));
    }
    let extra_each = (tabs_w - text_sum) / RightZoneTab::ALL.len() as f32;
    let mut x = bar_rect.left();
    for (tab, is_active, g) in galleys {
        let ideal_w = if extra_each >= 0.0 { g.size().x + extra_each } else { tabs_w * (g.size().x / text_sum.max(1.0)) };
        let w = ideal_w.min((tabs_right - x).max(0.0));
        let tab_rect = Rect::from_min_max(Pos2::new(x, bar_rect.top()), Pos2::new(x + w, bar_rect.bottom()));
        let resp = ui.interact(tab_rect, ui.scope_id().with(("right-zone-tab", tab.id())), Sense::click());
        if resp.hovered() && !is_active {
            chrome::squircle_filled(ui.painter(), tab_rect.shrink2(vec2(1.0, 3.0)), theme::CONTROL, p.hover);
        }
        let text_color = if is_active || resp.hovered() { p.text } else { p.secondary };
        let gx = tab_rect.center().x - g.size().x * 0.5;
        let gy = tab_rect.center().y - g.size().y * 0.5;
        ui.painter().galley(Pos2::new(gx, gy), g, text_color);
        if is_active {
            let line = Rect::from_min_max(Pos2::new(tab_rect.left() + 3.0, bar_rect.bottom() - 2.0), Pos2::new(tab_rect.right() - 3.0, bar_rect.bottom()));
            ui.painter().rect_filled(line, CornerRadius::same(crate::theme::RADIUS_MARK), p.accent);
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

//! Unified tabbed Right Zone (`Media | History | Bookmarks | Difficulty`, Wave 2 `W2-Q1`).
//!
//! Renders a proportional `32 px` top horizontal tab bar (sized to text width at `11.5 px` so all
//! four labels fit cleanly inside `~240 px` alongside the `"Hide Right Zone"` collapse button with
//! zero truncation) and dispatches the active tab body to Media (`browser::show`), full-height
//! History, Bookmarks, or Difficulty.

use crate::inspector::{Ask, Inspector};
use dawsu_application::{Application, RightZoneTab, view::SceneSnapshot};
use eframe::egui::{self, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, Vec2, pos2, vec2};
use std::path::{Path, PathBuf};

/// Ordered Right Zone tabs rendered left-to-right in the top bar.
pub const TABS: [(RightZoneTab, &str); 4] = [
    (RightZoneTab::Media, "Media"),
    (RightZoneTab::History, "History"),
    (RightZoneTab::Bookmarks, "Bookmarks"),
    (RightZoneTab::Difficulty, "Difficulty"),
];

const TAB_BAR_H: f32 = 32.0;
const TAB_FONT_SIZE: f32 = 11.5;
const TAB_MAX_PAD_X: f32 = 6.0;
const FOLD_BUTTON_SIZE: f32 = 20.0;
const FOLD_RESERVE: f32 = 24.0;

/// Computes content-proportional widths for tabs sharing `budget` px.
///
/// When `budget >= sum(text_widths)`, extra room is split evenly up to `2 * TAB_MAX_PAD_X` (`12 px`)
/// per tab so labels get crisp padding without stretching across wide panels. When `budget` is
/// narrower than `sum(text_widths)`, widths scale proportionally so tabs never overflow.
pub(crate) fn tab_widths(text_widths: &[f32], budget: f32) -> Vec<f32> {
    if text_widths.is_empty() {
        return Vec::new();
    }
    let avail = budget.max(0.0);
    let text_sum: f32 = text_widths.iter().map(|w| w.max(0.0)).sum();
    if text_sum <= 0.0 {
        return vec![avail / text_widths.len() as f32; text_widths.len()];
    }
    if avail >= text_sum {
        let pad_each = ((avail - text_sum) / text_widths.len() as f32).min(TAB_MAX_PAD_X * 2.0);
        text_widths.iter().map(|w| w.max(0.0) + pad_each).collect()
    } else {
        let scale = avail / text_sum;
        text_widths.iter().map(|w| w.max(0.0) * scale).collect()
    }
}

/// Formats a bookmark timestamp (`mm:ss.mmm`), guarding non-finite inputs.
pub(crate) fn format_bookmark_time(ms: f64) -> String {
    if !ms.is_finite() {
        return "00:00.000".into();
    }
    crate::transport::clock(ms)
}

/// One History row (`historyRows`), ordered newest-first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HistoryRow {
    pub label: String,
    pub position: usize,
    pub current: bool,
    pub undone: bool,
}

/// Builds newest-first history rows; steps after `position` are undone.
pub(crate) fn history_rows(steps: &[String], position: usize) -> Vec<HistoryRow> {
    steps
        .iter()
        .enumerate()
        .rev()
        .map(|(index, label)| HistoryRow {
            label: label.clone(),
            position: index,
            current: index == position,
            undone: index > position,
        })
        .collect()
}

/// One Bookmark row with its formatted timestamp and active selection flag.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BookmarkRow {
    pub time: f64,
    pub label: String,
    pub clock: String,
    pub current: bool,
}

pub(crate) fn bookmark_rows(marks: &[(f64, Option<String>)], picked: Option<f64>) -> Vec<BookmarkRow> {
    marks
        .iter()
        .map(|(time, label)| BookmarkRow {
            time: *time,
            label: label.clone().unwrap_or_default(),
            clock: format_bookmark_time(*time),
            current: picked == Some(*time),
        })
        .collect()
}

pub(crate) fn resolve_bookmark_pick(current_path: Option<&Path>, pick: Option<&(PathBuf, f64)>, marks: &[(f64, Option<String>)]) -> Option<f64> {
    let (pick_path, pick_time) = pick?;
    if current_path != Some(pick_path.as_path()) {
        return None;
    }
    marks.iter().any(|(time, _)| *time == *pick_time).then_some(*pick_time)
}

/// Draws the unified Right Zone: proportional top tab bar + active tab content.
pub fn show(
    ui: &mut egui::Ui,
    app: &mut Application,
    scene: Option<&SceneSnapshot>,
    browser: &mut crate::browser::Browser,
    inspector: &mut Inspector,
    keys_mode: bool,
    fold_requested: &mut bool,
) -> Option<Ask> {
    match show_tab_bar(ui, app, fold_requested) {
        RightZoneTab::Media => {
            crate::browser::show(ui, app, scene, browser);
            None
        }
        RightZoneTab::History => {
            show_history(ui, app, scene, inspector, keys_mode);
            None
        }
        RightZoneTab::Bookmarks => {
            show_bookmarks(ui, app, inspector, keys_mode);
            None
        }
        RightZoneTab::Difficulty => show_difficulty(ui, app, scene, inspector, keys_mode),
    }
}

fn show_tab_bar(ui: &mut egui::Ui, app: &mut Application, fold_requested: &mut bool) -> RightZoneTab {
    let p = crate::theme::palette();
    let current = app.preferences().right_zone_tab;
    let (bar_rect, _) = ui.allocate_exact_size(vec2(ui.available_width().max(80.0), TAB_BAR_H), Sense::hover());

    ui.painter().rect_filled(bar_rect, 0.0, p.panel);
    ui.painter().line_segment(
        [pos2(bar_rect.left(), bar_rect.bottom() - 0.5), pos2(bar_rect.right(), bar_rect.bottom() - 0.5)],
        Stroke::new(1.0, p.border),
    );

    // Measure with semibold so switching the active tab never causes horizontal jitter.
    let semi = FontId::new(TAB_FONT_SIZE, crate::theme::semi_family());
    let measured: Vec<f32> = TABS
        .iter()
        .map(|(_, label)| ui.painter().layout_no_wrap((*label).to_string(), semi.clone(), p.text).size().x)
        .collect();
    let widths = tab_widths(&measured, (bar_rect.width() - FOLD_RESERVE).max(0.0));

    let mut next_tab = current;
    let mut x = bar_rect.left();
    for (i, ((tab, label), tab_w)) in TABS.iter().copied().zip(widths.iter().copied()).enumerate() {
        let tab_rect = Rect::from_min_size(pos2(x, bar_rect.top()), vec2(tab_w, TAB_BAR_H));
        let resp = ui.interact(tab_rect, ui.make_persistent_id(("right-zone-tab", label)), Sense::click());
        let active = current == tab;
        let ink = if active { p.text } else if resp.hovered() { p.secondary } else { p.muted };
        let font = if active { semi.clone() } else { FontId::proportional(TAB_FONT_SIZE) };
        let mut job = egui::text::LayoutJob::simple_singleline(label.to_string(), font, ink);
        job.wrap = egui::text::TextWrapping::truncate_at_width((tab_w - 2.0).max(8.0));
        let galley = ui.fonts_mut(|f| f.layout_job(job));
        ui.painter().galley(pos2(tab_rect.center().x - galley.size().x * 0.5, tab_rect.center().y - galley.size().y * 0.5), galley, ink);

        if active {
            let inset = ((tab_w - measured[i]) * 0.25).clamp(0.0, 4.0);
            let indicator = Rect::from_min_max(pos2(tab_rect.left() + inset, bar_rect.bottom() - 2.0), pos2(tab_rect.right() - inset, bar_rect.bottom()));
            ui.painter().rect_filled(indicator, 0.0, p.accent);
        }
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, active, label));
        if resp.clicked() && !active {
            next_tab = tab;
        }
        x += tab_w;
    }

    if next_tab != current {
        app.set_right_zone_tab(next_tab);
    }

    let fold_rect = Rect::from_center_size(pos2(bar_rect.right() - FOLD_BUTTON_SIZE * 0.5, bar_rect.center().y), Vec2::splat(FOLD_BUTTON_SIZE));
    let fold_resp = ui.interact(fold_rect, ui.make_persistent_id("right-zone-hide"), Sense::click());
    if fold_resp.hovered() {
        ui.painter().rect_filled(fold_rect, CornerRadius::same(4), p.hover);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let fold_tint = if fold_resp.hovered() { p.text } else { p.secondary };
    if let Some(tex) = crate::chrome::icon(ui.ctx(), "PanelRight") {
        let icon_rect = Rect::from_center_size(fold_rect.center(), Vec2::splat(14.0));
        ui.painter().image(tex.id(), icon_rect, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), fold_tint);
    }
    fold_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Hide Right Zone"));
    if fold_resp.on_hover_text("Hide Right Zone").clicked() {
        *fold_requested = true;
    }
    next_tab
}

fn action_button(ui: &mut egui::Ui, enabled: bool, text: &str) -> egui::Response {
    ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(text).size(12.0)).fill(crate::theme::palette().control).corner_radius(4).min_size(vec2(0.0, 26.0)),
    )
}

fn show_history(ui: &mut egui::Ui, app: &mut Application, scene: Option<&SceneSnapshot>, inspector: &mut Inspector, keys_mode: bool) {
    let p = crate::theme::palette();
    ui.add_space(6.0);
    let Some(scene) = scene else {
        ui.label(RichText::new("Open a difficulty to view edit history.").size(12.0).color(p.secondary));
        return;
    };
    if keys_mode {
        ui.label(RichText::new("Hitsound history is paused in Keysounds mode. Use Ctrl+Z / Ctrl+Y for piano roll edits.").size(11.5).color(p.muted));
        ui.add_space(4.0);
    }
    let steps: Vec<String> = std::iter::once("Opened difficulty".to_string()).chain(scene.history.iter().cloned()).collect();
    let rows = history_rows(&steps, scene.history_position);
    let enabled = !keys_mode && !app.is_busy();

    egui::ScrollArea::vertical().id_salt("right-zone-history").auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        for row in rows {
            let text = if row.undone { RichText::new(&row.label).size(12.0).weak().italics() } else { RichText::new(&row.label).size(12.0) };
            let btn = egui::Button::selectable(row.current, text).truncate().min_size(vec2(ui.available_width().max(40.0), 24.0));
            let response = ui
                .add_enabled(enabled, btn)
                .on_hover_text(&row.label)
                .on_disabled_hover_text("Switch to Hitsounds or Drums mode to jump through hitsound history");
            if row.current && inspector.history_seen != Some(scene.history_position) {
                response.scroll_to_me(None);
                inspector.history_seen = Some(scene.history_position);
            }
            if response.clicked() {
                app.go_to_history(row.position);
            }
        }
    });
}

fn read_bookmarks(app: &Application) -> Vec<(f64, Option<String>)> {
    app.document().map(|d| d.bookmarks().iter().map(|b| (b.time.ms(), b.label.clone())).collect()).unwrap_or_default()
}

fn show_bookmarks(ui: &mut egui::Ui, app: &mut Application, inspector: &mut Inspector, keys_mode: bool) {
    let p = crate::theme::palette();
    let path = app.document().map(|d| d.path.clone());
    let locked = app.is_busy() || app.is_stroke_open() || keys_mode;
    let ready = !locked && path.is_some();

    ui.add_space(6.0);
    let initial_count = app.document().map_or(0, |d| d.bookmarks().len());
    ui.horizontal(|ui| {
        let count_text = if initial_count == 1 { "1 bookmark".to_string() } else { format!("{initial_count} bookmarks") };
        ui.label(RichText::new(count_text).size(11.5).color(p.muted));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let add_btn = action_button(ui, ready, "+ Add")
                .on_hover_text("Add bookmark at the playhead (Ctrl+B)")
                .on_disabled_hover_text(if keys_mode { "Switch to Hitsounds or Drums mode to edit bookmarks" } else { "Open a difficulty to add bookmarks" });
            if add_btn.clicked() {
                let at = app.position_ms();
                app.command("addBookmark");
                if let Some(doc_path) = path.clone()
                    && let Some(picked) = app.document().and_then(|d| {
                        d.bookmarks().iter().min_by(|a, b| (a.time.ms() - at).abs().total_cmp(&(b.time.ms() - at).abs())).map(|b| b.time.ms())
                    })
                {
                    inspector.bookmark_pick = Some((doc_path, picked));
                }
            }
        });
    });
    ui.add_space(4.0);

    let mut bookmarks = read_bookmarks(app);
    let picked_time = resolve_bookmark_pick(path.as_deref(), inspector.bookmark_pick.as_ref(), &bookmarks);
    if picked_time.is_none() {
        inspector.bookmark_pick = None;
    }
    let mut rows = bookmark_rows(&bookmarks, picked_time);
    let picked_row = rows.iter().find(|r| r.current).cloned();
    let picked_enabled = !locked && picked_row.is_some();
    let mut removed = false;

    egui::Panel::bottom("right-zone-bookmarks-foot").frame(egui::Frame::NONE).show(ui, |ui| {
        let sep_y = ui.cursor().top();
        let avail = ui.available_rect_before_wrap();
        ui.painter().line_segment([pos2(avail.left(), sep_y), pos2(avail.right(), sep_y)], Stroke::new(1.0, p.border));
        ui.add_space(6.0);
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        ui.horizontal_wrapped(|ui| {
            if action_button(ui, picked_enabled, "Go to").clicked()
                && let Some(row) = picked_row.as_ref()
            {
                app.jump_to_bookmark(row.time);
            }
            if action_button(ui, picked_enabled, "Rename…").clicked()
                && let (Some(row), Some(doc_path)) = (picked_row.as_ref(), path.clone())
            {
                inspector.open_bookmark_modal(doc_path, row.time, true, row.label.clone());
            }
            if action_button(ui, picked_enabled, "Remove").clicked()
                && let Some(row) = picked_row.as_ref()
            {
                if let Err(error) = app.remove_bookmark(row.time) {
                    app.set_error(Some(error));
                } else {
                    inspector.bookmark_pick = None;
                    removed = true;
                }
            }
        });
        ui.horizontal(|ui| {
            if action_button(ui, ready, "Previous").on_hover_text("Previous bookmark (Ctrl+←)").clicked() {
                app.command("previousBookmark");
            }
            if action_button(ui, ready, "Next").on_hover_text("Next bookmark (Ctrl+→)").clicked() {
                app.command("nextBookmark");
            }
        });
        ui.add_space(6.0);
    });

    if removed {
        bookmarks = read_bookmarks(app);
        rows = bookmark_rows(&bookmarks, None);
    }

    egui::ScrollArea::vertical().id_salt("right-zone-bookmarks").auto_shrink([false, false]).show(ui, |ui| {
        if path.is_none() {
            ui.label(RichText::new("Open a difficulty to manage bookmarks.").size(12.0).color(p.secondary));
            return;
        }
        if rows.is_empty() {
            ui.label(RichText::new("No bookmarks. Add one at the playhead with + Add.").size(12.0).color(p.secondary));
            return;
        }
        ui.spacing_mut().item_spacing.y = 2.0;
        for row in &rows {
            let (rect, mut resp) = ui.allocate_exact_size(vec2(ui.available_width().max(40.0), 24.0), if locked { Sense::hover() } else { Sense::click() });
            let bg = if row.current { p.selected } else if !locked && resp.hovered() { p.hover } else { Color32::TRANSPARENT };
            if bg != Color32::TRANSPARENT {
                ui.painter().rect_filled(rect, 4.0, bg);
            }
            ui.painter().circle_filled(pos2(rect.left() + 10.0, rect.center().y), 3.0, if row.current { p.accent } else { p.secondary });
            let time_col = if row.current { p.text } else { p.secondary };
            let time_galley = ui.painter().layout_no_wrap(row.clock.clone(), FontId::monospace(11.5), time_col);
            let time_x = rect.right() - 8.0 - time_galley.size().x;
            ui.painter().galley(pos2(time_x, rect.center().y - time_galley.size().y * 0.5), time_galley, time_col);
            if !row.label.is_empty() {
                let mut job = egui::text::LayoutJob::simple_singleline(row.label.clone(), FontId::proportional(12.0), p.text);
                job.wrap = egui::text::TextWrapping::truncate_at_width((time_x - (rect.left() + 20.0) - 8.0).max(16.0));
                let label_galley = ui.fonts_mut(|f| f.layout_job(job));
                let truncated = label_galley.rows.first().is_some_and(|r| r.glyphs.len() < row.label.chars().count());
                ui.painter().galley(pos2(rect.left() + 20.0, rect.center().y - label_galley.size().y * 0.5), label_galley, p.text);
                if truncated {
                    resp = resp.on_hover_text(&row.label);
                }
            }
            let a11y_label = if row.label.is_empty() { row.clock.clone() } else { format!("{} · {}", row.label, row.clock) };
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, !locked, row.current, &a11y_label));
            if !locked && let Some(doc_path) = path.clone() {
                if resp.double_clicked() {
                    inspector.bookmark_pick = Some((doc_path, row.time));
                    app.jump_to_bookmark(row.time);
                } else if resp.clicked() {
                    inspector.bookmark_pick = Some((doc_path, row.time));
                }
            }
        }
    });
}

fn show_difficulty(ui: &mut egui::Ui, app: &mut Application, scene: Option<&SceneSnapshot>, inspector: &mut Inspector, keys_mode: bool) -> Option<Ask> {
    let p = crate::theme::palette();
    ui.add_space(6.0);
    let Some(scene) = scene else {
        ui.label(RichText::new("Open a difficulty to inspect difficulty settings.").size(12.0).color(p.secondary));
        return None;
    };
    let path = app.document().map(|d| d.path.clone());
    let ready = !(app.is_busy() || app.is_stroke_open()) && !keys_mode;
    let mut asked = None;

    egui::ScrollArea::vertical().id_salt("right-zone-difficulty").auto_shrink([false, false]).show(ui, |ui| {
        let strip = crate::problems::strip_data(app, scene, &inspector.objects, inspector.view.0, inspector.view.1);
        if let Some(time) = crate::problems::show_strip(ui, &strip) {
            app.seek(time);
        }
        ui.add_space(4.0);
        crate::coverage::show(ui, app, scene, &mut inspector.coverage_filter);
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            if action_button(ui, ready, "Generate…").clicked() {
                asked = Some(Ask::Generate);
            }
            if action_button(ui, ready, "New…").clicked() {
                asked = Some(Ask::NewDifficulty);
            }
            if action_button(ui, ready, "Copy…").clicked() {
                asked = Some(Ask::Copy);
            }
            if action_button(ui, ready, "Merge settings…").clicked() {
                asked = Some(Ask::MergeSettings);
            }
        });
        ui.add_space(8.0);
        if !scene.difficulties.is_empty() {
            ui.label(RichText::new("Difficulties").size(11.5).color(p.muted));
            ui.add_space(2.0);
            ui.spacing_mut().item_spacing.y = 2.0;
            for difficulty in &scene.difficulties {
                let name = difficulty.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                let current = path.as_deref() == Some(difficulty.as_path());
                let btn = egui::Button::selectable(current, RichText::new(&name).size(12.0))
                    .truncate()
                    .min_size(vec2(ui.available_width().max(40.0), 24.0));
                if ui.add(btn).on_hover_text(&name).clicked() && !current {
                    app.request_open(difficulty.clone());
                }
            }
        }
    });
    asked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_widths_fit_all_four_labels_inside_216_px_with_positive_padding() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        let mut measured = Vec::new();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let font = FontId::new(TAB_FONT_SIZE, crate::theme::semi_family());
            for (_, label) in TABS {
                measured.push(ui.painter().layout_no_wrap(label.to_string(), font.clone(), Color32::WHITE).size().x);
            }
        });
        out.textures_delta.clear();

        assert_eq!(measured.len(), 4);
        let budget = 216.0;
        let widths = tab_widths(&measured, budget);
        assert_eq!(widths.len(), 4);
        let total: f32 = widths.iter().sum();
        assert!(
            total <= budget + 0.01,
            "all 4 proportional tabs must fit within {budget} px (got {total:.2} px, measured={measured:?}, widths={widths:?})"
        );
        for (i, ((_, label), (text_w, tab_w))) in TABS.iter().zip(measured.iter().zip(widths.iter())).enumerate() {
            assert!(
                *tab_w > *text_w + 2.0,
                "tab {i} ({label}) must have positive padding with zero truncation: text={text_w:.2}, tab={tab_w:.2}"
            );
        }

        // Wide panels cap horizontal padding so tabs stay compact instead of stretching arbitrarily.
        let wide = tab_widths(&measured, 600.0);
        for (text_w, tab_w) in measured.iter().zip(wide.iter()) {
            assert!((*tab_w - (*text_w + TAB_MAX_PAD_X * 2.0)).abs() < 0.01);
        }

        // Extremely narrow budgets scale proportionally without overflowing.
        let narrow = tab_widths(&[40.0, 60.0], 50.0);
        assert!((narrow.iter().sum::<f32>() - 50.0).abs() < 0.01);
        assert!(narrow[1] > narrow[0]);
    }

    #[test]
    fn tab_bar_renders_all_four_tabs_and_hide_button_inside_240_px_with_accesskit_roles() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        ctx.enable_accesskit();
        let mut app = Application::headless();
        let mut fold_requested = false;
        let mut panel_rect = Rect::NOTHING;

        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let resp = egui::Panel::right("test-right-zone")
                .exact_size(240.0)
                .frame(egui::Frame::NONE)
                .show(ui, |ui| {
                    let _ = show_tab_bar(ui, &mut app, &mut fold_requested);
                });
            panel_rect = resp.response.rect;
        });
        out.textures_delta.clear();

        assert!(!fold_requested);
        let update = out.platform_output.accesskit_update.expect("accesskit update");
        let mut tabs: Vec<(String, bool)> = update
            .nodes
            .iter()
            .filter(|(_, n)| n.role() == egui::accesskit::Role::Tab)
            .map(|(_, n)| {
                if let Some(bounds) = n.bounds() {
                    assert!(
                        bounds.x1 <= f64::from(panel_rect.right()) + 0.5,
                        "tab {:?} right edge ({:.2}) must stay inside 240 px Right Zone ({:.2})",
                        n.label(),
                        bounds.x1,
                        panel_rect.right()
                    );
                }
                (n.label().unwrap_or_default().to_string(), n.toggled() == Some(egui::accesskit::Toggled::True))
            })
            .collect();
        tabs.sort();
        assert_eq!(
            tabs,
            vec![
                ("Bookmarks".into(), false),
                ("Difficulty".into(), false),
                ("History".into(), false),
                ("Media".into(), true),
            ]
        );
        let hide = update
            .nodes
            .iter()
            .find(|(_, n)| n.role() == egui::accesskit::Role::Button && n.label() == Some("Hide Right Zone"))
            .expect("tab bar must expose 'Hide Right Zone' button");
        if let Some(bounds) = hide.1.bounds() {
            assert!(bounds.x1 <= f64::from(panel_rect.right()) + 0.5, "'Hide Right Zone' must fit inside 240 px panel");
        }
        assert!(panel_rect.width() <= 240.5, "tab bar must not expand a 240 px Right Zone: {panel_rect:?}");
    }

    #[test]
    fn format_bookmark_time_and_history_rows_preserve_ordering_and_bounds() {
        assert_eq!(format_bookmark_time(0.0), "00:00.000");
        assert_eq!(format_bookmark_time(1_250.9), "00:01.250");
        assert_eq!(format_bookmark_time(65_432.0), "01:05.432");
        assert_eq!(format_bookmark_time(-100.0), "00:00.000");
        assert_eq!(format_bookmark_time(f64::NAN), "00:00.000");
        assert_eq!(format_bookmark_time(f64::INFINITY), "00:00.000");

        let steps = vec!["Opened difficulty".to_string(), "Draw hit".to_string(), "Move 4 hits".to_string()];
        let rows = history_rows(&steps, 1);
        assert_eq!(
            rows,
            vec![
                HistoryRow { label: "Move 4 hits".into(), position: 2, current: false, undone: true },
                HistoryRow { label: "Draw hit".into(), position: 1, current: true, undone: false },
                HistoryRow { label: "Opened difficulty".into(), position: 0, current: false, undone: false },
            ]
        );
        assert!(history_rows(&[], 0).is_empty());

        let marks = vec![(1000.0, Some("Chorus".into())), (2500.0, None)];
        let b_rows = bookmark_rows(&marks, Some(2500.0));
        assert_eq!(
            b_rows,
            vec![
                BookmarkRow { time: 1000.0, label: "Chorus".into(), clock: "00:01.000".into(), current: false },
                BookmarkRow { time: 2500.0, label: String::new(), clock: "00:02.500".into(), current: true },
            ]
        );
        let a = PathBuf::from("a.osu");
        let b = PathBuf::from("b.osu");
        assert_eq!(resolve_bookmark_pick(Some(&a), Some(&(a.clone(), 1000.0)), &marks), Some(1000.0));
        assert_eq!(resolve_bookmark_pick(Some(&b), Some(&(a.clone(), 1000.0)), &marks), None);
        assert_eq!(resolve_bookmark_pick(Some(&a), Some(&(a.clone(), 9999.0)), &marks), None);
    }

    #[test]
    fn tab_bar_click_switches_tab_and_hide_button_sets_fold_requested() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        ctx.enable_accesskit();
        let mut app = Application::headless();
        let mut fold_requested = false;
        let mut panel_rect = Rect::NOTHING;

        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let resp = egui::Panel::right("test-rz-click")
                .exact_size(240.0)
                .frame(egui::Frame::NONE)
                .show(ui, |ui| {
                    let _ = show_tab_bar(ui, &mut app, &mut fold_requested);
                });
            panel_rect = resp.response.rect;
        });
        out.textures_delta.clear();

        let click = |pt: Pos2| egui::RawInput {
            events: vec![
                egui::Event::PointerMoved(pt),
                egui::Event::PointerButton { pos: pt, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE },
                egui::Event::PointerButton { pos: pt, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE },
            ],
            ..Default::default()
        };

        let hide_pt = pos2(panel_rect.right() - FOLD_BUTTON_SIZE * 0.5, panel_rect.top() + TAB_BAR_H * 0.5);
        let mut out = ctx.run_ui(click(hide_pt), |ui| {
            egui::Panel::right("test-rz-click").exact_size(240.0).frame(egui::Frame::NONE).show(ui, |ui| {
                let _ = show_tab_bar(ui, &mut app, &mut fold_requested);
            });
        });
        out.textures_delta.clear();
        assert!(fold_requested, "clicking 'Hide Right Zone' must set fold_requested = true");

        let bmk_pt = pos2(panel_rect.left() + 130.0, panel_rect.top() + TAB_BAR_H * 0.5);
        let mut out = ctx.run_ui(click(bmk_pt), |ui| {
            egui::Panel::right("test-rz-click").exact_size(240.0).frame(egui::Frame::NONE).show(ui, |ui| {
                let _ = show_tab_bar(ui, &mut app, &mut fold_requested);
            });
        });
        out.textures_delta.clear();
        assert_eq!(app.preferences().right_zone_tab, RightZoneTab::Bookmarks);
    }
}

//! The Objects overview's sibling-difficulty ribbon: "Diffs (N)" beside the overview strip shows, for
//! up to four other difficulties of the mapset, how many of their objects have a hit of this one
//! within 5 ms.

use crate::controls::{Way, paint_arrow};
use dawsu_application::preview_diff::{DiffRibbonRow, PreviewDiffCache, PreviewDiffStatus};
use dawsu_application::{Application, view::SceneSnapshot};
use eframe::egui::{self, RichText};
use std::path::PathBuf;

/// The width of the Previous and Next issue buttons.
const NAV_W: f32 = 22.0;

pub const RIBBON_HEIGHT: f32 = 28.0;
pub const MAX_ROWS: usize = 4;

/// `ribbonRowRects`: each row's top and height inside the ribbon, one pixel apart, at most four.
pub fn row_rects(count: usize, total_height: f32) -> Vec<(f32, f32)> {
    let count = count.min(MAX_ROWS);
    if count == 0 {
        return Vec::new();
    }
    let gap = 1.0;
    let height = ((total_height - gap * (count - 1) as f32) / count as f32).floor().max(4.0);
    (0..count).map(|index| (index as f32 * (height + gap), height)).collect()
}

pub fn summary(row: &DiffRibbonRow) -> String {
    match &row.status {
        PreviewDiffStatus::UnsupportedMode { .. } => format!("{}: non-standard mode (preview unavailable)", row.version),
        PreviewDiffStatus::Unreadable { .. } => format!("{}: could not read file", row.version),
        PreviewDiffStatus::Ready => {
            let (matched, unmatched) = row.buckets.iter().fold((0u32, 0u32), |(m, u), b| (m + u32::from(b.matched), u + u32::from(b.unmatched)));
            format!("{}: {matched} matched, {unmatched} unmatched", row.version)
        }
    }
}

/// Kept between frames: whether the ribbon is open, its rows, and what they were worked out from.
#[derive(Default)]
pub struct Ribbon {
    open: bool,
    rows: Vec<DiffRibbonRow>,
    cache: PreviewDiffCache,
    made_for: Option<(PathBuf, Vec<u64>)>,
}

/// The other difficulties the ribbon compares, at most four (`siblings`).
fn siblings(scene: &SceneSnapshot) -> Vec<PathBuf> {
    scene.difficulties.iter().filter(|p| **p != scene.path).take(MAX_ROWS).cloned().collect()
}

/// The issue the bar's Fix mends: the one under the playhead when it can be fixed, else the first
/// that can. `true` when it is away from the playhead, so Fix moves the playhead there first.
pub fn fix_target(points: &[crate::problems::Point], now: f64) -> Option<(&crate::problems::Point, bool)> {
    let under = points.iter().find(|p| p.fixable && (p.time - now).abs() < 1.0);
    under.map(|p| (p, false)).or_else(|| points.iter().find(|p| p.fixable).map(|p| (p, true)))
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct FixInfo {
    time: f64,
    kind: &'static str,
    seek: bool,
}

#[derive(Clone, Copy, Debug)]
struct BarState {
    fix: Option<FixInfo>,
    siblings: usize,
    ribbon_open: bool,
    busy: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct BarOutcome {
    step: Option<bool>,
    fix: Option<(f64, bool)>,
    toggle_ribbon: bool,
    #[cfg(test)]
    widget_rects: Vec<(&'static str, egui::Rect)>,
}

/// The timeline can include issues outside the Save check. Show what adds up to the badge.
fn issue_sources(diag: &crate::problems::Diagnostics) -> String {
    let mut parts = Vec::new();
    if diag.problem_count > 0 {
        parts.push(format!("{} from Save", diag.problem_count));
    }
    if diag.orphaned_count > 0 {
        let hits = if diag.orphaned_count == 1 { "hit" } else { "hits" };
        parts.push(format!("{} {hits} with no object", diag.orphaned_count));
    }
    if diag.empty_count > 0 {
        let objects = if diag.empty_count == 1 { "object" } else { "objects" };
        parts.push(format!("{} {objects} with no hit", diag.empty_count));
    }
    parts.join(" · ")
}

/// Keep the diagnostics and their controls inside the overview header cell.
fn render_overview_bar(ui: &mut egui::Ui, cell: egui::Rect, diag: &crate::problems::Diagnostics, state: BarState) -> BarOutcome {
    let p = crate::theme::palette();
    let mut inner =
        egui::Rect::from_min_max(egui::pos2(cell.left() + 4.0, cell.top() + 1.0), egui::pos2((cell.right() - 4.0).max(cell.left() + 4.0), cell.bottom()));
    if inner.width() <= 1.0 || inner.height() <= 1.0 {
        return BarOutcome::default();
    }
    let total = diag.points.len();
    let mut outcome = BarOutcome::default();
    if total > 0 && inner.height() >= 38.0 {
        let caption = egui::Rect::from_min_max(egui::pos2(inner.left() + 2.0, inner.bottom() - 19.0), inner.max);
        inner.max.y = caption.top();
        ui.scope_builder(egui::UiBuilder::new().max_rect(caption).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
            ui.shrink_clip_rect(caption);
            ui.add(egui::Label::new(RichText::new(issue_sources(diag)).size(11.0).color(p.secondary)).truncate());
        });
    }
    ui.scope_builder(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
        ui.set_clip_rect(ui.clip_rect().intersect(inner));
        let spacing = ui.spacing_mut();
        spacing.item_spacing.x = 2.0;
        spacing.button_padding = egui::vec2(4.0, 1.0);
        spacing.interact_size = egui::vec2(0.0, 18.0);

        let measure_btn_w = |ui: &egui::Ui, text: &str, min_w: f32| -> f32 {
            let text_w = ui.painter().layout_no_wrap(text.to_owned(), egui::FontId::proportional(10.0), p.text).size().x;
            (text_w + 10.0).ceil().max(min_w)
        };
        let diffs_full = format!("Diffs ({})", state.siblings);
        let diffs_short = format!("D({})", state.siblings);
        let diffs_full_w = if state.siblings > 0 { measure_btn_w(ui, &diffs_full, 0.0) } else { 0.0 };
        let diffs_short_w = if state.siblings > 0 { measure_btn_w(ui, &diffs_short, 0.0) } else { 0.0 };

        const CLEAR: &str = "No timeline issues";
        if total == 0 {
            let clear_w = ui.painter().layout_no_wrap(CLEAR.to_owned(), crate::theme::semibold(10.0), p.play).size().x + 12.0;
            let reserve = clear_w + if state.siblings > 0 { diffs_full_w + 4.0 } else { 2.0 };
            let budget = (inner.width() - reserve).max(0.0);
            for title in ["Objects overview", "Overview"] {
                let galley = ui.painter().layout_no_wrap(title.to_owned(), egui::FontId::proportional(11.0), p.secondary);
                let title_w = galley.size().x + 6.0;
                if title_w <= budget {
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(title_w, 18.0), egui::Sense::hover());
                    ui.painter().galley(egui::pos2(rect.left() + 2.0, rect.center().y - galley.size().y * 0.5), galley, p.secondary);
                    #[cfg(test)]
                    outcome.widget_rects.push(("label", rect));
                    break;
                }
            }
        }

        let colour = if total == 0 { p.play } else { p.warning };
        let full_badge = match total {
            0 => CLEAR.to_owned(),
            1 => "1 issue".to_owned(),
            n => format!("{n} issues"),
        };
        let nav_reserve = if total > 0 {
            let fix_w = if state.fix.is_some() { measure_btn_w(ui, "Fix", 0.0) + 2.0 } else { 0.0 };
            NAV_W + 2.0 + NAV_W + 2.0 + fix_w
        } else {
            0.0
        };
        let mut galley = ui.painter().layout_no_wrap(full_badge.clone(), crate::theme::semibold(10.0), colour);
        if total > 0 && galley.size().x + 10.0 + nav_reserve > ui.available_width() {
            galley = ui.painter().layout_no_wrap(format!("{total}"), crate::theme::semibold(10.0), colour);
        }
        let pill_w = (galley.size().x + 10.0).min(ui.available_width().max(0.0));
        if pill_w > 4.0 {
            let wash = egui::Color32::from_rgba_unmultiplied(colour.r(), colour.g(), colour.b(), 36);
            let (pill, response) = ui.allocate_exact_size(egui::vec2(pill_w, 16.0), if total > 0 { egui::Sense::click() } else { egui::Sense::hover() });
            ui.painter().rect_filled(pill, crate::theme::RADIUS_SMALL, wash);
            if total > 0 {
                crate::controls::focus_ring(ui, pill, &response);
                response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &full_badge));
                // The same step as Next issue.
                if response.clicked() {
                    outcome.step = Some(true);
                }
            } else {
                response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, CLEAR));
            }
            ui.painter().galley(pill.center() - galley.size() * 0.5, galley, colour);
            response.on_hover_text(if total > 0 {
                "Click for the next issue on the timeline. The bottom bar counts all Save warnings, including those without a time."
            } else {
                "No issues on this timeline. Export checks the files it writes separately."
            });
            #[cfg(test)]
            outcome.widget_rects.push(("badge", pill));
        }

        if total > 0 {
            let nav_btn = |ui: &mut egui::Ui, way: Way, name: &str| {
                let (rect, resp) = ui.allocate_exact_size(egui::vec2(NAV_W, 18.0), egui::Sense::click());
                crate::chrome::squircle_filled(ui.painter(), rect, crate::theme::CONTROL, if resp.hovered() { p.hover } else { p.control });
                paint_arrow(ui.painter(), rect.center(), way, p.text);
                crate::controls::focus_ring(ui, rect, &resp);
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
                resp.on_hover_text(name)
            };
            if ui.available_width() >= NAV_W {
                let resp = nav_btn(ui, Way::Left, "Previous issue");
                #[cfg(test)]
                outcome.widget_rects.push(("prev", resp.rect));
                if resp.clicked() {
                    outcome.step = Some(false);
                }
            }
            if ui.available_width() >= NAV_W {
                let resp = nav_btn(ui, Way::Right, "Next issue");
                #[cfg(test)]
                outcome.widget_rects.push(("next", resp.rect));
                if resp.clicked() {
                    outcome.step = Some(true);
                }
            }
            if let Some(target) = state.fix
                && ui.available_width() >= measure_btn_w(ui, "Fix", 0.0)
            {
                let tip = if target.kind == "empty" {
                    "Add a default hitnormal to this empty object"
                } else {
                    "Snap the orphaned hit to the nearest object within 50 ms, or remove it if none (Undoable)"
                };
                let place = if target.seek { " (moves the playhead there first)" } else { "" };
                let mut fix_btn =
                    egui::Button::new(RichText::new("Fix").size(10.0).color(p.text)).corner_radius(crate::theme::RADIUS_SMALL).min_size(egui::vec2(0.0, 18.0));
                if !state.busy {
                    fix_btn = fix_btn.fill(p.control).stroke(egui::Stroke::new(1.0, p.border));
                }
                let resp = crate::controls::add_enabled(ui, !state.busy, fix_btn)
                    .on_hover_text(format!("{tip} · {}{place}", crate::problems::signed_clock(target.time)));
                #[cfg(test)]
                outcome.widget_rects.push(("fix", resp.rect));
                if resp.clicked() {
                    outcome.fix = Some((target.time, target.seek));
                }
            }
        }

        if state.siblings > 0 {
            let chosen = if ui.available_width() >= diffs_full_w {
                Some(diffs_full.as_str())
            } else if ui.available_width() >= diffs_short_w {
                Some(diffs_short.as_str())
            } else {
                None
            };
            if let Some(label) = chosen {
                let diffs = egui::Button::new(RichText::new(label).size(10.0).color(p.text))
                    .fill(if state.ribbon_open { p.selected } else { p.panel })
                    .stroke(egui::Stroke::new(1.0, p.border))
                    .corner_radius(crate::theme::RADIUS_SMALL)
                    .min_size(egui::vec2(0.0, 18.0));
                let resp = ui.add(diffs).on_hover_text("How many objects in up to 4 other difficulties have a hit of this one. Export counts hits instead.");
                #[cfg(test)]
                outcome.widget_rects.push(("diffs", resp.rect));
                if resp.clicked() {
                    outcome.toggle_ribbon = true;
                }
            }
        }
    });
    outcome
}

pub fn show(ui: &mut egui::Ui, app: &mut Application, scene: Option<&SceneSnapshot>, ribbon: &mut Ribbon, cell: egui::Rect, sound_first: bool) {
    let Some(scene) = scene else {
        *ribbon = Ribbon { cache: std::mem::take(&mut ribbon.cache), ..Ribbon::default() };
        let p = crate::theme::palette();
        let label_clip = egui::Rect::from_min_max(cell.min, egui::pos2((cell.right() - 4.0).max(cell.left()), cell.bottom()));
        ui.painter().with_clip_rect(label_clip).text(
            egui::pos2(cell.left() + 6.0, cell.center().y),
            egui::Align2::LEFT_CENTER,
            "Objects overview",
            egui::FontId::proportional(11.0),
            p.secondary,
        );
        return;
    };
    if ribbon.made_for.as_ref().is_some_and(|(path, _)| *path != scene.path) {
        ribbon.open = false;
        ribbon.rows.clear();
        ribbon.made_for = None;
    }
    let siblings = siblings(scene);
    // The Objects overview bar: every issue's count, Previous and Next, Fix and Diffs.
    let empty: Vec<f64> =
        crate::coverage::normalize(&scene.coverage, &crate::coverage::moments(scene)).issues.iter().filter(|i| i.empty).map(|i| i.time).collect();
    let problems: Vec<crate::problems::Problem> = app
        .output_problems()
        .iter()
        .map(|p| crate::problems::Problem { target: p.target.to_string_lossy().into_owned(), time: p.time, message: p.message.clone() })
        .collect();
    let orphans: &[f64] = if sound_first { &[] } else { &scene.orphaned_hits };
    let diag = crate::problems::consolidate(&problems, orphans, &empty);
    let now = app.position_ms();
    let fix = fix_target(&diag.points, now).map(|(p, seek)| FixInfo { time: p.time, kind: p.kind, seek });
    let outcome = render_overview_bar(ui, cell, &diag, BarState { fix, siblings: siblings.len(), ribbon_open: ribbon.open, busy: app.is_busy() });
    if let Some(forward) = outcome.step
        && let Some(p) = crate::problems::step(&diag.points, now, forward)
    {
        // The sort is stable. At a shared time the left arrow reaches the last
        // warning, the right arrow the first. Keep untimed entries in the F8 index.
        let is_here = |problem: &crate::problems::Problem| problem.time == p.time;
        let index = match p.kind {
            "problem" if forward => problems.iter().position(is_here),
            "problem" => problems.iter().rposition(is_here),
            _ => None,
        };
        crate::problems::go_to_issue(app, p.time, index);
    }
    if let Some((time, seek)) = outcome.fix {
        // An issue away from the playhead may be off screen: go there so the fix is seen.
        if seek {
            app.seek(time);
        }
        app.auto_fix_problem(time);
    }
    if outcome.toggle_ribbon {
        ribbon.open = !ribbon.open;
    }
    if siblings.is_empty() {
        return;
    }
    if !ribbon.open {
        return;
    }
    // The hits of this difficulty, the moments with at least one.
    let hit_times: Vec<f64> = scene.moments.hits_by_time().filter_map(|(time, _, mut hits)| hits.next().map(|_| time)).collect();
    let key = (scene.path.clone(), hit_times.iter().map(|t| t.to_bits()).collect());
    if ribbon.made_for.as_ref() != Some(&key) {
        ribbon.rows = ribbon.cache.project_ribbon(&siblings, &hit_times, app.duration_ms(), 5.0, 64);
        ribbon.made_for = Some(key);
    }
    if ribbon.rows.is_empty() {
        return;
    }
    let rects = row_rects(ribbon.rows.len(), RIBBON_HEIGHT);
    egui::Area::new(ui.scope_id().with("diff-ribbon"))
        .order(egui::Order::Foreground)
        .pivot(egui::Align2::LEFT_BOTTOM)
        .fixed_pos(egui::pos2(cell.left(), cell.top() - 4.0))
        .show(ui.ctx(), |ui| {
            crate::theme::popover().show(ui, |ui| {
                let (shown, others) = (ribbon.rows.len(), scene.difficulties.iter().filter(|path| **path != scene.path).count());
                ui.label(RichText::new("Objects with a hit of this difficulty within 5 ms").weak().small());
                let scope = format!("{shown} of {others} other difficulties. Export counts your hits instead, in every difficulty it writes.");
                ui.label(RichText::new(scope).weak().small());
                for (row, (_, height)) in ribbon.rows.iter().zip(&rects) {
                    let text = summary(row);
                    ui.horizontal(|ui| {
                        ui.set_min_height(*height);
                        ui.label(RichText::new(&row.version).strong());
                        ui.label(RichText::new(&text).weak());
                    })
                    .response
                    .on_hover_text(text);
                }
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_application::preview_diff::RibbonBucket;
    use serde_json::Value;

    /// R-UX-SHAREDBASE-SETS L4: Fix on an issue away from the playhead moves the playhead there first.
    #[test]
    fn fix_targets_the_issue_under_the_playhead_else_seeks_to_the_first_fixable() {
        let point = |time: f64, fixable: bool| crate::problems::Point { time, kind: "empty", label: String::new(), fixable };
        let points = [point(500.0, false), point(1000.0, true), point(9000.0, true)];
        let at = |now: f64| fix_target(&points, now).map(|(p, seek)| (p.time, seek));
        assert_eq!(at(9000.0), Some((9000.0, false)), "under the playhead: fix in place");
        assert_eq!(at(500.0), Some((1000.0, true)), "the issue under the playhead cannot be fixed: go to the first that can");
        assert_eq!(at(20_000.0), Some((1000.0, true)), "off screen: seek first");
        assert_eq!(fix_target(&points[..1], 500.0).map(|(p, _)| p.time), None);
    }

    #[test]
    fn the_ribbon_helpers_equal_the_recorded_js() {
        let c: Value = serde_json::from_str(include_str!("cases/diff-ribbon.json")).unwrap();
        assert_eq!(c["height"].as_f64().unwrap() as f32, RIBBON_HEIGHT);
        assert_eq!(c["max"].as_u64().unwrap() as usize, MAX_ROWS);
        for x in c["rects"].as_array().unwrap() {
            let got: Vec<(f64, f64)> =
                row_rects(x[0].as_u64().unwrap() as usize, x[1].as_f64().unwrap() as f32).iter().map(|&(y, h)| (f64::from(y), f64::from(h))).collect();
            let want: Vec<(f64, f64)> = x[2].as_array().unwrap().iter().map(|r| (r[1].as_f64().unwrap(), r[2].as_f64().unwrap())).collect();
            assert_eq!(got, want, "{x}");
        }
        for x in c["summaries"].as_array().unwrap() {
            let status = match x[1].as_str().unwrap() {
                "unsupported_mode" => PreviewDiffStatus::UnsupportedMode { mode: 3 },
                "unreadable" => PreviewDiffStatus::Unreadable { message: "io".into() },
                _ => PreviewDiffStatus::Ready,
            };
            let buckets = x[2]
                .as_array()
                .unwrap()
                .iter()
                .map(|b| RibbonBucket { matched: b[0].as_u64().unwrap() as u16, unmatched: b[1].as_u64().unwrap() as u16, silent: 0 })
                .collect();
            let row = DiffRibbonRow { path: PathBuf::new(), version: x[0].as_str().unwrap().into(), status, buckets };
            assert_eq!(summary(&row), x[3].as_str().unwrap());
        }
    }

    #[test]
    fn overview_diagnostics_bar_stays_strictly_within_header_cell_with_1058_issues() {
        let points: Vec<crate::problems::Point> =
            (0..1058).map(|i| crate::problems::Point { time: i as f64 * 100.0, kind: "empty", label: "Empty object".into(), fixable: true }).collect();
        let many = crate::problems::Diagnostics { problem_count: 0, orphaned_count: 0, empty_count: points.len(), points };
        let clear = crate::problems::Diagnostics::default();
        let fix = Some(FixInfo { time: 0.0, kind: "empty", seek: false });

        for (case, diag, fix_info, width, siblings) in [
            ("1058 issues @ 248px", &many, fix, 248.0_f32, 3usize),
            ("1058 issues @ 200px", &many, fix, 200.0_f32, 3usize),
            ("1058 issues @ 170px", &many, fix, 170.0_f32, 3usize),
            ("all clear @ 248px", &clear, None, 248.0_f32, 3usize),
            ("all clear @ 200px", &clear, None, 200.0_f32, 3usize),
        ] {
            let cell = egui::Rect::from_min_size(egui::pos2(0.0, 600.0), egui::vec2(width, 45.0));
            let ctx = egui::Context::default();
            let raw = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 700.0))), ..Default::default() };
            let mut outcome = BarOutcome::default();
            let mut out = ctx.run_ui(raw, |ui| {
                outcome = render_overview_bar(ui, cell, diag, BarState { fix: fix_info, siblings, ribbon_open: false, busy: false });
            });
            out.textures_delta.clear();

            assert!(!outcome.widget_rects.is_empty(), "{case}: expected widgets inside header cell");
            if !diag.points.is_empty() {
                for needed in ["badge", "prev", "next", "fix"] {
                    assert!(outcome.widget_rects.iter().any(|(name, _)| *name == needed), "{case}: missing {needed} control in {:?}", outcome.widget_rects);
                }
            }
            for (name, rect) in &outcome.widget_rects {
                assert!(rect.left() >= cell.left() && rect.right() <= cell.right(), "{case}: widget {name} rect {rect:?} overflowed cell {cell:?}");
            }
            for cs in &out.shapes {
                assert!(cs.clip_rect.right() <= cell.right() + 0.01, "{case}: clip rect {:?} overflowed cell right {}", cs.clip_rect, cell.right());
                let bb = cs.shape.visual_bounding_rect();
                if bb.is_positive() {
                    assert!(bb.right() <= cell.right() + 0.01 && bb.left() >= cell.left() - 0.01, "{case}: painted shape {bb:?} overflowed cell {cell:?}");
                }
            }
        }
    }
}

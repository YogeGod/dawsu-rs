//! The Objects overview's sibling-difficulty ribbon (MAP.md W5-1, Tauri `lib/diffRibbon.js` and
//! `OverviewDiagnostics.svelte`): "Diffs (N)" beside the overview strip shows, for up to four
//! other difficulties of the mapset, how many of their objects have a hit of this one within 5 ms.

use dawsu_application::preview_diff::{DiffRibbonRow, PreviewDiffCache, PreviewDiffStatus};
use dawsu_application::{Application, view::SceneSnapshot};
use eframe::egui::{self, RichText};
use std::path::PathBuf;

/// `RIBBON_HEIGHT_PX` and `MAX_RIBBON_ROWS`.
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

/// `ribbonRowAtY`: the row under `y`, if any (a row's bottom edge counts). Tauri's ribbon does not
/// use it either; it is kept with its recorded cases for when the rows are drawn as strips.
#[cfg(test)]
fn row_at(y: f32, count: usize, total_height: f32) -> Option<usize> {
    row_rects(count, total_height).iter().position(|&(top, height)| y >= top && y <= top + height)
}

/// `ribbonRowSummary`.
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

/// What the ribbon holds between frames: whether it is open, its rows, and what they were worked
/// out from (Tauri asks again when the map's preview key changes).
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

/// Draws "Diffs (N)" in the overview row's header cell (`cell`) and, while open, the rows above it.
/// The issue the bar's Fix mends: the one under the playhead when it can be fixed, else the first
/// that can. `true` when it is away from the playhead, so Fix moves the playhead there first.
pub fn fix_target(points: &[crate::problems::Point], now: f64) -> Option<(&crate::problems::Point, bool)> {
    let under = points.iter().find(|p| p.fixable && (p.time - now).abs() < 1.0);
    under.map(|p| (p, false)).or_else(|| points.iter().find(|p| p.fixable).map(|p| (p, true)))
}

pub fn show(ui: &mut egui::Ui, app: &mut Application, scene: Option<&SceneSnapshot>, ribbon: &mut Ribbon, cell: egui::Rect, sound_first: bool) {
    let Some(scene) = scene else {
        *ribbon = Ribbon { cache: std::mem::take(&mut ribbon.cache), ..Ribbon::default() };
        return;
    };
    // A new difficulty closes the ribbon, as Tauri's does.
    if ribbon.made_for.as_ref().is_some_and(|(path, _)| *path != scene.path) {
        ribbon.open = false;
        ribbon.rows.clear();
        ribbon.made_for = None;
    }
    let siblings = siblings(scene);
    // The Objects overview bar (Tauri `OverviewDiagnostics`): every issue's count, Previous and Next,
    // a fix for the one under the playhead (or the first that has one), and Diffs.
    let empty: Vec<f64> =
        crate::coverage::normalize(&scene.coverage, &crate::coverage::moments(scene)).issues.iter().filter(|i| i.empty).map(|i| i.time).collect();
    let problems: Vec<crate::problems::Problem> = app
        .output_problems()
        .iter()
        .map(|p| crate::problems::Problem { target: p.target.to_string_lossy().into_owned(), time: p.time, message: p.message.clone() })
        .collect();
    let orphans: &[f64] = if sound_first { &[] } else { &scene.orphaned_hits };
    let diag = crate::problems::consolidate(&problems, orphans, &empty);
    let bar = egui::Rect::from_min_max(egui::pos2(cell.left() + 141.0, cell.top()), egui::pos2(cell.right() - 4.0, cell.bottom()));
    let mut toggle = false;
    ui.scope_builder(egui::UiBuilder::new().max_rect(bar).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        let total = diag.points.len();
        let (badge, colour) = match total {
            0 => ("All clear".to_string(), crate::theme::palette().play),
            1 => ("1 issue".to_string(), crate::theme::palette().warning),
            n => (format!("{n} issues"), crate::theme::palette().warning),
        };
        // Tauri's badge: the colour's text on a 14 % wash of it, fully rounded.
        let wash = egui::Color32::from_rgba_unmultiplied(colour.r(), colour.g(), colour.b(), 36);
        // Painted at a fixed 16 px: a Frame here stretches to the row's height and turns round.
        let galley = ui.painter().layout_no_wrap(badge.clone(), crate::theme::semibold(10.0), colour);
        let (pill, response) = ui.allocate_exact_size(egui::vec2(galley.size().x + 12.0, 16.0), egui::Sense::hover());
        ui.painter().rect_filled(pill, crate::theme::RADIUS_SMALL, wash);
        ui.painter().galley(pill.center() - galley.size() / 2.0, galley, colour);
        response.on_hover_text(format!("{} conflicts, {} orphaned, {} empty", diag.problem_count, diag.orphaned_count, diag.empty_count));
        ui.add_space(2.0);
        if total > 0 {
            let now = app.position_ms();
            if ui.small_button("◀").on_hover_text("Previous issue").clicked()
                && let Some(p) = crate::problems::step(&diag.points, now, false)
            {
                app.seek(p.time);
            }
            if ui.small_button("▶").on_hover_text("Next issue").clicked()
                && let Some(p) = crate::problems::step(&diag.points, now, true)
            {
                app.seek(p.time);
            }
            if let Some((target, seek)) = fix_target(&diag.points, now) {
                let (label, tip) = if target.kind == "empty" {
                    ("Fix", "Add a default hitnormal to this empty object")
                } else {
                    ("Fix", "Snap the orphaned hit to the nearest object within 50 ms, or remove it if none (Undoable)")
                };
                let place = if seek { " (moves the playhead there first)" } else { "" };
                if ui
                    .add_enabled(!app.is_busy(), egui::Button::new(RichText::new(label).small()))
                    .on_hover_text(format!("{tip} · {}{place}", crate::problems::signed_clock(target.time)))
                    .clicked()
                {
                    // An issue away from the playhead may be off screen: go there so the fix is seen.
                    if seek {
                        app.seek(target.time);
                    }
                    app.auto_fix_problem(target.time);
                }
            }
        }
        let p = crate::theme::palette();
        let diffs = egui::Button::new(RichText::new(format!("Diffs ({})", siblings.len())).size(10.0).color(p.text))
            .fill(if ribbon.open { p.selected } else { p.panel })
            .stroke(egui::Stroke::new(1.0, p.border))
            .corner_radius(crate::theme::RADIUS_SMALL)
            .min_size(egui::vec2(0.0, 18.0));
        if !siblings.is_empty() && ui.add(diffs).on_hover_text("Preview coverage across up to 4 sibling difficulties").clicked() {
            toggle = true;
        }
    });
    if toggle {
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
                ui.label(RichText::new("Sibling difficulty coverage").weak().small());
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
        for x in c["at"].as_array().unwrap() {
            let got = row_at(x[2].as_f64().unwrap() as f32, x[0].as_u64().unwrap() as usize, x[1].as_f64().unwrap() as f32);
            let want = x[3].as_i64().unwrap();
            assert_eq!(got.map_or(-1, |i| i as i64), want, "{x}");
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
}

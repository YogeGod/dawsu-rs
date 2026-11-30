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
pub fn show(ui: &mut egui::Ui, app: &Application, scene: Option<&SceneSnapshot>, ribbon: &mut Ribbon, cell: egui::Rect) {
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
    if siblings.is_empty() {
        return;
    }
    let button = egui::Rect::from_min_size(egui::pos2(cell.left() + 72.0, cell.center().y - 10.0), egui::vec2(cell.width() - 80.0, 20.0));
    let clicked = ui
        .put(button, egui::Button::selectable(ribbon.open, RichText::new(format!("Diffs ({})", siblings.len())).small()))
        .on_hover_text("Preview coverage across up to 4 sibling difficulties")
        .clicked();
    if clicked {
        ribbon.open = !ribbon.open;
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
    egui::Area::new(ui.scope_id().with("diff-ribbon")).order(egui::Order::Foreground).pivot(egui::Align2::LEFT_BOTTOM).fixed_pos(egui::pos2(cell.left(), cell.top() - 4.0)).show(ui.ctx(), |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.label(RichText::new("Sibling difficulty coverage").weak().small());
            for (row, (_, height)) in ribbon.rows.iter().zip(&rects) {
                let text = summary(row);
                ui.horizontal(|ui| {
                    ui.set_min_height(*height);
                    ui.label(RichText::new(&row.version).strong());
                    ui.label(RichText::new(&text).weak());
                }).response.on_hover_text(text);
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_application::preview_diff::RibbonBucket;
    use serde_json::Value;

    #[test]
    fn the_ribbon_helpers_equal_the_recorded_js() {
        let c: Value = serde_json::from_str(include_str!("cases/diff-ribbon.json")).unwrap();
        assert_eq!(c["height"].as_f64().unwrap() as f32, RIBBON_HEIGHT);
        assert_eq!(c["max"].as_u64().unwrap() as usize, MAX_ROWS);
        for x in c["rects"].as_array().unwrap() {
            let got: Vec<(f64, f64)> = row_rects(x[0].as_u64().unwrap() as usize, x[1].as_f64().unwrap() as f32).iter().map(|&(y, h)| (f64::from(y), f64::from(h))).collect();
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
            let buckets = x[2].as_array().unwrap().iter().map(|b| RibbonBucket { matched: b[0].as_u64().unwrap() as u16, unmatched: b[1].as_u64().unwrap() as u16, silent: 0 }).collect();
            let row = DiffRibbonRow { path: PathBuf::new(), version: x[0].as_str().unwrap().into(), status, buckets };
            assert_eq!(summary(&row), x[3].as_str().unwrap());
        }
    }
}

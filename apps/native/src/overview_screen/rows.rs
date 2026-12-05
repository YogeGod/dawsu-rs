//! The Overview screen's row pictures (P3-02 S2, moved from the old panel in P3-02b SCR-1a; regions
//! in R-OVX-REGIONS): one row per difficulty, drawn as a region with the difficulty's lanes in
//! miniature (thin lane guides, one volume-colored mark per hit per lane), as the editor's Objects
//! overview strip lays them out (`timeline::overview_dots`: first-sounding order, at most 10
//! rows). The rows come from `Application::mapset_overview` (built off-thread).
//!
//! Each row is one baked texture (`egui::TextureHandle`), uploaded again only when its key changes
//! (plan § 8.1 M2, M7), so a frame draws one textured quad per row.

use dawsu_application::Application;
use dawsu_application::mapset_overview::{DiffSummary, MapsetOverview, OverviewHit, RowStatus, Tier};
use eframe::egui::{self, Color32, ColorImage, Rect, TextureHandle, TextureId, TextureOptions};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Largest texture width in columns (P3-02b § 8.2 M7): 8x zoom still shows about 512 columns.
pub(crate) const TEX_W: usize = 4096;
/// Difficulty row texture height: one texel per point of the region's inside.
pub(crate) const ROW_TEX_H: usize = 40;
/// The most lane rows a region shows (as the editor's `overview_dots`).
pub(crate) const MAX_LANE_ROWS: usize = 10;
/// Texels above the first and below the last lane row.
const LANE_PAD: usize = 4;
/// A mark reaches this many columns either side of its centre: 7 columns, about 3 px at 1x.
const MARK_REACH: isize = 3;
/// The faint lane guide lines.
pub(crate) const GUIDE: Color32 = Color32::from_rgba_unmultiplied_const(0xff, 0xff, 0xff, 26);
/// Repaint while the summary job runs (M4).
const JOB_REPAINT: Duration = Duration::from_millis(100);
/// Repaint after an edit, just past the application's 300 ms open-row debounce (M4).
const EDIT_REPAINT: Duration = Duration::from_millis(320);
/// The ruler's kiai bands and the header legend's kiai swatch (P3-02b § 8.3 m3).
pub(crate) const KIAI: Color32 = Color32::from_rgba_unmultiplied_const(0xff, 0xaa, 0x28, 48);

/// The texture width this context can hold: `min(TEX_W, max_texture_side)`.
pub(crate) fn tex_w(ctx: &egui::Context) -> usize {
    ctx.input(|i| i.max_texture_side).clamp(1, TEX_W)
}

/// A difficulty texture's key (M2): path, row revision, duration bits, texture width.
type RowKey = (PathBuf, u64, u64, usize);

/// The screen's textures: one per difficulty row.
#[derive(Default)]
pub(crate) struct Textures {
    folder: PathBuf,
    rows: HashMap<PathBuf, (RowKey, TextureHandle)>,
    /// How many textures were uploaded (`load_texture` or `set`), for the smoke tests.
    pub(crate) uploads: usize,
}

impl Textures {
    /// The row's texture, uploaded again only when its key changed.
    pub(crate) fn sync_row(&mut self, ctx: &egui::Context, row: &DiffSummary, duration_ms: f64) -> TextureId {
        let width = tex_w(ctx);
        let key: RowKey = (row.path.clone(), row.revision, duration_ms.to_bits(), width);
        let entry = self.rows.get_mut(&row.path);
        match entry {
            Some((old, handle)) if *old == key => handle.id(),
            Some((old, handle)) => {
                handle.set(rasterize_row(&row.hits, duration_ms, width), TextureOptions::LINEAR);
                *old = key;
                self.uploads += 1;
                handle.id()
            }
            None => {
                let handle = ctx.load_texture("mapset-overview-row", rasterize_row(&row.hits, duration_ms, width), TextureOptions::LINEAR);
                let id = handle.id();
                self.rows.insert(row.path.clone(), (key, handle));
                self.uploads += 1;
                id
            }
        }
    }

    /// Every texture id the screen draws with.
    #[cfg(test)]
    pub(crate) fn ids(&self) -> Vec<TextureId> {
        self.rows.values().map(|(_, h)| h.id()).collect()
    }
}

/// The row pictures' state, kept in egui's memory.
#[derive(Default)]
pub(crate) struct State {
    pub(crate) textures: Textures,
    /// The overview revision and history version the row duration was taken at.
    seen: Option<(u64, Option<u64>)>,
    duration_ms: f64,
    /// The history version a repaint was last asked for.
    repaint_version: Option<u64>,
    /// Repaint until this instant (egui forgets a delayed repaint after any other frame).
    repaint_until: Option<std::time::Instant>,
}

impl State {
    /// Drops every texture when another mapset shows, and the textures of rows that left this one.
    pub(crate) fn prune(&mut self, ov: &MapsetOverview) {
        if self.textures.folder != ov.folder {
            let uploads = self.textures.uploads;
            self.textures = Textures { folder: ov.folder.clone(), uploads, ..Default::default() };
        }
        self.textures.rows.retain(|path, _| ov.rows.iter().any(|r| &r.path == path));
    }

    /// The duration the rows are baked against. It moves with the overview revision, so an edit
    /// that also moves the song end re-bakes each row once, after the open row's debounce. Without
    /// a pending edit (the song finished decoding) it follows the app at once.
    pub(crate) fn duration(&mut self, app: &Application, revision: u64) -> f64 {
        let version = app.document().map(|d| d.composer.history.version());
        let now = app.duration_ms();
        match self.seen {
            Some((r, v)) if r == revision => {
                if v == version {
                    self.duration_ms = now;
                }
            }
            _ => {
                self.seen = Some((revision, version));
                self.duration_ms = now;
            }
        }
        self.duration_ms
    }

    /// Repaints while the summary job runs and once after an edit's debounce (M4), so nothing
    /// waits for the mouse to move.
    pub(crate) fn schedule_repaints(&mut self, ctx: &egui::Context, app: &Application) {
        if app.mapset_overview_in_flight() {
            ctx.request_repaint_after(JOB_REPAINT);
        }
        let version = app.document().map(|d| d.composer.history.version());
        if version != self.repaint_version {
            self.repaint_version = version;
            self.repaint_until = Some(std::time::Instant::now() + EDIT_REPAINT);
        }
        if let Some(until) = self.repaint_until {
            match until.checked_duration_since(std::time::Instant::now()) {
                Some(left) => ctx.request_repaint_after(left),
                None => {
                    self.repaint_until = None;
                    ctx.request_repaint();
                }
            }
        }
    }

}

#[derive(Clone, Default)]
struct Shared(Arc<Mutex<State>>);

/// The row pictures' state (one per egui context).
pub(crate) fn state(ctx: &egui::Context) -> Arc<Mutex<State>> {
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Shared>(egui::Id::unique("mapset-overview-state")).0.clone())
}

/// One textured quad over `area` (the row's lanes), showing the `uv` part of the song (the zoom).
pub(crate) fn paint_texture(painter: &egui::Painter, area: Rect, id: TextureId, uv: Rect) {
    if area.width() > 0.0 && area.height() > 0.0 {
        painter.image(id, area, uv, Color32::WHITE);
    }
}

pub(crate) fn status_note(status: &RowStatus) -> String {
    match status {
        RowStatus::Ready => String::new(),
        RowStatus::UnsupportedMode { mode } => {
            let name = match mode {
                1 => "osu!taiko",
                2 => "osu!catch",
                3 => "osu!mania",
                _ => "This",
            };
            format!("{name} difficulty: not shown")
        }
        RowStatus::Unreadable { .. } => "Could not read this difficulty".to_string(),
    }
}

/// Badge fill and text color per star-rating tier (osu! difficulty colors; dark ink up to Insane,
/// white on Expert, Expert+ and Unrated).
pub(crate) fn tier_colors(tier: Tier) -> (Color32, Color32) {
    let ink = Color32::from_rgb(0x09, 0x09, 0x0b);
    match tier {
        Tier::Easy => (Color32::from_rgb(0x4f, 0xc0, 0xff), ink),
        Tier::Normal => (Color32::from_rgb(0x4f, 0xfd, 0x70), ink),
        Tier::Hard => (Color32::from_rgb(0xf6, 0xc1, 0x5c), ink),
        Tier::Insane => (Color32::from_rgb(0xe8, 0x4d, 0x74), ink),
        // White ink: dark ink on this purple is about 3.7:1, under AA for 11 px text.
        Tier::Expert => (Color32::from_rgb(0x79, 0x43, 0xf2), Color32::WHITE),
        Tier::ExpertPlus => (Color32::from_rgb(0x1a, 0x1a, 0x1a), Color32::WHITE),
        Tier::Unrated => (Color32::from_rgb(0x52, 0x52, 0x5b), Color32::WHITE),
    }
}

/// The texture column of `ms` over `duration_ms` in a `width`-column texture.
pub(crate) fn column_of(ms: f64, duration_ms: f64, width: usize) -> usize {
    ((ms / duration_ms).clamp(0.0, 1.0) * width as f64).floor().min((width - 1) as f64) as usize
}

/// The lane row (from 0) and the row count a lane slot draws on, of `lanes` lanes: the editor's
/// `overview_dots` spread, at most `MAX_LANE_ROWS` rows.
pub(crate) fn lane_row(slot: usize, lanes: usize) -> (usize, usize) {
    let count = lanes.min(MAX_LANE_ROWS);
    let row = if count > 1 { slot.min(lanes - 1) * (count - 1) / (lanes - 1).max(1) } else { 0 };
    (row, count)
}

/// The distinct lane rows a hit draws on, of `lanes` lanes.
pub(crate) fn mark_rows(hit: &OverviewHit, lanes: usize) -> Vec<usize> {
    let mut rows: Vec<usize> = hit.lanes().map(|slot| lane_row(slot, lanes).0).collect();
    rows.dedup();
    rows
}

/// A lane row's centre, from the top of the `height`-tall inside of a region, of `count` rows.
pub(crate) fn lane_y(row: usize, count: usize, height: f32) -> f32 {
    let pad = LANE_PAD as f32 * height / ROW_TEX_H as f32;
    if count > 1 { pad + row as f32 * (height - 2.0 * pad) / (count - 1) as f32 } else { height / 2.0 }
}

/// A mark's half-height in texels on a lane of `count` rows: half the lane spacing, 1 to 4.
fn mark_half(count: usize) -> usize {
    let spacing = (ROW_TEX_H - 2 * LANE_PAD) as f32 / count.saturating_sub(1).max(1) as f32;
    ((spacing / 2.0).floor() as usize).clamp(1, 4)
}

/// The marks a row texture draws: `(column, lane row, row count, volume)`, quiet first, one per
/// lane row and column (the loudest wins). Hits outside the song are not drawn (as `overview_dots`).
pub(crate) fn lane_marks(hits: &[OverviewHit], duration_ms: f64, width: usize) -> Vec<(usize, usize, usize, u8)> {
    if duration_ms <= 0.0 || !duration_ms.is_finite() || width == 0 {
        return Vec::new();
    }
    let lanes = dawsu_application::mapset_overview::lane_count(hits);
    let mut order: Vec<&OverviewHit> = hits.iter().filter(|h| h.0 >= 0.0 && h.0 <= duration_ms).collect();
    order.sort_by_key(|h| std::cmp::Reverse(h.1));
    let mut seen = std::collections::HashSet::new();
    let mut marks = Vec::new();
    for hit in order {
        let col = column_of(hit.0, duration_ms, width);
        for row in mark_rows(hit, lanes) {
            if seen.insert((col, row)) {
                marks.push((col, row, lanes.min(MAX_LANE_ROWS), hit.1));
            }
        }
    }
    marks.reverse();
    marks
}

/// A difficulty row's texture (R-OVX-REGIONS): the lanes in miniature, a faint guide line per lane
/// row and a 7-column diamond per hit per lane in its volume color (OD3). Where hits share a lane
/// row and column the loudest wins. A row without lanes stays empty.
pub(crate) fn rasterize_row(hits: &[OverviewHit], duration_ms: f64, width: usize) -> ColorImage {
    let mut image = ColorImage::filled([width, ROW_TEX_H], Color32::TRANSPARENT);
    let marks = lane_marks(hits, duration_ms, width);
    let count = dawsu_application::mapset_overview::lane_count(hits).min(MAX_LANE_ROWS);
    if count == 0 {
        return image;
    }
    let ys: Vec<usize> = (0..count).map(|row| lane_y(row, count, ROW_TEX_H as f32).floor() as usize).collect();
    for &y in &ys {
        for x in 0..width {
            image[(x, y)] = GUIDE;
        }
    }
    let half = mark_half(count) as isize;
    for (col, row, _, volume) in marks {
        let color = crate::timeline::overview_colour(i32::from(volume));
        let cy = ys[row] as isize;
        for dx in -MARK_REACH..=MARK_REACH {
            let x = col as isize + dx;
            if !(0..width as isize).contains(&x) {
                continue;
            }
            let h = half * (MARK_REACH + 1 - dx.abs()) / (MARK_REACH + 1);
            for y in (cy - h)..=(cy + h) {
                if (0..ROW_TEX_H as isize).contains(&y) {
                    image[(x as usize, y as usize)] = color;
                }
            }
        }
    }
    image
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_application::mapset_overview::RowSource;

    /// The width these tests were written at (P3-02); the screen uses `tex_w`.
    const TEX_W: usize = 2048;

    fn hit(ms: f64, volume: u8, mask: u64) -> OverviewHit {
        OverviewHit(ms, volume, mask)
    }

    /// The painted (not guide, not empty) texels of column `x`, top to bottom.
    fn marks_in(image: &ColorImage, x: usize) -> Vec<(usize, Color32)> {
        (0..ROW_TEX_H).map(|y| (y, image[(x, y)])).filter(|(_, c)| *c != Color32::TRANSPARENT && *c != GUIDE).collect()
    }

    #[test]
    fn hits_on_three_lanes_draw_on_three_lane_rows() {
        let duration = 10_000.0;
        // Lanes 0, 1 and 2, one hit each; a fourth hit sounds lanes 0 and 2 together.
        let hits = [hit(1000.0, 30, 0b001), hit(3000.0, 60, 0b010), hit(5000.0, 90, 0b100), hit(7000.0, 60, 0b101)];
        let image = rasterize_row(&hits, duration, TEX_W);
        assert_eq!(image.size, [TEX_W, ROW_TEX_H]);
        // Three guide lines, one per lane row, the full width.
        let guides: Vec<usize> = (0..ROW_TEX_H).filter(|&y| image[(TEX_W / 3, y)] == GUIDE).collect();
        assert_eq!(guides.len(), 3, "{guides:?}");
        let ys: Vec<usize> = (0..3).map(|row| lane_y(row, 3, ROW_TEX_H as f32).floor() as usize).collect();
        assert_eq!(guides, ys);
        // Each hit's diamond centres on its lane row, in its volume color.
        let centre = |ms: f64| column_of(ms, duration, TEX_W);
        let rows_at = |ms: f64| {
            let marks = marks_in(&image, centre(ms));
            ys.iter().enumerate().filter(|(_, y)| marks.iter().any(|(my, _)| my == *y)).map(|(row, _)| row).collect::<Vec<_>>()
        };
        assert_eq!(rows_at(1000.0), vec![0]);
        assert_eq!(rows_at(3000.0), vec![1]);
        assert_eq!(rows_at(5000.0), vec![2]);
        assert_eq!(rows_at(7000.0), vec![0, 2]);
        assert!(marks_in(&image, centre(5000.0)).iter().all(|(_, c)| *c == crate::timeline::overview_colour(90)));
        // A diamond: tallest in the centre column, shorter at the edges, nothing past 3 columns.
        let tall = |x: usize| marks_in(&image, x).len();
        let c = centre(3000.0);
        assert!(tall(c) > tall(c + 2) && tall(c + 2) > tall(c + 3) && tall(c + 3) > 0 && tall(c + 4) == 0, "{} {} {} {}", tall(c), tall(c + 2), tall(c + 3), tall(c + 4));
        // No lanes, no duration: an empty picture.
        assert!(rasterize_row(&[], duration, TEX_W).pixels.iter().all(|&c| c == Color32::TRANSPARENT));
        assert!(rasterize_row(&hits, 0.0, TEX_W).pixels.iter().all(|&c| c == Color32::TRANSPARENT || c == GUIDE));
    }

    /// The region's marks land where the editor's Objects overview strip puts its dots: the same
    /// lane order, the same 10-row cap.
    #[test]
    fn lane_marks_match_the_editor_overview_dots() {
        let duration = 20_000.0;
        // 14 lanes, so the 10-row cap spreads them; each lane first sounds at its own time.
        let hits: Vec<OverviewHit> = (0..14u64)
            .map(|lane| hit(500.0 + lane as f64 * 1000.0, 40 + lane as u8, 1 << lane))
            .chain([hit(15_000.0, 80, 0b11_0000_0000_0101)])
            .collect();
        let mut ours: Vec<(usize, usize, usize)> = lane_marks(&hits, duration, 300).into_iter().map(|(c, r, n, _)| (c, r, n)).collect();
        let moments: Vec<(f64, i32, Vec<usize>)> = hits.iter().map(|h| (h.0, i32::from(h.1), h.lanes().collect())).collect();
        let mut editor: Vec<(usize, usize, usize)> = crate::timeline::overview_dots(&moments, duration, 300).into_iter().map(|(c, r, n, _)| (c, r, n)).collect();
        ours.sort_unstable();
        editor.sort_unstable();
        assert_eq!(ours, editor);
        assert!(ours.iter().all(|m| m.2 == MAX_LANE_ROWS && m.1 < MAX_LANE_ROWS));
    }

    #[test]
    fn the_loudest_hit_wins_a_shared_lane_and_column() {
        let loud = crate::timeline::overview_colour(90);
        for hits in [[hit(5000.0, 90, 1), hit(5000.0, 20, 1)], [hit(5000.0, 20, 1), hit(5000.0, 90, 1)]] {
            let image = rasterize_row(&hits, 10_000.0, TEX_W);
            assert!(marks_in(&image, 1024).iter().all(|(_, c)| *c == loud));
        }
        // Overlapping diamonds one column apart: the loud one covers the shared columns on the lane.
        let image = rasterize_row(&[hit(5000.0, 90, 1), hit(5005.0, 20, 1)], 10_000.0, TEX_W);
        let y = lane_y(0, 1, ROW_TEX_H as f32).floor() as usize;
        assert_eq!(image[(1024, y)], loud);
        assert_eq!(image[(1025, y)], loud);
    }

    fn summary(revision: u64) -> DiffSummary {
        DiffSummary {
            path: PathBuf::from("Hard.osu"),
            version: "Hard".into(),
            creator: "m".into(),
            mode: 0,
            status: RowStatus::Ready,
            is_hs: false,
            hits: vec![hit(1000.0, 70, 1)],
            stamp: None,
            revision,
            source: RowSource::Disk,
            stale: false,
        }
    }

    #[test]
    fn duration_change_rerasterizes() {
        let ctx = egui::Context::default();
        let mut textures = Textures::default();
        let id = textures.sync_row(&ctx, &summary(1), 4000.0);
        assert_eq!(textures.uploads, 1);
        assert_eq!(textures.sync_row(&ctx, &summary(1), 4000.0), id);
        assert_eq!(textures.uploads, 1, "same key: no upload");
        assert_eq!(textures.sync_row(&ctx, &summary(1), 8000.0), id, "the handle is reused with set()");
        assert_eq!(textures.uploads, 2, "a new duration re-bakes the row");
        textures.sync_row(&ctx, &summary(2), 8000.0);
        assert_eq!(textures.uploads, 3, "a new revision re-bakes the row");
        assert_eq!(textures.ids(), vec![id]);
    }
}

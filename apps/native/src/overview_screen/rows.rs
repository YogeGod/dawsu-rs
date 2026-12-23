//! The Overview screen's row pictures (P3-02 S2, moved from the old panel in P3-02b SCR-1a; regions
//! in R-OVX-REGIONS): one row per difficulty, drawn as a region with the difficulty's lanes in
//! miniature, like small MIDI notes: one faint guide line per lane that has hits and one
//! volume-colored diamond per hit per lane. The lanes keep the editor's Objects overview strip order
//! (`timeline::overview_dots`: first-sounding order, at most 10 rows). The rows come from
//! `Application::mapset_overview` (built off-thread).
//!
//! Each row uses one pixel-snapped mesh. Reuse it while only the playhead moves. Changes to
//! the viewport, scale or row rebuild the visible geometry from the lane-sorted hit lists.

use super::view::{self, Mapping};
use crate::theme::Palette;
use dawsu_application::Application;
use dawsu_application::mapset_overview::{DiffSummary, MapsetOverview, OverviewHit, RowStatus, Tier};
use eframe::egui::{self, Color32, Mesh, Rect, pos2};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The most lane rows a region shows (as the editor's `overview_dots`).
pub(crate) const MAX_LANE_ROWS: usize = 10;
/// The faint lane guide lines' opacity over the palette's text color.
const GUIDE_ALPHA: u8 = 26;
/// The region fill's opacity over the tier color.
pub(crate) const REGION_ALPHA: f32 = 0.3;
/// Expert+ (fill 0x1a1a1a) vanishes on the dark canvas: its region gets a violet rim instead.
pub(crate) const EXPERT_PLUS_RIM: Color32 = Color32::from_rgb(0x8b, 0x57, 0xf8);
/// Expert+ region fill: the violet rim at this opacity over the canvas, so it stays just lighter
/// than the canvas on every color scheme (#1d182b on Obsidian).
const EXPERT_PLUS_ALPHA: f32 = 0.12;
/// The Master region's fill opacity: a deeper, darker gold than the Hard tier's region.
const MASTER_ALPHA: f32 = 0.15;
/// How far the top bar color under the Master fill is shaded toward black first, so the Master
/// gold stays darker than the Hard tier's on schemes with a light top bar.
const MASTER_SHADE: f32 = 0.5;
/// The Master region's rim width; tier regions get a 1 px rim.
pub(crate) const MASTER_RIM_W: f32 = 2.0;
/// The least contrast every volume mark color keeps on a region fill (WCAG 1.4.11).
pub(crate) const MARK_CONTRAST: f64 = 3.0;

/// Repaint while the summary job runs (M4).
const JOB_REPAINT: Duration = Duration::from_millis(100);
/// Repaint after an edit, just past the application's 300 ms open-row debounce (M4).
const EDIT_REPAINT: Duration = Duration::from_millis(320);
/// The ruler's kiai bands and the header legend's kiai swatch (P3-02b § 8.3 m3).
pub(crate) const KIAI: Color32 = Color32::from_rgba_unmultiplied_const(0xff, 0xaa, 0x28, 48);

/// One row's marks by lane: the lane rows that have hits (top to bottom), and for each the
/// time-sorted `(time, volume)` of the hits on it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct RowMarks {
    /// The editor lane row (`lane_row`) each shown lane stands for, ascending.
    pub(crate) rows: Vec<usize>,
    /// Per shown lane, its hits sorted by time (finite times only).
    pub(crate) lanes: Vec<Vec<(f64, u8)>>,
}

/// Groups a row's hits by the lane rows they sound on. Only lane rows with hits are shown, spread
/// over the whole region; a hit on two lanes of one row counts once there.
pub(crate) fn row_marks(hits: &[OverviewHit]) -> RowMarks {
    let lanes = dawsu_application::mapset_overview::lane_count(hits);
    let mut used = [false; MAX_LANE_ROWS];
    let hit_rows: Vec<Vec<usize>> = hits.iter().map(|h| if h.0.is_finite() { mark_rows(h, lanes) } else { Vec::new() }).collect();
    hit_rows.iter().flatten().for_each(|&r| used[r] = true);
    let rows: Vec<usize> = (0..MAX_LANE_ROWS).filter(|&r| used[r]).collect();
    let mut shown = [usize::MAX; MAX_LANE_ROWS];
    rows.iter().enumerate().for_each(|(i, &r)| shown[r] = i);
    let mut by_lane = vec![Vec::new(); rows.len()];
    for (hit, rows_of) in hits.iter().zip(&hit_rows) {
        for &r in rows_of {
            by_lane[shown[r]].push((hit.0, hit.1));
        }
    }
    for lane in &mut by_lane {
        lane.sort_by(|a: &(f64, u8), b| a.0.total_cmp(&b.0));
    }
    RowMarks { rows, lanes: by_lane }
}

/// Guides and volume diamonds centred on the hit time, quiet first. The loudest
/// hit wins where several fall on one lane in the same physical pixel column.
pub(crate) fn row_mesh(marks: &RowMarks, inside: Rect, m: &Mapping, pixels_per_point: f32, zoom: f32, guide: Color32) -> (Mesh, usize) {
    let mut mesh = Mesh::default();
    let n = marks.lanes.len();
    if n == 0 || !m.valid() || inside.height() <= 0.0 || inside.width() <= 0.0 {
        return (mesh, 0);
    }
    let ppp = if pixels_per_point.is_finite() && pixels_per_point > 0.0 { pixels_per_point } else { 1.0 };
    let px = |v: f32| v * ppp;
    let pt = |v: f32| v / ppp;
    let lane_h = inside.height() / n as f32;
    let centre = |lane: usize| inside.top() + (lane as f32 + 0.5) * lane_h;
    // Guides: the region's span inside the lane area, one physical pixel tall.
    let left = px(m.x_of(0.0).max(inside.left())).round();
    let right = px(m.x_of(m.duration).min(inside.right())).round();
    if right > left {
        for lane in 0..n {
            let y = px(centre(lane)).floor();
            mesh.add_colored_rect(Rect::from_min_max(pos2(pt(left), pt(y)), pos2(pt(right), pt(y + 1.0))), guide);
        }
    }
    let zoom = if zoom.is_finite() { zoom } else { 1.0 };
    let radius = (2.0 + (zoom - 1.0) * 0.4).clamp(2., 4.);
    let rx = px(radius).round().max(1.);
    let ry = rx.min((px(lane_h) * 0.5).floor().max(1.));
    let (start, end) = m.window();
    let reach = f64::from(pt(rx)) * m.ms_per_px();
    let mut bars: Vec<(u8, usize, f32)> = Vec::new();
    for (lane, hits) in marks.lanes.iter().enumerate() {
        let mut last: Option<(f32, u8)> = None;
        for &(ms, volume) in view::visible(hits, start - reach, end + reach) {
            let col = px(m.x_of(ms)).round();
            match &mut last {
                Some((c, loud)) if *c == col => *loud = (*loud).max(volume),
                _ => {
                    if let Some((c, loud)) = last {
                        bars.push((loud, lane, c));
                    }
                    last = Some((col, volume));
                }
            }
        }
        if let Some((c, loud)) = last {
            bars.push((loud, lane, c));
        }
    }
    bars.sort_by_key(|b| b.0);
    mesh.reserve_vertices(4 * bars.len());
    mesh.reserve_triangles(2 * bars.len());
    for &(volume, lane, col) in &bars {
        let y = px(centre(lane)).round();
        let base = mesh.vertices.len() as u32;
        let color = crate::timeline::overview_colour(i32::from(volume));
        for (x, y) in [(col, y - ry), (col + rx, y), (col, y + ry), (col - rx, y)] {
            mesh.colored_vertex(pos2(pt(x), pt(y)), color);
        }
        mesh.add_triangle(base, base + 1, base + 2);
        mesh.add_triangle(base, base + 2, base + 3);
    }
    (mesh, bars.len())
}

/// Geometry changes with the row, the visible window, physical scale, and palette.
/// The playhead, selection and overlays are painted separately.
#[derive(PartialEq)]
struct MeshKey {
    revision: u64,
    hits: usize,
    inside: Rect,
    mapping: Mapping,
    ppp: f32,
    zoom: f32,
    guide: Color32,
}

struct CachedMesh {
    key: MeshKey,
    mesh: Arc<Mesh>,
    drawn: usize,
}

// Keep at most one mesh per difficulty, bounded across the whole mapset.
const MESH_BUDGET: usize = 16 * 1024 * 1024;

/// The row pictures' state, kept in egui's memory.
#[derive(Default)]
pub(crate) struct State {
    folder: PathBuf,
    meshes: HashMap<PathBuf, CachedMesh>,
    mesh_bytes: usize,
    /// Per row: key `(revision, hit count)` and its lane-sorted marks.
    marks: HashMap<PathBuf, ((u64, usize), RowMarks)>,
    /// How many times a row's marks were built, for the smoke tests.
    pub(crate) builds: usize,
    /// The integrity marker times per row (P3-03 S6), keyed on its `integrity_rev`.
    pub(crate) markers: super::integrity::MarkerCache,
    /// The overview revision and history version the row duration was taken at.
    seen: Option<(u64, Option<u64>)>,
    duration_ms: f64,
    /// The history version a repaint was last asked for.
    repaint_version: Option<u64>,
    /// Repaint until this instant (egui forgets a delayed repaint after any other frame).
    repaint_until: Option<std::time::Instant>,
}

impl State {
    pub(crate) fn mesh(&mut self, row: &DiffSummary, inside: Rect, m: &Mapping, ppp: f32, zoom: f32, guide: Color32) -> (Arc<Mesh>, usize) {
        let key = MeshKey { revision: row.revision, hits: row.hits.len(), inside, mapping: *m, ppp, zoom, guide };
        if let Some(cached) = self.meshes.get(&row.path)
            && cached.key == key
        {
            return (cached.mesh.clone(), cached.drawn);
        }
        if let Some(old) = self.meshes.remove(&row.path) {
            self.mesh_bytes -= old.mesh.bytes_used();
        }
        let (mesh, drawn) = row_mesh(self.marks(row), inside, m, ppp, zoom, guide);
        let mesh = Arc::new(mesh);
        if self.mesh_bytes + mesh.bytes_used() <= MESH_BUDGET {
            self.mesh_bytes += mesh.bytes_used();
            self.meshes.insert(row.path.clone(), CachedMesh { key, mesh: mesh.clone(), drawn });
        }
        (mesh, drawn)
    }

    /// Drops every row's marks when another mapset shows, and the marks of rows that left this one.
    pub(crate) fn prune(&mut self, ov: &MapsetOverview) {
        if self.folder != ov.folder {
            self.folder = ov.folder.clone();
            self.marks.clear();
            self.markers.clear();
        }
        self.marks.retain(|path, _| ov.rows.iter().any(|r| &r.path == path));
        self.meshes.retain(|path, _| self.marks.contains_key(path));
        self.mesh_bytes = self.meshes.values().map(|cached| cached.mesh.bytes_used()).sum();
        self.markers.retain(|path| ov.rows.iter().any(|r| r.path == path));
    }

    /// The row's lane-sorted marks, built again only when its revision (or hit count) changes.
    pub(crate) fn marks(&mut self, row: &DiffSummary) -> &RowMarks {
        let key = (row.revision, row.hits.len());
        let entry = self.marks.entry(row.path.clone()).or_insert_with(|| ((u64::MAX, usize::MAX), RowMarks::default()));
        if entry.0 != key {
            *entry = (key, row_marks(&row.hits));
            self.builds += 1;
        }
        &entry.1
    }

    /// The duration the rows are drawn against. It moves with the overview revision, so an edit
    /// that also moves the song end moves the rows once, after the open row's debounce. Without a
    /// pending edit (the song finished decoding) it follows the app at once.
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

/// A difficulty region's opaque fill and 1 px rim on the canvas: the tier color at `REGION_ALPHA`
/// with a rim in the tier color; Expert+ gets a violet rim and a fill just lighter than the canvas.
/// The fill stays dark enough for every volume mark to keep `MARK_CONTRAST` on it (`region_fill`).
pub(crate) fn region_colors(tier: Tier, p: &Palette) -> (Color32, Color32) {
    match tier {
        Tier::ExpertPlus => (region_fill(EXPERT_PLUS_RIM, EXPERT_PLUS_ALPHA, p.canvas), EXPERT_PLUS_RIM),
        tier => {
            let color = tier_colors(tier).0;
            (region_fill(color, REGION_ALPHA, p.canvas), color)
        }
    }
}

/// The Master region's opaque fill and rim on the top bar (`p.ruler`): the warning gold at
/// `MASTER_ALPHA` over the top bar shaded by `MASTER_SHADE`, a deeper gold that reads darker than
/// the Hard tier's region; drawn with a `MASTER_RIM_W` rim in the warning gold.
pub(crate) fn master_region_colors(p: &Palette) -> (Color32, Color32) {
    (region_fill(p.warning, MASTER_ALPHA, p.ruler.lerp_to_gamma(Color32::BLACK, MASTER_SHADE)), p.warning)
}

/// The faint lane guide line: the palette's text color at low opacity, so it shows on every scheme.
pub(crate) fn guide_color(p: &Palette) -> Color32 {
    Color32::from_rgba_unmultiplied(p.text.r(), p.text.g(), p.text.b(), GUIDE_ALPHA)
}

/// The three volume mark colors (`timeline::overview_colour`, one per legend band).
pub(crate) fn mark_colors() -> [Color32; 3] {
    super::LEGEND.map(|(volume, _)| crate::timeline::overview_colour(volume))
}

/// `color` at `alpha` over `under`, as one opaque color. The opacity is lowered (in steps of 0.01)
/// until every volume mark keeps `MARK_CONTRAST` on the result, so a lighter color scheme keeps
/// readable marks; on the default scheme the look is the plain `alpha` blend.
pub(crate) fn region_fill(color: Color32, alpha: f32, under: Color32) -> Color32 {
    let marks = mark_colors();
    let steps = (alpha.clamp(0.0, 1.0) * 100.0).round() as u32;
    (0..=steps)
        .rev()
        .map(|step| under.lerp_to_gamma(color, step as f32 / 100.0))
        .find(|fill| marks.iter().all(|&mark| contrast(mark, *fill) >= MARK_CONTRAST))
        .unwrap_or(under)
}

/// WCAG relative luminance of an opaque color.
pub(crate) fn luminance(c: Color32) -> f64 {
    let lin = |v: u8| {
        let s = f64::from(v) / 255.0;
        if s <= 0.039_28 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
}

/// WCAG contrast ratio of two opaque colors.
pub(crate) fn contrast(a: Color32, b: Color32) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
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

#[cfg(test)]
mod tests {
    use super::view::View;
    use super::*;
    use dawsu_application::mapset_overview::RowSource;

    fn hit(ms: f64, volume: u8, mask: u64) -> OverviewHit {
        OverviewHit(ms, volume, mask)
    }

    /// The mesh's rects (4 vertices each) and their color.
    fn rects(mesh: &Mesh) -> Vec<(Rect, Color32)> {
        mesh.vertices.chunks(4).map(|v| (Rect::from_points(&v.iter().map(|v| v.pos).collect::<Vec<_>>()), v[0].color)).collect()
    }

    /// The guide color the mesh tests pass (Obsidian's text at the guide opacity).
    const GUIDE: Color32 = Color32::from_rgba_unmultiplied_const(0xf5, 0xf5, 0xf7, GUIDE_ALPHA);

    fn bars(mesh: &Mesh) -> Vec<(Rect, Color32)> {
        rects(mesh).into_iter().filter(|(_, c)| *c != GUIDE).collect()
    }

    const INSIDE: Rect = Rect { min: egui::Pos2 { x: 100.0, y: 50.0 }, max: egui::Pos2 { x: 1100.0, y: 90.0 } };

    fn mapping(zoom: f32, duration: f64) -> Mapping {
        let mut view = View::default();
        view.set_zoom(zoom);
        view.mapping(INSIDE.left(), INSIDE.width(), duration)
    }

    #[test]
    fn hits_on_three_lanes_draw_on_three_lane_rows() {
        let duration = 10_000.0;
        // Lanes 0, 1 and 2, one hit each; a fourth hit sounds lanes 0 and 2 together.
        let hits = [hit(1000.0, 30, 0b001), hit(3000.0, 60, 0b010), hit(5000.0, 90, 0b100), hit(7000.0, 60, 0b101)];
        let marks = row_marks(&hits);
        assert_eq!(marks.rows, vec![0, 1, 2]);
        let m = mapping(1.0, duration);
        let (mesh, drawn) = row_mesh(&marks, INSIDE, &m, 1.0, 1.0, GUIDE);
        assert_eq!(drawn, 5);
        let diamond = &mesh.vertices[12..16];
        assert_eq!(diamond[0].pos.x, diamond[2].pos.x, "diamond tips align at hit time");
        assert_eq!(diamond[1].pos.y, diamond[3].pos.y);
        // Three guide lines, one per lane, 1 px tall, across the whole region.
        let guides: Vec<Rect> = rects(&mesh).into_iter().filter(|(_, c)| *c == GUIDE).map(|(r, _)| r).collect();
        assert_eq!(guides.len(), 3);
        assert!(guides.iter().all(|g| g.height() == 1.0 && g.left() == INSIDE.left() && g.right() == INSIDE.right()));
        // Lanes spread evenly over the inside: each lane band is a third of it.
        let band = INSIDE.height() / 3.0;
        let lane_of = |r: &Rect| ((r.center().y - INSIDE.top()) / band).floor() as usize;
        let mut at: Vec<(f32, usize, Color32)> = bars(&mesh).iter().map(|(r, c)| (r.center().x, lane_of(r), *c)).collect();
        at.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let x = |ms: f64| m.x_of(ms).round();
        let colour = |v: i32| crate::timeline::overview_colour(v);
        assert_eq!(
            at,
            vec![(x(1000.0), 0, colour(30)), (x(3000.0), 1, colour(60)), (x(5000.0), 2, colour(90)), (x(7000.0), 0, colour(60)), (x(7000.0), 2, colour(60))]
        );
        // At 1x the tips span four points.
        assert!(bars(&mesh).iter().all(|(r, _)| r.width() == 4.0 && r.height() == 4.0));
        // No lanes, no duration: nothing.
        assert_eq!(row_mesh(&row_marks(&[]), INSIDE, &m, 1.0, 1.0, GUIDE).1, 0);
        assert!(row_mesh(&marks, INSIDE, &mapping(1.0, 0.0), 1.0, 1.0, GUIDE).0.is_empty());
    }

    /// Only lane rows with hits show, and each gets the full share of the region's height.
    #[test]
    fn only_lanes_with_hits_show_and_fill_the_region() {
        // 14 lanes on the 10-row spread, but only slots 0 and 13 sound: rows 0 and 9.
        let hits = [hit(1000.0, 80, 1), hit(2000.0, 80, 1 << 13)];
        let marks = row_marks(&hits);
        assert_eq!(marks.rows, vec![0, 9]);
        let (mesh, _) = row_mesh(&marks, INSIDE, &mapping(1.0, 10_000.0), 1.0, 1.0, GUIDE);
        let guides: Vec<f32> = rects(&mesh).into_iter().filter(|(_, c)| *c == GUIDE).map(|(r, _)| r.top()).collect();
        assert_eq!(guides, vec![(INSIDE.top() + 10.0).floor(), (INSIDE.top() + 30.0).floor()]);
    }

    /// The region's lane rows are the ones the editor's Objects overview strip puts its dots on:
    /// the same lane order, the same 10-row cap.
    #[test]
    fn lane_rows_match_the_editor_overview_dots() {
        let duration = 20_000.0;
        let columns = 300;
        // 14 lanes, so the 10-row cap spreads them; each lane first sounds at its own time.
        let hits: Vec<OverviewHit> =
            (0..14u64).map(|lane| hit(500.0 + lane as f64 * 1000.0, 40 + lane as u8, 1 << lane)).chain([hit(15_000.0, 80, 0b11_0000_0000_0101)]).collect();
        let marks = row_marks(&hits);
        let col = |ms: f64| ((ms / duration * columns as f64) as usize).min(columns - 1);
        let mut ours: Vec<(usize, usize)> =
            marks.lanes.iter().zip(&marks.rows).flat_map(|(lane, &row)| lane.iter().map(move |&(ms, _)| (col(ms), row))).collect();
        let moments: Vec<(f64, i32, Vec<usize>)> = hits.iter().map(|h| (h.0, i32::from(h.1), h.lanes().collect())).collect();
        let dots = crate::timeline::overview_dots(&moments, duration, columns);
        let mut editor: Vec<(usize, usize)> = dots.iter().map(|&(c, r, _, _)| (c, r)).collect();
        ours.sort_unstable();
        ours.dedup();
        editor.sort_unstable();
        assert_eq!(ours, editor);
        assert!(dots.iter().all(|d| d.2 == MAX_LANE_ROWS));
        assert_eq!(marks.rows.len(), MAX_LANE_ROWS);
    }

    #[test]
    fn the_loudest_hit_wins_a_shared_lane_and_pixel_column() {
        let loud = crate::timeline::overview_colour(90);
        let m = mapping(1.0, 10_000.0);
        for hits in [[hit(5000.0, 90, 1), hit(5001.0, 20, 1)], [hit(5000.0, 20, 1), hit(5001.0, 90, 1)]] {
            let (mesh, drawn) = row_mesh(&row_marks(&hits), INSIDE, &m, 1.0, 1.0, GUIDE);
            assert_eq!(drawn, 1, "one mark per lane and pixel column");
            assert_eq!(bars(&mesh)[0].1, loud);
        }
        // Overlapping bars at 8x, 1 px apart: the loud one is drawn last, on top.
        let m = mapping(8.0, 10_000.0);
        let (mesh, drawn) = row_mesh(&row_marks(&[hit(5000.0, 90, 1), hit(5001.3, 20, 1)]), INSIDE, &m, 1.0, 8.0, GUIDE);
        assert_eq!(drawn, 2);
        assert_eq!(bars(&mesh).last().unwrap().1, loud);
        assert!(bars(&mesh).iter().all(|(r, _)| r.width() == 8.0 && r.height() == 8.0), "{:?}", bars(&mesh));
    }

    /// Every edge lands on a physical pixel at a fractional scale, so nothing blurs.
    #[test]
    fn marks_snap_to_physical_pixels() {
        let hits: Vec<OverviewHit> = (0..50).map(|i| hit(37.3 * f64::from(i) + 11.1, 60, 1 << (i % 3))).collect();
        for (ppp, zoom) in [(1.25, 1.0), (1.5, 3.3), (2.0, 8.0)] {
            let m = mapping(zoom, 2000.0);
            let (mesh, _) = row_mesh(&row_marks(&hits), INSIDE, &m, ppp, zoom, GUIDE);
            assert!(!mesh.is_empty());
            for v in &mesh.vertices {
                for c in [v.pos.x * ppp, v.pos.y * ppp] {
                    assert!((c - c.round()).abs() < 1e-3, "{c} at {ppp}x scale");
                }
            }
        }
    }

    /// Only the visible part of the song draws, and a dense row stays small: 6 rows x 2000 hits.
    /// Prints the build time per frame (all 6 rows) at 1x and 8x.
    #[test]
    fn dense_rows_stay_small_and_cull_to_the_view() {
        let duration = 240_000.0;
        let rows: Vec<RowMarks> = (0..6u64)
            .map(|r| row_marks(&(0..2000u64).map(|i| hit(i as f64 * 117.0 + r as f64, (i % 100) as u8, 1 << ((i * 7 + r) % 12))).collect::<Vec<_>>()))
            .collect();
        for zoom in [1.0_f32, 8.0] {
            let m = mapping(zoom, duration);
            let (start, end) = m.window();
            let started = std::time::Instant::now();
            let meshes: Vec<(Mesh, usize)> = rows.iter().map(|marks| row_mesh(marks, INSIDE, &m, 1.0, zoom, GUIDE)).collect();
            let took = started.elapsed();
            println!(
                "6 rows x 2000 hits at {zoom}x: {:.3} ms, {} vertices",
                took.as_secs_f64() * 1000.0,
                meshes.iter().map(|(m, _)| m.vertices.len()).sum::<usize>()
            );
            for ((mesh, drawn), marks) in meshes.iter().zip(&rows) {
                let visible: usize = marks.lanes.iter().map(|lane| lane.iter().filter(|h| h.0 >= start - 200.0 && h.0 <= end).count()).sum();
                assert!(*drawn <= visible, "culled to the view: {drawn} of {visible}");
                // At 1x a 1000 px lane holds at most 1000 columns per lane.
                assert!(*drawn <= INSIDE.width() as usize * marks.lanes.len());
                assert_eq!(mesh.vertices.len(), 4 * (drawn + marks.lanes.len()));
                assert!(mesh.vertices.len() <= 4 * (2000 + MAX_LANE_ROWS), "{}", mesh.vertices.len());
            }
        }
    }

    #[test]
    fn expert_plus_region_shows_on_the_canvas() {
        let p = crate::theme::DARK;
        let canvas = p.canvas;
        let (fill, rim) = region_colors(Tier::ExpertPlus, &p);
        let rim_contrast = contrast(rim, canvas);
        assert!(rim_contrast >= 3.0, "rim contrast {rim_contrast:.2}:1");
        assert!(luminance(fill) > luminance(canvas), "the fill is lighter than the canvas");
        assert_eq!(region_colors(Tier::Hard, &p).1, tier_colors(Tier::Hard).0);
    }

    const TIERS: [Tier; 7] = [Tier::Easy, Tier::Normal, Tier::Hard, Tier::Insane, Tier::Expert, Tier::ExpertPlus, Tier::Unrated];

    /// Every built-in color scheme (`schemes.rs` presets), by id.
    fn presets() -> Vec<(&'static str, Palette)> {
        crate::schemes::SCHEMES
            .iter()
            .map(|(id, _, _)| (*id, crate::schemes::native_palette(&crate::schemes::ColorConfig { scheme: (*id).into(), rows: Default::default() })))
            .collect()
    }

    /// Every volume mark color keeps 3:1 on every region fill it can sit on (WCAG 1.4.11), on every
    /// built-in scheme; on the default scheme the fills stay the owner-approved 30 % tier blend.
    #[test]
    fn volume_marks_keep_3_to_1_on_every_region_fill() {
        for (id, p) in presets() {
            let fills: Vec<(String, Color32)> =
                TIERS.iter().map(|&t| (format!("{t:?}"), region_colors(t, &p).0)).chain([("Master".to_string(), master_region_colors(&p).0)]).collect();
            for (name, fill) in &fills {
                let worst = mark_colors().iter().map(|&mark| contrast(mark, *fill)).fold(f64::INFINITY, f64::min);
                println!("{id:>9} {name:>10} fill {fill:?} worst mark {worst:.2}:1");
                assert!(worst >= MARK_CONTRAST, "{id} {name}: a volume mark reads at {worst:.2}:1 on the region fill");
            }
        }
        let p = crate::theme::DARK;
        for tier in TIERS.into_iter().filter(|t| *t != Tier::ExpertPlus) {
            assert_eq!(region_colors(tier, &p).0, p.canvas.lerp_to_gamma(tier_colors(tier).0, REGION_ALPHA), "{tier:?}: the default look keeps the 30 % fill");
        }
    }

    /// CIE76 color difference of two opaque sRGB colors (CIELAB, D65); about 2.3 is just noticeable.
    fn delta_e(a: Color32, b: Color32) -> f64 {
        fn lab(c: Color32) -> [f64; 3] {
            let lin = |v: u8| {
                let s = f64::from(v) / 255.0;
                if s <= 0.040_45 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
            };
            let (r, g, b) = (lin(c.r()), lin(c.g()), lin(c.b()));
            let x = (0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.950_47;
            let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            let z = (0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.088_83;
            let f = |t: f64| if t > 216.0 / 24_389.0 { t.cbrt() } else { (24_389.0 / 27.0 * t + 16.0) / 116.0 };
            [116.0 * f(y) - 16.0, 500.0 * (f(x) - f(y)), 200.0 * (f(y) - f(z))]
        }
        let (a, b) = (lab(a), lab(b));
        ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
    }

    /// The Master region is not the Hard tier's gold: a deeper, darker fill clearly apart in color
    /// (CIE76 dE >= 10, at least 1.25:1 darker) and a wider rim, on every built-in scheme.
    #[test]
    fn master_region_is_apart_from_the_hard_tier() {
        let mut alike = Vec::new();
        for (id, p) in presets() {
            let (master, _) = master_region_colors(&p);
            let (hard, _) = region_colors(Tier::Hard, &p);
            let apart = delta_e(master, hard);
            println!("{id:>9} Master {master:?} Hard {hard:?} dE {apart:.1} {:.2}:1", contrast(master, hard));
            if apart < 10.0 || luminance(master) >= luminance(hard) || contrast(master, hard) < 1.25 {
                alike.push(format!("{id}: dE {apart:.1}, {:.2}:1", contrast(master, hard)));
            }
        }
        assert!(alike.is_empty(), "Master fill reads like the Hard fill (CIE76 dE < 10, or not darker by 1.25:1): {alike:?}");
        // The Master rim is wider than a tier region's 1 px rim.
        const { assert!(MASTER_RIM_W > 1.0) };
    }

    /// The guide lines and the Expert+ fill come from the palette and show on every built-in scheme.
    #[test]
    fn guide_and_expert_plus_fill_show_on_every_scheme() {
        let dark = crate::theme::DARK;
        let ep = region_colors(Tier::ExpertPlus, &dark).0;
        let near = |a: u8, b: u8| a.abs_diff(b) <= 1;
        assert!(near(ep.r(), 0x1d) && near(ep.g(), 0x18) && near(ep.b(), 0x2b), "Obsidian keeps the approved Expert+ fill, got {ep:?}");
        for (id, p) in presets() {
            let (fill, _) = region_colors(Tier::ExpertPlus, &p);
            assert!(luminance(fill) > luminance(p.canvas), "{id}: the Expert+ fill is lighter than the canvas");
            let guide = guide_color(&p);
            assert_eq!(guide.a(), GUIDE_ALPHA);
            let fills = TIERS.iter().map(|&t| region_colors(t, &p).0).chain([master_region_colors(&p).0]);
            for fill in fills {
                let over = fill.lerp_to_gamma(Color32::from_rgb(p.text.r(), p.text.g(), p.text.b()), f32::from(GUIDE_ALPHA) / 255.0);
                assert!(contrast(over, fill) >= 1.1, "{id}: the guide line vanishes on {fill:?}");
            }
        }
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
            sounds: Default::default(),
            stamp: None,
            revision,
            source: RowSource::Disk,
            stale: false,
        }
    }

    #[test]
    fn unchanged_overview_rows_reuse_meshes_across_playhead_frames() {
        let mut state = State::default();
        let m = mapping(1., 240_000.);
        let rows: Vec<_> = (0..6)
            .map(|r| {
                let mut row = summary(1);
                row.path = format!("Row{r}.osu").into();
                row.hits = (0..2000).map(|i| hit(f64::from(i * 117 + r), (i % 100) as u8, 1 << ((i * 7 + r) % 12))).collect();
                row
            })
            .collect();
        let meshes = |state: &mut State| rows.iter().map(|row| state.mesh(row, INSIDE, &m, 1., 1., GUIDE)).collect::<Vec<_>>();
        let first = meshes(&mut state);
        let start = std::time::Instant::now();
        let mut rebuilt = 0;
        for _ in 0..60 {
            for ((mesh, drawn), (original, count)) in meshes(&mut state).iter().zip(&first) {
                assert_eq!(drawn, count);
                rebuilt += usize::from(!Arc::ptr_eq(mesh, original));
            }
        }
        eprintln!("60 unchanged frames, 6 x 2000 hits: {rebuilt} row rebuilds in {:?}", start.elapsed());
        assert_eq!(rebuilt, 0);
    }

    #[test]
    fn overview_mesh_tracks_view_edits_and_physical_pixels() {
        let mut state = State::default();
        let mut row = summary(1);
        let m = mapping(1., 10_000.);
        let tall = INSIDE.expand2(egui::vec2(0., 12.));
        let other = Color32::WHITE;
        let mut check = |row: &DiffSummary, rect: Rect, view: &Mapping, ppp, zoom, guide| {
            let (cached, count) = state.mesh(row, rect, view, ppp, zoom, guide);
            let (fresh, drawn) = row_mesh(&row_marks(&row.hits), rect, view, ppp, zoom, guide);
            assert_eq!(count, drawn);
            assert_eq!(*cached, fresh);
        };
        check(&row, INSIDE, &m, 1., 1., GUIDE);
        check(&row, tall, &m, 1., 1., GUIDE);
        check(&row, tall, &m, 1.5, 1., GUIDE);
        check(&row, tall, &m, 1.5, 1., other);
        check(&row, tall, &mapping(2., 10_000.), 1.5, 2., other);
        check(&row, INSIDE, &m, 1., 1., GUIDE);
        row.hits[0].1 = 90;
        row.revision += 1;
        check(&row, INSIDE, &m, 1., 1., GUIDE);
        row.hits.push(hit(1500., 45, 1));
        check(&row, INSIDE, &m, 1., 1., GUIDE);
        assert_eq!(state.meshes.len(), 1);
        assert_eq!(state.mesh_bytes, state.meshes[&row.path].mesh.bytes_used());
        state.prune(&MapsetOverview::default());
        assert_eq!(state.mesh_bytes, 0);
        assert!(state.meshes.is_empty());
    }

    /// The per-row cache is built again only when the row's revision changes, never per frame.
    #[test]
    fn marks_rebuild_only_on_a_new_revision() {
        let mut state = State::default();
        let first = state.marks(&summary(1)).clone();
        assert_eq!(state.builds, 1);
        for _ in 0..5 {
            assert_eq!(state.marks(&summary(1)), &first);
        }
        assert_eq!(state.builds, 1, "same revision: no rebuild");
        state.marks(&summary(2));
        assert_eq!(state.builds, 2, "a new revision rebuilds the row");
    }
}

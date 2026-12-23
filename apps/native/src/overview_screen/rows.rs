//! The Overview screen's row colors, and the cached meshes of its rows (`marks` builds them). The
//! rows come from `Application::mapset_overview` (built off-thread). A row's mesh is used again
//! while only the playhead moves; the view, the scale, the row or its differences rebuild it.

use super::marks::{Look, RowMarks, row_marks, row_mesh};
use super::view::Mapping;
use crate::theme::Palette;
use dawsu_application::Application;
use dawsu_application::mapset_overview::{DiffSummary, MapsetOverview, RowStatus, Tier};
use dawsu_hitsounding::integrity::IntegrityReport;
use dawsu_hitsounding::volume_envelope::VolumeEnvelope;
use eframe::egui::{self, Color32, Mesh, Rect};
use std::collections::HashMap;
use std::hash::{Hash as _, Hasher as _};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The faint lane guide lines' opacity over the palette's text color.
const GUIDE_ALPHA: u8 = 26;
/// The region fill's opacity over the tier color.
pub(crate) const REGION_ALPHA: f32 = 0.22;
/// Expert+ (fill 0x1a1a1a) vanishes on the dark canvas: its region gets a violet rim instead.
pub(crate) const EXPERT_PLUS_RIM: Color32 = Color32::from_rgb(0x8b, 0x57, 0xf8);
/// Expert+ region fill: the violet rim at this opacity over the canvas, so it stays just lighter
/// than the canvas on every color scheme (#1d182b on Obsidian).
const EXPERT_PLUS_ALPHA: f32 = 0.12;
/// The Master region's fill opacity: a deeper, darker gold than the Hard tier's region.
const MASTER_ALPHA: f32 = 0.12;
/// How far the top bar color under the Master fill is shaded toward black first, so the Master
/// gold stays darker than the Hard tier's on schemes with a light top bar.
const MASTER_SHADE: f32 = 0.8;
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

/// Geometry changes with the row, its differences, the visible window, the look and the curve.
/// The playhead and the selection are painted separately.
#[derive(PartialEq)]
struct MeshKey {
    marks: MarksKey,
    inside: Rect,
    mapping: Mapping,
    look: Look,
    curve: u64,
}

/// What a row's marks are made from: its revision, its hit count and its report's revision.
type MarksKey = (u64, usize, u64);

/// A row's comparison with the main difficulty and its `integrity_rev`.
pub(crate) type Compared<'a> = Option<(&'a IntegrityReport, u64)>;

fn marks_key(row: &DiffSummary, compared: Compared<'_>) -> MarksKey {
    (row.revision, row.hits.len(), compared.map_or(0, |(_, rev)| rev))
}

fn curve_key(curve: Option<&VolumeEnvelope>) -> u64 {
    let Some(curve) = curve.filter(|c| !c.is_empty()) else { return 0 };
    let mut h = std::hash::DefaultHasher::new();
    for p in &curve.points {
        (p.time_ms, p.volume, std::mem::discriminant(&p.curve)).hash(&mut h);
    }
    h.finish() | 1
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
    marks: HashMap<PathBuf, (MarksKey, RowMarks)>,
    /// The rows whose marks were built, in that order.
    #[cfg(test)]
    pub(crate) built: Vec<PathBuf>,
    /// The overview revision and history version the row duration was taken at.
    seen: Option<(u64, Option<u64>)>,
    duration_ms: f64,
    /// The history version a repaint was last asked for.
    repaint_version: Option<u64>,
    /// Repaint until this instant (egui forgets a delayed repaint after any other frame).
    repaint_until: Option<std::time::Instant>,
}

impl State {
    pub(crate) fn mesh(
        &mut self,
        row: &DiffSummary,
        compared: Compared<'_>,
        inside: Rect,
        m: &Mapping,
        look: &Look,
        curve: Option<&VolumeEnvelope>,
    ) -> (Arc<Mesh>, usize) {
        let key = MeshKey { marks: marks_key(row, compared), inside, mapping: *m, look: *look, curve: curve_key(curve) };
        if let Some(cached) = self.meshes.get(&row.path)
            && cached.key == key
        {
            return (cached.mesh.clone(), cached.drawn);
        }
        if let Some(old) = self.meshes.remove(&row.path) {
            self.mesh_bytes -= old.mesh.bytes_used();
        }
        let (mesh, drawn) = row_mesh(self.marks(row, compared), inside, m, look, curve);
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
        }
        self.marks.retain(|path, _| ov.rows.iter().any(|r| &r.path == path));
        self.meshes.retain(|path, _| self.marks.contains_key(path));
        self.mesh_bytes = self.meshes.values().map(|cached| cached.mesh.bytes_used()).sum();
    }

    /// Keeps the rows whose path passes, for the song list (it shows many mapsets at once).
    pub(crate) fn keep(&mut self, keep: impl Fn(&std::path::Path) -> bool) {
        self.marks.retain(|path, _| keep(path));
        self.meshes.retain(|path, _| keep(path));
        self.mesh_bytes = self.meshes.values().map(|cached| cached.mesh.bytes_used()).sum();
    }

    /// The row's marks, built again only when the row or its comparison changes.
    pub(crate) fn marks(&mut self, row: &DiffSummary, compared: Compared<'_>) -> &RowMarks {
        let key = marks_key(row, compared);
        let entry = self.marks.entry(row.path.clone()).or_insert_with(|| ((u64::MAX, usize::MAX, 0), RowMarks::default()));
        if entry.0 != key {
            *entry = (key, row_marks(&row.hits, &row.sounds, compared.map(|(report, _)| report)));
            #[cfg(test)]
            self.built.push(row.path.clone());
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
    super::LEGEND.map(|(volume, ..)| crate::timeline::overview_colour(volume))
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

/// `color` moved toward the text color just far enough to keep `MARK_CONTRAST` on `fill`.
pub(crate) fn mark_on(color: Color32, fill: Color32, p: &Palette) -> Color32 {
    (0..=20u8).map(|step| color.lerp_to_gamma(p.text, f32::from(step) / 20.0)).find(|mark| contrast(*mark, fill) >= MARK_CONTRAST).unwrap_or(p.text)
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

#[cfg(test)]
mod tests {
    use super::super::view::View;
    use super::*;
    use dawsu_application::mapset_overview::{OverviewHit, RowSource};
    use dawsu_hitsounding::volume_envelope::{CurveKind, VolumePoint};
    use eframe::egui::pos2;

    const INSIDE: Rect = Rect { min: pos2(100.0, 50.0), max: pos2(1100.0, 90.0) };
    const GUIDE: Color32 = Color32::from_rgba_unmultiplied_const(0xf5, 0xf5, 0xf7, GUIDE_ALPHA);

    fn mapping(zoom: f32, duration: f64) -> Mapping {
        let mut view = View::default();
        view.set_zoom(zoom);
        view.mapping(INSIDE.left(), INSIDE.width(), duration)
    }

    fn hit(ms: f64, volume: u8, mask: u64) -> OverviewHit {
        OverviewHit(ms, volume, mask)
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
    /// built-in scheme; on the default scheme the fills stay the calmer tier blend of
    /// the owner-approved mockup.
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
            assert_eq!(
                region_colors(tier, &p).0,
                p.canvas.lerp_to_gamma(tier_colors(tier).0, REGION_ALPHA),
                "{tier:?}: the default look keeps the plain blend"
            );
        }
    }

    /// Hollow and ringed marks read on every region fill of every built-in scheme too, and keep
    /// the scheme's own red and yellow on the default one.
    #[test]
    fn missing_and_different_marks_keep_3_to_1_on_every_region_fill() {
        for (id, p) in presets() {
            for fill in TIERS.iter().map(|&t| region_colors(t, &p).0).chain([master_region_colors(&p).0]) {
                for color in [p.error, p.warning] {
                    let mark = mark_on(color, fill, &p);
                    assert!(contrast(mark, fill) >= MARK_CONTRAST, "{id}: {mark:?} on {fill:?}");
                }
            }
        }
        let p = crate::theme::DARK;
        let fill = region_colors(Tier::Insane, &p).0;
        assert_eq!((mark_on(p.error, fill, &p), mark_on(p.warning, fill, &p)), (p.error, p.warning));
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

    /// The per-row cache is built again only when the row's revision changes, never per frame.
    #[test]
    fn marks_rebuild_only_on_a_new_revision() {
        let mut state = State::default();
        let first = state.marks(&summary(1), None).clone();
        assert_eq!(state.built.len(), 1);
        for _ in 0..5 {
            assert_eq!(state.marks(&summary(1), None), &first);
        }
        assert_eq!(state.built.len(), 1, "same revision: no rebuild");
        state.marks(&summary(2), None);
        assert_eq!(state.built.len(), 2, "a new revision rebuilds the row");
        let report = IntegrityReport::default();
        state.marks(&summary(2), Some((&report, 7)));
        state.marks(&summary(2), Some((&report, 7)));
        assert_eq!(state.built.len(), 3, "a new comparison rebuilds it once");
    }

    fn look(pixels_per_point: f32, guide: Color32) -> Look {
        Look { pixels_per_point, radius: 2.5, guide, missing: Color32::RED, different: Color32::GOLD, dot: Color32::GRAY, snap: true }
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
        let meshes = |state: &mut State| rows.iter().map(|row| state.mesh(row, None, INSIDE, &m, &look(1., GUIDE), None)).collect::<Vec<_>>();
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
        let curve = VolumeEnvelope::new(vec![VolumePoint { time_ms: 1000, volume: 20, curve: CurveKind::Linear }]);
        let mut check = |row: &DiffSummary, rect: Rect, view: &Mapping, look: Look, curve: Option<&VolumeEnvelope>| {
            let (cached, count) = state.mesh(row, None, rect, view, &look, curve);
            let (fresh, drawn) = row_mesh(&row_marks(&row.hits, &row.sounds, None), rect, view, &look, curve);
            assert_eq!(count, drawn);
            assert_eq!(*cached, fresh);
        };
        check(&row, INSIDE, &m, look(1., GUIDE), None);
        check(&row, tall, &m, look(1., GUIDE), None);
        check(&row, tall, &m, look(1.5, GUIDE), None);
        check(&row, tall, &m, look(1.5, other), None);
        check(&row, tall, &mapping(2., 10_000.), look(1.5, other), None);
        check(&row, tall, &mapping(2., 10_000.), look(1.5, other), Some(&curve));
        check(&row, INSIDE, &m, look(1., GUIDE), None);
        row.hits[0].1 = 90;
        row.revision += 1;
        check(&row, INSIDE, &m, look(1., GUIDE), None);
        row.hits.push(hit(1500., 45, 1));
        check(&row, INSIDE, &m, look(1., GUIDE), None);
        assert_eq!(state.meshes.len(), 1);
        assert_eq!(state.mesh_bytes, state.meshes[&row.path].mesh.bytes_used());
        state.prune(&MapsetOverview::default());
        assert_eq!(state.mesh_bytes, 0);
        assert!(state.meshes.is_empty());
    }
}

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

/// The Master region's opaque fill and its rim color.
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
#[path = "../../../../tests/apps/gui/unit/overview_screen/rows.rs"]
mod tests;

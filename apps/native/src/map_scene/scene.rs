//! A mapset on its way: from its place in the song list to the Overview, back, and from the
//! Overview into the editor. It is only painted, nothing in it can be clicked. `layout` says where
//! everything is at each moment; the song's length and the stars stay the same the whole way.

use super::background::Picture;
use super::layout::{self, Inputs, Layout, RowIn, Window};
use super::paint::{self, INSET, Song};
use super::row::{self, Row, Wave};
use super::time_ruler;
use crate::overview_screen::rows;
use crate::overview_screen::view::Mapping;
use crate::theme::{self, Palette};
use dawsu_application::mapset_overview::DiffSummary;
use dawsu_application::mapset_peek::{MapProgress, MapState};
use eframe::egui::{self, Align2, Color32, FontId, Rect, Stroke, TextureHandle, pos2, vec2};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Everything the picture shows, taken once when the zoom starts.
#[derive(Default)]
pub(crate) struct Scene {
    pub(crate) folder: PathBuf,
    pub(crate) song: Song,
    pub(crate) picture: Picture,
    /// Keeps the background in memory when its screen lets go of it.
    #[expect(dead_code, reason = "held, not read")]
    pub(crate) texture: Option<TextureHandle>,
    /// The difficulties in screen order.
    pub(crate) rows: Arc<Vec<DiffSummary>>,
    pub(crate) stars: HashMap<PathBuf, Option<f64>>,
    pub(crate) main: Option<PathBuf>,
    pub(crate) progress: MapProgress,
    pub(crate) duration: f64,
    pub(crate) kiai: Vec<(f64, f64)>,
    pub(crate) wave: Option<Wave>,
    /// The row that is unfolded on the Overview.
    pub(crate) unfolded: Option<PathBuf>,
    /// The empty Hitsounds row of the list.
    pub(crate) slot: bool,
    /// The height of the Overview's song sections, and how far its rows were scrolled.
    pub(crate) sections_h: f32,
    pub(crate) scrolled: f32,
    /// The zoom is done but the map is not open yet.
    pub(crate) waits: bool,
    pub(crate) textures: rows::State,
}

/// The two ends of the way, on the screen of this frame.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Ends {
    /// The open song in the list, and what the list is cut to.
    pub(crate) list: Rect,
    pub(crate) list_view: Rect,
    pub(crate) overview: Rect,
    /// The part of the song the Overview shows.
    pub(crate) window: Window,
}

impl Scene {
    fn row_inputs(&mut self, q: f32) -> Vec<RowIn> {
        let mut out = Vec::with_capacity(self.rows.len());
        for diff in self.rows.iter() {
            let open = if self.unfolded.as_ref() == Some(&diff.path) { q } else { 0.0 };
            let lanes = if open > 0.0 { self.textures.marks(diff, None).names.len() } else { 0 };
            out.push(RowIn { lanes, open, volume: 0.0 });
        }
        out
    }

    /// Where everything is at `q`.
    pub(crate) fn layout(&mut self, ends: &Ends, q: f32) -> Layout {
        let rows = self.row_inputs(q);
        let input = Inputs {
            list: ends.list,
            overview: ends.overview,
            names_w: [layout::names_width(ends.list.width()), layout::names_width(ends.overview.width())],
            list_picture_h: crate::start::PICTURE_H,
            rows: &rows,
            row_height: None,
            sections_h: self.sections_h,
            strip: 0.0,
            side_w: 0.0,
            slot_h: if self.slot { crate::start::SLOT_H } else { 0.0 },
        };
        layout::layout(q, &input)
    }

    /// The song's time across the lanes at `q`: the whole song in the list, the Overview's part
    /// of it at the end.
    pub(crate) fn mapping(&self, l: &Layout, ends: &Ends, q: f32) -> Mapping {
        let whole = Window { start_ms: 0.0, span_ms: self.duration };
        Mapping::of_window(whole.towards(ends.window, q), l.time_left(), l.ruler.right() - l.time_left(), self.duration)
    }

    /// Paints the way between the list (`q` 0) and the Overview (`q` 1).
    pub(crate) fn paint(&mut self, ui: &egui::Ui, ends: &Ends, q: f32, p: &Palette) {
        let l = self.layout(ends, q);
        let m = self.mapping(&l, ends, q);
        // In the list the song is cut where the list ends.
        let clip = Rect::from_min_max(ends.list_view.min.lerp(ends.overview.min, q), ends.list_view.max.lerp(ends.overview.max, q));
        let painter = ui.painter().with_clip_rect(clip.intersect(ui.clip_rect()));
        painter.rect_filled(l.area, 0.0, p.canvas);
        // The rows first: the ones that do not fit go under the parts above and below them.
        let ppp = ui.ctx().pixels_per_point();
        let rows = Arc::clone(&self.rows);
        for (i, diff) in rows.iter().enumerate() {
            let rect = l.row(i, self.scrolled * q);
            if !rect.intersects(clip) {
                continue;
            }
            let is_main = self.main.as_ref() == Some(&diff.path);
            let row = Row {
                diff,
                stars: self.stars.get(&diff.path).copied().flatten(),
                main: is_main,
                note: row::stopped_note(&self.progress, diff, p),
                detail: &crate::overview_screen::row::detail(diff, is_main, false),
                open: if self.unfolded.as_ref() == Some(&diff.path) { q } else { 0.0 },
                snap: false,
                pixels_per_point: ppp,
            };
            row::paint(&painter, &mut self.textures, rect, l.names_w, &m, &row, p);
        }
        paint::picture(&painter, l.picture, &self.picture, p);
        paint::song_title(&painter, l.picture, &self.song, p);
        painter.rect_filled(l.ruler, 0.0, p.ruler);
        let ruler = Rect::from_min_max(pos2(l.time_left(), l.ruler.top()), l.ruler.max);
        time_ruler::paint(&painter, ruler, &m, &self.kiai, p);
        let count = if rows.len() == 1 { "1 difficulty".to_string() } else { format!("{} difficulties", rows.len()) };
        painter.text(pos2(l.ruler.left() + INSET, l.ruler.top() + 13.0), Align2::LEFT_CENTER, count, theme::semibold(13.0), p.text);
        row::song(ui, &painter, l.song, l.names_w, &m, self.wave.as_ref(), p);
        if l.slot.height() > 0.5 {
            painter.rect_filled(l.slot, 0.0, p.panel);
        }
        let stopped = (self.progress.state == MapState::Unfinished).then_some(self.progress.last_hitsound_ms).flatten();
        if let Some(ms) = stopped.filter(|_| m.valid()) {
            let bottom = (l.rows_view.top() + l.rows_h).min(l.rows_view.bottom());
            painter.vline(m.x_of(ms), l.ruler.bottom()..=bottom, Stroke::new(1.0, p.accent.gamma_multiply(0.55)));
        }
        self.bar(&painter, &l, q, p);
        if l.info.height() > 0.5 {
            painter.rect_filled(l.info, 0.0, p.chrome);
        }
    }

    /// "Songs › Title" grows in at the top.
    fn bar(&self, painter: &egui::Painter, l: &Layout, q: f32, p: &Palette) {
        if l.bar.height() < 0.5 {
            return;
        }
        painter.rect_filled(l.bar, 0.0, p.chrome);
        let ink = |color: Color32| color.gamma_multiply(((q - 0.5) * 2.0).clamp(0.0, 1.0));
        let text = |x: f32, text: &str, color: Color32| painter.text(pos2(x, l.bar.center().y), Align2::LEFT_CENTER, text, theme::semibold(13.0), color);
        let songs = text(l.bar.left() + INSET, "Songs", ink(p.secondary));
        text(songs.right() + 24.0, &self.song.title, ink(p.text));
        if self.waits {
            let at = pos2(l.bar.right() - INSET, l.bar.center().y);
            painter.text(at, Align2::RIGHT_CENTER, "Opening…", FontId::proportional(13.0), p.muted);
        }
    }
}

/// The editor's lanes on the screen, as its last frame drew them.
#[derive(Clone, Debug)]
pub(crate) struct EditorPlace {
    /// The part of the timeline with the lanes' hits.
    pub(crate) lanes: Rect,
    pub(crate) start_ms: f64,
    pub(crate) ms_per_px: f64,
    /// For each sound of the difficulty (`DiffSounds::lanes`) the middle of its lane, if it shows.
    pub(crate) middles: Vec<Option<f32>>,
}

/// One diamond of the difficulty that opens, on its way into the editor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Travel {
    pub(crate) from: egui::Pos2,
    pub(crate) to: egui::Pos2,
    /// Its lane shows in the editor: it goes there. Else it fades where it is.
    pub(crate) arrives: bool,
    pub(crate) volume: u8,
}

/// Where each hit of `diff` starts (in the Overview's row `row`) and where the editor draws it.
/// Hits outside both windows are left out.
pub(crate) fn travels(diff: &DiffSummary, row: Rect, m: &Mapping, to: &EditorPlace) -> Vec<Travel> {
    let lanes = dawsu_application::mapset_overview::lane_count(&diff.hits).max(diff.sounds.lanes.len());
    let marks = crate::overview_screen::marks::row_marks(&diff.hits, &diff.sounds, None);
    let (_, centre) = crate::overview_screen::marks::lane_centres(row, marks.rows.len());
    let end = |ms: f64| to.lanes.left() + ((ms - to.start_ms) / to.ms_per_px) as f32;
    let mut out = Vec::new();
    for hit in diff.hits.iter().filter(|hit| hit.0.is_finite()) {
        let (x0, x1) = (m.x_of(hit.0), end(hit.0));
        let seen = |x: f32, r: Rect| (r.left() - 8.0..=r.right() + 8.0).contains(&x);
        if !seen(x0, row) && !seen(x1, to.lanes) {
            continue;
        }
        for slot in hit.lanes() {
            let shown = crate::overview_screen::marks::lane_row(slot, lanes).0;
            let y0 = marks.rows.iter().position(|r| *r == shown).map_or(row.center().y, &centre);
            let y1 = to.middles.get(slot).copied().flatten();
            out.push(Travel { from: pos2(x0, y0), to: pos2(x1, y1.unwrap_or(y0)), arrives: y1.is_some(), volume: hit.1 });
        }
    }
    out
}

/// Paints the way into the editor: `t` 0 is the Overview, 1 the editor alone. The editor is
/// already drawn under it.
pub(crate) fn paint_into_editor(painter: &egui::Painter, overview: Rect, row: Rect, travels: &[Travel], to: &EditorPlace, t: f32, p: &Palette) {
    let cover = (1.0 - t * 1.6).clamp(0.0, 1.0);
    if cover > 0.0 {
        painter.rect_filled(overview, 0.0, p.canvas.gamma_multiply(cover));
    }
    // The row grows into the lanes, and lets the editor through.
    let block = Rect::from_min_max(row.min.lerp(to.lanes.min, t), row.max.lerp(to.lanes.max, t));
    painter.rect_filled(block, theme::RADIUS_SMALL, p.panel.gamma_multiply(cover * 0.8));
    let clip = painter.with_clip_rect(block.expand(6.0).intersect(painter.clip_rect()));
    // The diamonds go all the way and give way to the editor's own at the end.
    let last = ((1.0 - t) / 0.25).clamp(0.0, 1.0);
    let gone = (1.0 - t * 2.0).clamp(0.0, 1.0);
    let mut mesh = egui::Mesh::default();
    let radius = egui::lerp(4.4..=7.0, t);
    for travel in travels {
        let alpha = if travel.arrives { last } else { gone };
        if alpha > 0.0 {
            let color = crate::timeline::overview_colour(i32::from(travel.volume)).gamma_multiply(alpha);
            crate::overview_screen::marks::push_diamond(&mut mesh, travel.from.lerp(travel.to, t), vec2(radius, radius), 0.7, color);
        }
    }
    if !mesh.is_empty() {
        clip.add(egui::Shape::mesh(mesh));
    }
}

/// The same folder in any spelling.
pub(crate) fn same_folder(a: &Path, b: &Path) -> bool {
    let key = |path: &Path| dawsu_foundation::display_path(path).replace('/', "\\").trim_end_matches('\\').to_lowercase();
    key(a) == key(b)
}

//! One difficulty of the picture, and the Song row, without anything to click.

use super::paint::{self, INSET, Names};
use crate::overview_screen::marks::Look;
use crate::overview_screen::rows::{self, region_colors, status_note};
use crate::overview_screen::view::Mapping;
use crate::theme::{self, Palette};
use crate::wave::WaveMipmap;
use dawsu_application::WaveBin;
use dawsu_application::WaveLevels;
use dawsu_application::mapset_overview::{DiffSummary, RowStatus, rounded_stars, sr_tier};
use dawsu_application::mapset_peek::{MapProgress, MapState};
use eframe::egui::{self, Align2, Color32, Painter, Rect, Stroke, pos2, vec2};
use std::sync::Arc;

/// The space between a row's edge and its song, in the list and on the Overview.
const REGION_INSET: [f32; 2] = [2.0, 3.0];

/// The song's waveform, ready to draw.
#[derive(Clone)]
pub(crate) struct Wave {
    pub(crate) bins: Arc<Vec<WaveBin>>,
    pub(crate) levels: Option<Arc<WaveLevels>>,
    pub(crate) shape: Arc<WaveMipmap>,
}

pub(crate) struct Row<'a> {
    pub(crate) diff: &'a DiffSummary,
    pub(crate) stars: Option<f64>,
    pub(crate) main: bool,
    pub(crate) note: Option<(String, Color32)>,
    /// The second line, for a row that is high enough.
    pub(crate) detail: &'a str,
    /// How far it is unfolded.
    pub(crate) open: f32,
    pub(crate) snap: bool,
    pub(crate) pixels_per_point: f32,
}

/// "Up to 2:30" on the difficulty whose hitsounds stop there; why a difficulty can't be read.
pub(crate) fn stopped_note(progress: &MapProgress, diff: &DiffSummary, p: &Palette) -> Option<(String, Color32)> {
    if diff.status != RowStatus::Ready {
        return Some((status_note(&diff.status), p.muted));
    }
    let stops = progress.state == MapState::Unfinished && progress.from.as_ref() == Some(&diff.path);
    progress.last_hitsound_ms.filter(|_| stops).map(|ms| (format!("Up to {}", paint::minutes(ms)), p.secondary))
}

pub(crate) fn paint(painter: &Painter, tex: &mut rows::State, rect: Rect, names_w: f32, m: &Mapping, row: &Row<'_>, p: &Palette) -> paint::Places {
    let painter = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
    let lane = Rect::from_min_max(pos2(rect.left() + names_w, rect.top()), rect.max);
    let stars = rounded_stars(row.stars);
    let tier = sr_tier(stars);
    let names = Rect::from_min_max(rect.min, pos2(lane.left(), rect.bottom()));
    let look = Names { name: &row.diff.version, detail: row.detail, stars, tier, main: row.main, note: row.note.clone(), lanes: &[], open: row.open };
    let places = paint::names(&painter.with_clip_rect(names.intersect(painter.clip_rect())), names, &look, p);
    let lanes = painter.with_clip_rect(lane.intersect(painter.clip_rect()));
    if row.diff.status != RowStatus::Ready || !m.valid() {
        lanes.rect_filled(lane, 0.0, p.canvas);
        return places;
    }
    let (fill, rim) = if row.main { rows::master_region_colors(p) } else { region_colors(tier, p) };
    let stroke = if row.main { Stroke::new(1.0, rim) } else { Stroke::new(1.0, rim.gamma_multiply(row.open)) };
    // Low rows sit closer together than the Overview's.
    let high = ((rect.height() - super::layout::LIST_ROW_H) / 10.0).clamp(0.0, 1.0);
    let inset = egui::lerp(REGION_INSET[0]..=REGION_INSET[1], high);
    let block = Rect::from_min_max(pos2(m.x_of(0.0), lane.top() + inset), pos2(m.x_of(m.duration), lane.bottom() - inset));
    lanes.rect(block, theme::RADIUS_SMALL, fill, stroke, egui::StrokeKind::Inside);
    let inside = Rect::from_min_max(pos2(lane.left(), block.top() + 1.0), pos2(lane.right(), block.bottom() - 1.0));
    let look = Look {
        pixels_per_point: row.pixels_per_point,
        radius: egui::lerp(2.2..=4.4, row.open),
        guide: rows::guide_color(p),
        missing: Color32::TRANSPARENT,
        different: Color32::TRANSPARENT,
        dot: p.muted,
        snap: row.snap,
    };
    let (mesh, _) = tex.mesh(row.diff, None, inside, m, &look, None);
    if !mesh.is_empty() {
        lanes.add(egui::Shape::mesh(mesh));
    }
    places
}

/// The Song row with its waveform.
pub(crate) fn song(ui: &egui::Ui, painter: &Painter, rect: Rect, names_w: f32, m: &Mapping, wave: Option<&Wave>, p: &Palette) {
    let painter = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
    let lane = Rect::from_min_max(pos2(rect.left() + names_w, rect.top()), rect.max);
    painter.rect_filled(rect, 0.0, p.panel);
    painter.rect_filled(lane, 0.0, p.canvas.lerp_to_gamma(p.teal, 0.09));
    crate::chrome::draw(ui, "AudioWaveform", pos2(rect.left() + INSET + 8.0, rect.center().y), 16.0, p.teal);
    let at = pos2(rect.left() + INSET + 25.0, rect.center().y);
    painter.text(at, Align2::LEFT_CENTER, crate::overview_screen::screen::SONG, theme::semibold(14.0), p.text);
    if let Some(wave) = wave.filter(|_| m.valid()) {
        let area = lane.shrink2(vec2(0.0, 3.0));
        let levels = wave.levels.as_deref();
        crate::timeline_paint::paint_song_wave(
            &painter,
            area,
            m.left,
            m.width,
            m.window().0,
            m.ms_per_px(),
            m.duration,
            0.0,
            &wave.bins,
            &wave.shape,
            levels,
            p.error,
            1.0,
        );
    }
}

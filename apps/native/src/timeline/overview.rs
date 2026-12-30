//! The editor overview keeps each sounding lane separate, in first-hit order.
//! Resize only changes the visible prefix. No note scan or cache invalidation during a drag.
use super::{HeaderRow, Lanes, OVERVIEW_COLUMNS, OverviewDot, View};
use crate::panel_sizes::OVERVIEW;
use eframe::egui::{self, Pos2, Rect, Stroke};
use std::collections::{HashMap, HashSet};

pub(super) fn paint(painter: &egui::Painter, band: Rect, view: &mut View, app: &super::Application, song: &super::Song, lanes: &Lanes, playhead_ms: f64) {
    let time_left = view.drop_geom.time_left;
    let width = view.drop_geom.timeline.right() - time_left;
    let columns = OVERVIEW_COLUMNS.min(((band.right() - 8.0 - time_left) / 3.0) as usize).max(1);
    refresh(&mut view.cache, app, song, lanes, columns);
    let points = view.cache.overview_dots.as_ref().map_or(&[][..], |c| c.3.points.as_slice());
    let bins = view.cache.overview_bins.as_ref().map_or(&[][..], |c| c.4.as_slice());
    crate::timeline_ux::paint_overview_strip(
        painter,
        band,
        time_left,
        width,
        view,
        song,
        playhead_ms,
        bins,
        points,
        OVERVIEW_COLUMNS,
        columns,
        &crate::theme::palette(),
    );
}

fn refresh(cache: &mut super::RenderCache, app: &super::Application, song: &super::Song, lanes: &Lanes, columns: usize) {
    if song.duration_ms <= 0.0 {
        cache.overview_dots = None;
        cache.overview_bins = None;
        return;
    }
    let token = app.view_state_token().without_transport();
    let (doc_gen, pts_len, pts_fp, dur_bits) =
        (app.document_generation(), song.points.len(), crate::wave::points_fingerprint(&song.points), song.duration_ms.to_bits());
    if !cache.overview_dots.as_ref().is_some_and(|(t, c, d, _)| *t == token && *c == columns && *d == dur_bits) {
        cache.overview_dots = Some((token, columns, dur_bits, collect_dots(&lanes.overview, song.duration_ms, columns)));
    }
    if !cache.overview_bins.as_ref().is_some_and(|(g, l, fp, d, _)| (*g, *l, *fp, *d) == (doc_gen, pts_len, pts_fp, dur_bits)) {
        cache.overview_bins = Some((doc_gen, pts_len, pts_fp, dur_bits, super::overview_bins(&song.points, song.duration_ms)));
    }
}

fn capacity(height: f32) -> usize {
    let (min, max, default) = OVERVIEW;
    let h = height.clamp(min, max);
    // Keep the original ten rows at 45 px. Above that give each extra diamond a full 4 px.
    if h < default { 1 + ((h - min) / 2.) as usize } else { 10 + ((h - default) / 4.) as usize }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Dots {
    pub points: Vec<OverviewDot>,
    /// The scene row for each overview row. The main editor may group or reorder them.
    pub lanes: Vec<usize>,
}

#[cfg(test)]
pub fn overview_dots(moments: &[(f64, i32, Vec<usize>)], duration_ms: f64, columns: usize) -> Vec<OverviewDot> {
    collect_dots(moments, duration_ms, columns).points
}

fn collect_dots(moments: &[(f64, i32, Vec<usize>)], duration_ms: f64, columns: usize) -> Dots {
    if columns == 0 || !duration_ms.is_finite() || duration_ms <= 0. {
        return Dots::default();
    }
    let limit = capacity(OVERVIEW.1);
    let mut slots = HashMap::new();
    let mut drawn = HashSet::new();
    let mut dots = Vec::new();
    let mut lanes = Vec::new();
    for (time, volume, rows) in moments {
        if !(0.0..=duration_ms).contains(time) {
            continue;
        }
        let col = ((time / duration_ms * columns as f64) as usize).min(columns - 1);
        for &lane in rows {
            let next = slots.len();
            if next == limit && !slots.contains_key(&lane) {
                continue;
            }
            let row = *slots.entry(lane).or_insert_with(|| {
                lanes.push(lane);
                next
            });
            if drawn.insert((row, col)) {
                dots.push((col, row, 0, *volume));
            }
        }
    }
    for dot in &mut dots {
        dot.2 = slots.len();
    }
    Dots { points: dots, lanes }
}

pub(crate) fn row_y(band: Rect, row: usize, count: usize) -> f32 {
    let (top, height) = (band.top() + 14.0, (band.height() - 18.0).max(10.0));
    if count > 1 { top + row as f32 * height / (count - 1) as f32 } else { top + height / 2.0 }
}

/// Return the main row to tint. Draw matching guides only for lanes actually shown below.
pub(super) fn highlight(painter: &egui::Painter, pos: Pos2, view: &View, lanes: &Lanes, band: Rect, accent: egui::Color32) -> Option<egui::Shape> {
    let geom = &view.drop_geom;
    let order = view.cache.overview_dots.as_ref().map_or(&[][..], |c| c.3.lanes.as_slice());
    let order = &order[..order.len().min(capacity(band.height()))];
    let guide = |row| {
        if geom.time_left < band.right() - 8. {
            painter.hline(geom.time_left..=band.right() - 8., row_y(band, row, order.len()), Stroke::new(2., accent.gamma_multiply(0.52)));
        }
    };
    let slot = if geom.outer.contains(pos) {
        let slot = ((pos.y - geom.rows_top) / geom.row_h).floor() as usize;
        match lanes.header.get(slot)? {
            HeaderRow::Lane(i) => {
                for (row, lane) in order.iter().enumerate() {
                    if lanes.rows[*i].members.contains(lane) {
                        guide(row);
                    }
                }
            }
            HeaderRow::Drum { .. } => {}
            _ => return None,
        }
        slot
    } else {
        if !band.contains(pos) || pos.x < geom.time_left || pos.x > band.right() - 8. {
            return None;
        }
        let distance = |row| (pos.y - row_y(band, row, order.len())).abs();
        let row = (0..order.len()).min_by(|&a, &b| distance(a).total_cmp(&distance(b))).filter(|&r| distance(r) <= 3.)?;
        guide(row);
        (geom.first_slot..=geom.last_slot)
            .find(|&slot| matches!(lanes.header.get(slot), Some(HeaderRow::Lane(i)) if lanes.rows[*i].members.contains(&order[row])))?
    };
    let top = geom.rows_top + slot as f32 * geom.row_h;
    let rect = Rect::from_x_y_ranges(geom.outer.x_range(), top..=top + geom.row_h);
    Some(egui::Shape::rect_filled(rect.intersect(geom.outer), 0., accent.gamma_multiply(0.15)))
}

pub(crate) fn visible_dots(dots: &[OverviewDot], height: f32) -> impl Iterator<Item = OverviewDot> {
    let limit = capacity(height);
    dots.iter().copied().filter(move |&(_, row, _, _)| row < limit).map(move |(col, row, count, vol)| (col, row, count.min(limit), vol))
}

pub(super) fn paint_grip(painter: &egui::Painter, rect: Rect, top: f32, active: bool, p: &crate::theme::Palette) {
    painter.hline(rect.x_range(), top + 0.5, crate::panel_sizes::edge_stroke(active, p));
    let x = rect.center().x;
    painter.hline(x - 15.0..=x + 15.0, top + 1.5, Stroke::new(2., if active { p.accent } else { p.secondary }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shorter_overview_hides_later_lanes_without_mixing_them_into_visible_ones() {
        let moments: Vec<_> = (0..15).map(|i| (f64::from(i * 10), 80, vec![30 - i as usize])).collect();
        let dots = overview_dots(&moments, 160., 16);
        let shown = |height| visible_dots(&dots, height).collect::<Vec<_>>();
        assert_eq!(shown(27.), [(0, 0, 1, 80)]);
        assert_eq!(shown(29.), [(0, 0, 2, 80), (1, 1, 2, 80)]);
        assert_eq!(shown(45.).len(), 10);
        assert!(shown(45.).iter().all(|&(col, row, count, _)| col == row && count == 10));
        assert_eq!(shown(65.), dots);
    }
}

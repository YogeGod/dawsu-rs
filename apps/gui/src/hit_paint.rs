//! Visible hits are culled with `partition_point`, then hits that fall in the same pixel column
//! draw as one diamond (owner decision): the column is `floor(ms / ms_per_px)` from absolute time,
//! so it does not change while the view scrolls. The loudest hit stands for the column (muted
//! counts lowest, a tie goes to the later hit); it is outlined white if any member is selected,
//! else red if any has a problem. Hit-testing is unchanged: it always uses the real hits.

use crate::timeline::Row;
use crate::timeline_paint::DiamondBatch;
use eframe::egui::{Color32, Stroke};

/// One diamond to draw: the column's representative hit and what its members add up to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    pub ms: f64,
    pub volume: Option<i32>,
    pub rgb: Option<[u8; 3]>,
    pub selected: bool,
    pub problem: bool,
    pub merged: bool,
    /// The hit's place in its row, for what the row knows of it.
    pub hit: usize,
}

/// The diamonds for hits `range` of a row: one per run of hits in the same pixel column.
#[expect(clippy::too_many_arguments, reason = "column aggregation inputs from timeline row slices")]
pub fn column_marks_with_merges(
    hits_ms: &[f64],
    volumes: &[Option<i32>],
    selected: &[bool],
    rgb: &[Option<[u8; 3]>],
    range: std::ops::Range<usize>,
    ms_per_px: f64,
    problem: impl Fn(f64) -> bool,
    merged: impl Fn(f64) -> bool,
    hide_selected: bool,
) -> Vec<Mark> {
    let column = |ms: f64| (ms / ms_per_px.max(f64::EPSILON)).floor() as i64;
    let mut marks: Vec<(i64, Mark)> = Vec::new();
    for i in range {
        if hide_selected && selected.get(i) == Some(&true) {
            continue;
        }
        let ms = hits_ms[i];
        let hit = Mark {
            ms,
            volume: volumes.get(i).copied().flatten(),
            rgb: rgb.get(i).copied().flatten(),
            selected: selected.get(i).copied().unwrap_or(false),
            problem: problem(ms),
            merged: merged(ms),
            hit: i,
        };
        match marks.last_mut() {
            Some((col, mark)) if *col == column(ms) => {
                let (selected, problem, merged) = (mark.selected || hit.selected, mark.problem || hit.problem, mark.merged || hit.merged);
                // Option<i32> orders None (muted) lowest; `>=` lets the later hit win a tie.
                if hit.volume >= mark.volume {
                    *mark = hit;
                }
                mark.selected = selected;
                mark.problem = problem;
                mark.merged = merged;
            }
            _ => marks.push((column(ms), hit)),
        }
    }
    marks.into_iter().map(|(_, mark)| mark).collect()
}

/// Clamped `[y0, y1]` for the 2 px amber merge underline strictly inside `[top, top + row_h]`.
pub fn merge_underline_y_range(top: f32, row_h: f32, mid: f32, diamond_half_h: f32) -> (f32, f32) {
    let bar_h = 2.0f32.min(row_h.max(0.0));
    let min_y = top;
    let max_y = (top + row_h - bar_h).max(min_y);
    let y0 = (mid + diamond_half_h + 1.5).clamp(min_y, max_y);
    (y0, (y0 + bar_h).min(top + row_h))
}

/// Playback hit lighting state passed to timeline diamonds and piano roll notes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HitLighting {
    pub playhead_ms: f64,
    pub playing: bool,
    pub reduced_motion: bool,
}

/// Intensity `[0.0, 1.0]` for a point hit diamond at `hit_ms` as the playhead passes it.
pub fn hit_light_intensity(playhead_ms: f64, hit_ms: f64, playing: bool, reduced_motion: bool) -> f32 {
    if !playing || !playhead_ms.is_finite() || !hit_ms.is_finite() {
        return 0.0;
    }
    let dt = playhead_ms - hit_ms;
    if reduced_motion {
        if (-10.0..=90.0).contains(&dt) { 0.55 } else { 0.0 }
    } else if (-18.0..0.0).contains(&dt) {
        ((dt + 18.0) / 18.0) as f32
    } else if (0.0..=160.0).contains(&dt) {
        let t = 1.0 - (dt / 160.0) as f32;
        t * t
    } else {
        0.0
    }
}

/// Intensity `[0.0, 1.0]` for a sustained piano-roll note `[start_ms, end_ms]` as the playhead passes it.
pub fn note_light_intensity(playhead_ms: f64, start_ms: f64, end_ms: f64, playing: bool, reduced_motion: bool) -> f32 {
    if !playing || !playhead_ms.is_finite() || !start_ms.is_finite() || !end_ms.is_finite() {
        return 0.0;
    }
    let end = end_ms.max(start_ms);
    if playhead_ms >= start_ms && playhead_ms <= end {
        if reduced_motion {
            0.60
        } else {
            let since = playhead_ms - start_ms;
            let boost = if since < 90.0 { (1.0 - since / 90.0) as f32 * 0.30 } else { 0.0 };
            (0.70 + boost).min(1.0)
        }
    } else if !reduced_motion && playhead_ms > end && playhead_ms <= end + 120.0 {
        let t = 1.0 - ((playhead_ms - end) / 120.0) as f32;
        0.70 * t * t
    } else {
        0.0
    }
}

/// Brightens `base` softly toward white according to `intensity` `[0.0, 1.0]`.
pub fn brighten_for_hit(base: Color32, intensity: f32) -> Color32 {
    crate::timeline_ux::blend(base, Color32::WHITE, intensity.clamp(0.0, 1.0) * 0.45)
}

/// Distance in px from mark `i` to its nearest neighbour in `xs` (`f32::INFINITY` when alone).
fn neighbour_px(xs: &[f32], i: usize) -> f32 {
    let before = i.checked_sub(1).and_then(|j| xs.get(j)).map_or(f32::INFINITY, |&p| xs[i] - p);
    let after = xs.get(i + 1).map_or(f32::INFINITY, |&n| n - xs[i]);
    before.min(after)
}

/// Paints row `row`'s visible hits into `batch`, and queues the volume meters
/// (`(x, meter bottom, row top, volume)`) and amber sample-set merge underlines.
#[expect(clippy::too_many_arguments, reason = "plain paint inputs from the timeline frame")]
pub fn paint_row_hits(
    batch: &mut DiamondBatch,
    custom_vol_bars: &mut Vec<(f32, f32, f32, i32)>,
    merge_underlines: &mut Vec<(f32, f32, f32, f32)>,
    row: &Row,
    view: &crate::timeline::View,
    time_left: f32,
    right: f32,
    mid: f32,
    top: f32,
    row_h: f32,
    problem_times: &std::collections::HashSet<i64>,
    merge_times: Option<&std::collections::HashSet<i64>>,
    lighting: HitLighting,
) {
    let (radius, height) = diamond_size(row_h);
    let mid = batch.grid_center(mid);
    let vis_min_ms = view.ms_of(-radius);
    let vis_max_ms = view.ms_of(right - time_left + radius);
    let lo = row.hits_ms.partition_point(|&ms| ms < vis_min_ms);
    let hi = row.hits_ms.partition_point(|&ms| ms <= vis_max_ms);
    let marks = column_marks_with_merges(
        &row.hits_ms,
        &row.volumes,
        &row.selected,
        &row.hit_colors,
        lo..hi,
        view.ms_per_px,
        |ms| problem_times.contains(&(ms.round() as i64)),
        |ms| merge_times.is_some_and(|set| set.contains(&(ms.round() as i64))),
        view.motion.drum_drag.is_some(),
    );
    let mode = crate::event_color::note_colors();
    // A selected hit being dragged glides the last snap step (`hit_motion`, 0 when idle).
    let follow_ms = view.motion.follow_offset_ms();
    let xs: Vec<f32> = marks.iter().map(|m| time_left + view.x_of(if m.selected { m.ms - follow_ms } else { m.ms })).collect();
    for (i, mark) in marks.into_iter().enumerate() {
        let x = batch.grid_center(xs[i]);
        // Placement feedback never hides or shrinks the first frame.
        let (radius, height, pop_alpha) = match view.motion.pop(row.scene_row, mark.ms) {
            Some((scale, alpha)) => (radius * scale, height * scale, alpha),
            None => (radius, height, 1.0),
        };
        // On a kit piece's row a hit has the size and shade of its sound.
        let sound = row.piece.as_ref().and_then(|p| p.sound(mark.hit));
        let (radius, height) = sound.map_or((radius, height), |s| (radius * s.size, height * s.size));
        let lane_colour = sound.map_or(row.colour.as_deref(), |s| s.colour.as_deref());
        let base_colour = crate::event_color::resolve_hitsound_fill(mode, row.muted, mark.volume, lane_colour, mark.rgb);
        let base_colour = if pop_alpha < 1.0 { base_colour.gamma_multiply(pop_alpha) } else { base_colour };
        let light = if !row.muted && mark.volume.is_some() {
            hit_light_intensity(lighting.playhead_ms, mark.ms, lighting.playing, lighting.reduced_motion)
        } else {
            0.0
        };
        let colour = if light > 0.01 { brighten_for_hit(base_colour, light) } else { base_colour };
        let (base_stroke, ring) = mark_strokes(mark.selected, mark.problem);
        let stroke =
            if base_stroke == Stroke::NONE && light > 0.01 { Stroke::new(1.5, Color32::from_white_alpha((light * 195.0).round() as u8)) } else { base_stroke };
        // Subtle playhead halo behind active diamonds; omitted when stopped/dim so resting geometry is unchanged.
        if light > 0.02 {
            let halo = Color32::from_rgba_unmultiplied(colour.r(), colour.g(), colour.b(), (light * 72.0).round() as u8);
            let pad = 2.0 * light;
            batch.push(x, mid, radius + pad, height + pad, halo, Stroke::NONE);
        }
        // A selected hit with a problem keeps its red ring just outside the white edge (UX review L6).
        if let Some(ring) = ring {
            batch.push(x, mid, radius + RING_GAP, height + RING_GAP, Color32::TRANSPARENT, ring);
        }
        if stroke == Stroke::NONE {
            batch.outlined(x, mid, radius, colour);
        } else {
            batch.push(x, mid, radius, height, colour, stroke);
        }
        // A meter squeezed against the bottom of a short lane cuts off the diamond's tip.
        if !row.muted
            && let Some(vol) = mark.volume
            && crate::event_color::volume_meter_visible(mode, radius, neighbour_px(&xs, i))
        {
            if mid + radius.round() + 0.5 + crate::event_color::VOLUME_METER_H <= top + row_h - 1. {
                custom_vol_bars.push((x, crate::event_color::volume_meter_bottom(mid, radius, top, row_h, mark.merged), top, vol));
            } else {
                batch.inset_volume(x, mid, vol);
            }
        }
        if mark.merged {
            let (y0, y1) = merge_underline_y_range(top, row_h, mid, height);
            merge_underlines.push((x, radius.max(4.0), y0, y1));
        }
    }
}

/// Index selected hits once per scene revision. During a drum drag only their
/// destinations move. Folders and empty headers do not count as playable rows.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct DragSource {
    rows: Vec<usize>,
    selected: Vec<(usize, usize, usize)>,
}

impl DragSource {
    pub(crate) fn update(&mut self, lanes: &crate::timeline::Lanes) {
        self.rows.clear();
        self.selected.clear();
        for (header, entry) in lanes.header.iter().enumerate() {
            if let crate::lanes::HeaderRow::Lane(index) = *entry {
                let coord = self.rows.len();
                self.rows.push(header);
                for (hit, selected) in lanes.rows[index].selected.iter().enumerate() {
                    if *selected {
                        self.selected.push((coord, index, hit));
                    }
                }
            }
        }
    }

    pub(crate) fn paint(&self, batch: &mut DiamondBatch, view: &crate::timeline::View, lanes: &crate::timeline::Lanes, left: f32, top: f32, row_h: f32) {
        let Some((delta, shift)) = view.motion.drum_drag else { return };
        let (radius, height) = diamond_size(row_h);
        let mode = crate::event_color::note_colors();
        let stroke = mark_strokes(true, false).0;
        for &(coord, index, hit) in &self.selected {
            let Some(row) = lanes.rows.get(index) else { continue };
            let Some(ms) = row.hits_ms.get(hit) else { continue };
            let dest = coord.saturating_add_signed(shift as isize).min(self.rows.len() - 1);
            let x = batch.grid_center(left + view.x_of((ms + delta).max(0.)));
            let y = batch.grid_center(top + (self.rows[dest] as f32 + 0.5) * row_h);
            let vol = row.volumes.get(hit).copied().flatten();
            let rgb = row.hit_colors.get(hit).copied().flatten();
            let sound = row.piece.as_ref().and_then(|p| p.sound(hit));
            let colour = sound.map_or(row.colour.as_deref(), |s| s.colour.as_deref());
            let size = sound.map_or(1., |s| s.size);
            let fill = crate::event_color::resolve_hitsound_fill(mode, row.muted, vol, colour, rgb);
            batch.push(x, y, radius * size, height * size, fill, stroke);
        }
    }
}

/// The red of a problem hit's edge.
const PROBLEM_RED: Color32 = Color32::from_rgb(0xe8, 0x6b, 0x72);
/// How far outside a selected diamond a problem ring sits, in px.
const RING_GAP: f32 = 2.5;

/// A diamond's edge, and the separate ring outside it, for a hit that is `selected` and/or has a
/// `problem`: selected is white, a problem red; both keep both, so a selection never hides a problem.
fn mark_strokes(selected: bool, problem: bool) -> (Stroke, Option<Stroke>) {
    let red = Stroke::new(2.0, PROBLEM_RED);
    match (selected, problem) {
        (true, true) => (Stroke::new(2.0, Color32::WHITE), Some(red)),
        (true, false) => (Stroke::new(2.0, Color32::WHITE), None),
        (false, true) => (red, None),
        (false, false) => (Stroke::NONE, None),
    }
}

/// A diamond's half-width and half-height: square at every zoom, capped by the lane (PL-FINDING-2:
/// capping only the height flattened diamonds on short lanes as the zoom grew).
fn diamond_size(row_h: f32) -> (f32, f32) {
    let r = crate::timeline_paint::hit_diamond_radius(row_h);
    (r, r)
}

#[cfg(test)]
#[path = "../../../tests/apps/gui/unit/hit_paint.rs"]
mod tests;

//! Hit diamonds for one timeline row (P2-05 S2, FIX-11), moved out of `timeline.rs`.
//!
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
#[cfg_attr(not(test), allow(dead_code))]
pub fn column_marks(
    hits_ms: &[f64],
    volumes: &[Option<i32>],
    selected: &[bool],
    rgb: &[Option<[u8; 3]>],
    range: std::ops::Range<usize>,
    ms_per_px: f64,
    problem: impl Fn(f64) -> bool,
) -> Vec<Mark> {
    column_marks_with_merges(hits_ms, volumes, selected, rgb, range, ms_per_px, problem, |_| false, false)
}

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
    let (radius, height) = diamond_size(view.ms_per_px, row_h);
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
        let x = xs[i];
        // Placement feedback never hides or shrinks the first frame.
        let (radius, height, pop_alpha) = match view.motion.pop(row.scene_row, mark.ms) {
            Some((scale, alpha)) => (radius * scale, height * scale, alpha),
            None => (radius, height, 1.0),
        };
        // On a kit piece's row a hit has the size and shade of its sound.
        let sound = row.piece.as_ref().and_then(|p| p.sound(mark.hit));
        let (radius, height) = sound.map_or((radius, height), |s| (radius * s.size, height * s.size));
        let lane_colour = sound.map_or(row.colour.as_deref(), |s| s.colour.as_deref());
        let (base_colour, _) = crate::event_color::resolve_hitsound_fill(mode, row.muted, mark.volume, lane_colour, mark.rgb);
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
        batch.push(x, mid, radius, height, colour, stroke);
        // The volume meter shows in both Note colors modes, unless the note is too small or crowded.
        if !row.muted
            && let Some(vol) = mark.volume
            && crate::event_color::volume_meter_visible(radius, neighbour_px(&xs, i))
        {
            custom_vol_bars.push((x, crate::event_color::volume_meter_bottom(mid, radius, top, row_h, mark.merged), top, vol));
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
        let (radius, height) = diamond_size(view.ms_per_px, row_h);
        let mode = crate::event_color::note_colors();
        let stroke = mark_strokes(true, false).0;
        for &(coord, index, hit) in &self.selected {
            let Some(row) = lanes.rows.get(index) else { continue };
            let Some(ms) = row.hits_ms.get(hit) else { continue };
            let dest = coord.saturating_add_signed(shift as isize).min(self.rows.len() - 1);
            let x = left + view.x_of((ms + delta).max(0.));
            let y = top + (self.rows[dest] as f32 + 0.5) * row_h;
            let vol = row.volumes.get(hit).copied().flatten();
            let rgb = row.hit_colors.get(hit).copied().flatten();
            let (fill, _) = crate::event_color::resolve_hitsound_fill(mode, row.muted, vol, row.colour.as_deref(), rgb);
            batch.push(x, y, radius, height, fill, stroke);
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
fn diamond_size(ms_per_px: f64, row_h: f32) -> (f32, f32) {
    let r = crate::timeline_paint::hit_diamond_radius(ms_per_px).min(row_h / 2.0 - 1.0);
    (r, r)
}

#[cfg(test)]
mod tests {
    use super::{Mark, column_marks, diamond_size, mark_strokes};

    #[test]
    fn a_selected_problem_hit_shows_both_the_white_edge_and_the_red_ring() {
        let (edge, ring) = mark_strokes(true, true);
        assert_eq!(edge.color, Color32::WHITE);
        assert_eq!(ring.map(|r| r.color), Some(Color32::from_rgb(0xe8, 0x6b, 0x72)), "the problem stays visible");
        assert_eq!(mark_strokes(true, false).1, None);
        assert_eq!(mark_strokes(false, true), (Stroke::new(2.0, Color32::from_rgb(0xe8, 0x6b, 0x72)), None));
        assert_eq!(mark_strokes(false, false), (Stroke::NONE, None));
    }

    #[test]
    fn diamonds_keep_their_ratio_at_every_zoom_and_lane_height() {
        for row_h in [20.0, 24.0, 30.0, 65.0] {
            for ms_per_px in [200.0, 5.0, 1.0, 0.05] {
                let (rx, ry) = diamond_size(ms_per_px, row_h);
                assert_eq!(rx, ry, "square at {ms_per_px} ms/px on a {row_h} px lane");
                assert!(ry <= row_h / 2.0 - 1.0, "fits the lane");
            }
        }
        assert_eq!(diamond_size(0.05, 30.0), (14.0, 14.0), "FIX-07 growth kept on default lanes");
    }
    use crate::timeline_paint::DiamondBatch;
    use eframe::egui::{Color32, Pos2, Stroke};

    fn marks(hits: &[f64], vols: &[Option<i32>], sel: &[bool], ms_per_px: f64) -> Vec<Mark> {
        column_marks(hits, vols, sel, &[], 0..hits.len(), ms_per_px, |_| false)
    }

    #[test]
    fn same_column_hits_collapse() {
        // 4 ms per px: 1000, 1001 and 1003 share column 250; 1010 is column 252.
        let got = marks(&[1000.0, 1001.0, 1003.0, 1010.0], &[Some(40), Some(90), Some(60), Some(50)], &[false, true, false, false], 4.0);
        assert_eq!(got.len(), 2);
        assert_eq!((got[0].ms, got[0].volume, got[0].selected), (1001.0, Some(90), true), "the loudest stands for the column, selected if any is");
        assert_eq!((got[1].ms, got[1].volume, got[1].selected), (1010.0, Some(50), false));
    }

    #[test]
    fn collapsed_column_uses_loudest_and_any_selected() {
        // Muted (None) counts lowest; a tie goes to the later hit.
        let got = marks(&[0.0, 1.0, 2.0], &[None, Some(70), Some(70)], &[true, false, false], 10.0);
        assert_eq!(got.len(), 1);
        assert_eq!((got[0].ms, got[0].volume, got[0].selected), (2.0, Some(70), true));
        let problems = column_marks(&[0.0, 1.0], &[Some(10), Some(5)], &[false, false], &[], 0..2, 10.0, |ms| ms == 1.0);
        assert!(problems[0].problem, "a problem on any member marks the column");
    }

    #[test]
    fn collapse_is_stable_while_scrolling() {
        // Columns come from absolute time, so the grouping cannot depend on where the view starts.
        let hits = [999.0, 1000.0, 1003.9, 1004.0];
        let a = marks(&hits, &[Some(1); 4], &[false; 4], 4.0);
        assert_eq!(a.iter().map(|m| m.ms).collect::<Vec<_>>(), vec![999.0, 1003.9, 1004.0]);
    }

    #[test]
    fn cotimed_hits_in_merged_drum_row_draw_once() {
        let got = marks(&[500.0, 500.0], &[Some(30), Some(80)], &[false, false], 0.5);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].volume, Some(80));
    }

    #[test]
    fn collapse_never_hides_a_lone_hit() {
        let hits = [0.0, 100.0, 200.0, 300.0];
        assert_eq!(marks(&hits, &[Some(50); 4], &[false; 4], 4.0).len(), 4);
    }

    #[test]
    fn diamond_mesh_matches_shapes_at_three_zooms() {
        // Hits far enough apart never collapse; each must keep its exact diamond corners.
        for ms_per_px in [0.5_f64, 4.0, 40.0] {
            let hits: Vec<f64> = (0..5).map(|i| f64::from(i) * 200.0 * ms_per_px).collect();
            let got = marks(&hits, &[Some(70); 5], &[false; 5], ms_per_px);
            assert_eq!(got.len(), hits.len(), "no collapse at {ms_per_px} ms/px");
            let mut batch = DiamondBatch::with_capacity(5);
            let (r, h, y) = (9.0_f32, 7.0_f32, 50.0_f32);
            for m in &got {
                batch.push((m.ms / ms_per_px) as f32, y, r, h, Color32::RED, Stroke::NONE);
            }
            let corners = batch.fill_positions();
            for (i, m) in got.iter().enumerate() {
                let x = (m.ms / ms_per_px) as f32;
                let want = [Pos2::new(x, y - h), Pos2::new(x + r, y), Pos2::new(x, y + h), Pos2::new(x - r, y)];
                assert_eq!(&corners[i * 4..i * 4 + 4], &want, "diamond {i} at {ms_per_px} ms/px");
            }
        }
    }

    #[test]
    fn merge_underline_stays_clamped_inside_row_bounds_at_every_height() {
        for row_h in [20.0_f32, 24.0, 30.0, 65.0] {
            let top = 100.0_f32;
            let mid = top + row_h / 2.0;
            for ms_per_px in [200.0, 5.0, 1.0, 0.05] {
                let (_, diamond_h) = diamond_size(ms_per_px, row_h);
                let (y0, y1) = super::merge_underline_y_range(top, row_h, mid, diamond_h);
                assert!(y0 >= top, "y0 {y0} < top {top} (row_h={row_h})");
                assert!(y1 <= top + row_h, "y1 {y1} > bottom {} (row_h={row_h})", top + row_h);
                assert!((y1 - y0 - 2.0).abs() < 1e-4, "expected 2 px height, got {}", y1 - y0);
            }
        }
    }

    /// The volume meter shows under spaced notes, and hides on crowded or too-small notes (kittest map).
    #[test]
    fn kittest_volume_meter_follows_zoom_and_lane_height_thresholds() {
        use crate::smoke_tests::{build_harness, copy_synthetic_multi_diff, open_copied_map};
        let scratch = dawsu_test_support::Scratch::new("kittest-volume-meter");
        let (source, _) = copy_synthetic_multi_diff(&scratch);
        let mut harness = build_harness(&scratch);
        open_copied_map(&mut harness, source);
        let mut row = harness.state().lanes.rows.iter().find(|r| !r.hits_ms.is_empty() && !r.muted).expect("unmuted lane with hits").clone();
        let empty = std::collections::HashSet::new();
        let meters = |row: &crate::timeline::Row, gap_ms: f64, row_h: f32| {
            let mut row = row.clone();
            row.hits_ms = (0..4).map(|i| 1000.0 + f64::from(i) * gap_ms).collect();
            row.volumes = vec![Some(72); 4];
            row.selected = vec![false; 4];
            row.hit_colors = vec![None; 4];
            let view = crate::timeline::View { start_ms: 900.0, ms_per_px: 1.0, ..Default::default() };
            let mut bars = Vec::new();
            let mut batch = DiamondBatch::with_capacity(8);
            super::paint_row_hits(
                &mut batch,
                &mut bars,
                &mut Vec::new(),
                &row,
                &view,
                200.0,
                2000.0,
                100.0 + row_h / 2.0,
                100.0,
                row_h,
                &empty,
                None,
                super::HitLighting::default(),
            );
            bars
        };
        let spaced = meters(&row, 40.0, 30.0);
        assert_eq!(spaced.len(), 4, "spaced notes each show a meter");
        assert!(spaced.iter().all(|&(_, bottom, top, vol)| vol == 72 && bottom <= top + 30.0), "the meter carries the exact volume and stays in the lane");
        assert!(meters(&row, 10.0, 30.0).is_empty(), "notes 10 px apart are too crowded for a meter");
        assert!(meters(&row, 40.0, 14.0).is_empty(), "a short lane makes notes too small to read a meter");
        row.muted = true;
        assert!(meters(&row, 40.0, 30.0).is_empty(), "a muted lane shows no meter");
    }

    /// Note colors screenshots (Volume and Lane color) on a copy of a showcase map. Off unless
    /// `DAWSU_NOTE_SHOTS` names the showcase map folder and `DAWSU_NOTE_SHOTS_OUT` the PNG folder.
    #[test]
    fn render_note_colors_shots() {
        let (Some(map_dir), Some(out)) = (std::env::var_os("DAWSU_NOTE_SHOTS"), std::env::var_os("DAWSU_NOTE_SHOTS_OUT")) else { return };
        let _guard = crate::smoke_tests::warp_snapshot_guard();
        let scratch = dawsu_test_support::Scratch::new("note-colors-shots");
        let copy = scratch.path("map");
        std::fs::create_dir_all(&copy).unwrap();
        let mut osu = None;
        for entry in std::fs::read_dir(&map_dir).unwrap().flatten() {
            let target = copy.join(entry.file_name());
            std::fs::copy(entry.path(), &target).unwrap();
            if target.extension().is_some_and(|e| e == "osu") {
                osu = Some(target);
            }
        }
        let root = crate::mockups::harness::DataRoot::create();
        let mut harness = crate::mockups::harness::build(&root, eframe::egui::vec2(1600.0, 900.0), None);
        crate::smoke_tests::open_copied_map(&mut harness, osu.expect("a .osu in the showcase folder"));
        crate::smoke_tests::settle_jobs(&mut harness, "showcase open");
        // Give the lanes with hits their own colors, so the Lane color shot shows them.
        let palette = ["#ff5a52", "#3cc4d8", "#9be37a", "#a67cff", "#ffcc4d"];
        let rows: Vec<String> = harness.state().lanes.rows.iter().filter(|r| !r.hits_ms.is_empty()).map(|r| r.colour_key.clone()).collect();
        for (i, key) in rows.into_iter().enumerate() {
            let native = harness.state_mut();
            crate::color_popover::set_lanes_color(&mut native.app, &mut native.drums, native.scene.as_ref(), &[key], Some(palette[i % palette.len()]));
        }
        harness.run_steps(5);
        let start = std::env::var("DAWSU_NOTE_SHOTS_START").ok().and_then(|s| s.parse().ok()).unwrap_or(30_000.0);
        let out = std::path::PathBuf::from(out);
        for (mode, name) in [(crate::event_color::NoteColors::Volume, "note-colors-volume.png"), (crate::event_color::NoteColors::Lane, "note-colors-lane.png")]
        {
            crate::event_color::set_note_colors(&root.0, mode).unwrap();
            harness.state_mut().view.start_ms = start;
            harness.state_mut().view.ms_per_px = 3.0;
            harness.run_steps(5);
            crate::mockups::harness::render_png(&mut harness, &out.join(name));
        }
    }

    #[test]
    fn playhead_hit_lighting_peaks_decays_and_honors_reduced_motion() {
        assert_eq!(super::hit_light_intensity(1000.0, 1000.0, false, false), 0.0, "never lights while stopped");
        assert_eq!(super::hit_light_intensity(980.0, 1000.0, true, false), 0.0, "not yet reached");
        assert!((super::hit_light_intensity(1000.0, 1000.0, true, false) - 1.0).abs() < 1e-6, "peaks when playhead hits");
        assert!(super::hit_light_intensity(1080.0, 1000.0, true, false) > 0.2, "smooth fade while decaying");
        assert_eq!(super::hit_light_intensity(1161.0, 1000.0, true, false), 0.0, "off after fade window");
        assert_eq!(super::hit_light_intensity(1040.0, 1000.0, true, true), 0.55, "reduced motion uses steady pulse");
        assert_eq!(super::hit_light_intensity(1100.0, 1000.0, true, true), 0.0, "reduced motion has no long tail");

        assert_eq!(super::note_light_intensity(1000.0, 1000.0, 1200.0, false, false), 0.0);
        assert!((super::note_light_intensity(1000.0, 1000.0, 1200.0, true, false) - 1.0).abs() < 1e-6);
        assert!(super::note_light_intensity(1150.0, 1000.0, 1200.0, true, false) >= 0.7);
        assert!(super::note_light_intensity(1260.0, 1000.0, 1200.0, true, false) > 0.0);
        assert_eq!(super::note_light_intensity(1210.0, 1000.0, 1200.0, true, true), 0.0, "reduced motion disables tail fade");

        let base = Color32::from_rgb(100, 120, 200);
        let lit = super::brighten_for_hit(base, 1.0);
        assert!(lit.r() > base.r() && lit.g() > base.g() && lit.b() > base.b());
    }
}

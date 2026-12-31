use super::{Mark, column_marks_with_merges, diamond_size, mark_strokes};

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
fn diamonds_keep_their_ratio_at_every_lane_height() {
    for row_h in [20.0, 24.0, 30.0, 65.0] {
        let (rx, ry) = diamond_size(row_h);
        assert_eq!(rx, ry, "square on a {row_h} px lane");
        assert!(ry <= row_h / 2.0 - 1.0, "fits the lane");
    }
    assert_eq!(diamond_size(30.0), (10.0, 10.0));
}
use crate::timeline_paint::DiamondBatch;
use eframe::egui::{Color32, Pos2, Stroke};

fn marks(hits: &[f64], vols: &[Option<i32>], sel: &[bool], ms_per_px: f64) -> Vec<Mark> {
    column_marks_with_merges(hits, vols, sel, &[], 0..hits.len(), ms_per_px, |_| false, |_| false, false)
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
    let problems = column_marks_with_merges(&[0.0, 1.0], &[Some(10), Some(5)], &[false; 2], &[], 0..2, 10.0, |ms| ms == 1.0, |_| false, false);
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
        let (_, diamond_h) = diamond_size(row_h);
        let (y0, y1) = super::merge_underline_y_range(top, row_h, mid, diamond_h);
        assert!(y0 >= top, "y0 {y0} < top {top} (row_h={row_h})");
        assert!(y1 <= top + row_h, "y1 {y1} > bottom {} (row_h={row_h})", top + row_h);
        assert!((y1 - y0 - 2.0).abs() < 1e-4, "expected 2 px height, got {}", y1 - y0);
    }
}

/// The volume meter shows under spaced notes, and hides on crowded or too-small notes.
#[test]
fn volume_meter_follows_zoom_and_lane_height_thresholds() {
    let scratch = dawsu_test_support::Scratch::new("lane-meter-spacing");
    crate::event_color::set_note_colors(&scratch.path(""), crate::event_color::NoteColors::Lane).unwrap();
    let mut row = crate::inspector::tests::row("Clap", "Soft", &[Some(72); 4], &[false; 4]);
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
    for height in [20., 22., 24., 28.] {
        assert!(meters(&row, 40., height).is_empty(), "the meter would cover the lower tip at {height} px");
    }
    assert!(meters(&row, 40.0, 14.0).is_empty(), "a short lane makes notes too small to read a meter");
    row.muted = true;
    assert!(meters(&row, 40.0, 30.0).is_empty(), "a muted lane shows no meter");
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

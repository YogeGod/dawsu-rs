use super::*;

#[test]
fn editor_grid_matches_drum_editor_line_weights_and_custom_ink() {
    use crate::schemes::{ColorConfig, hex_to_hsb, native_palette};
    let p = editor_palette(&native_palette(&ColorConfig::default()));
    assert_eq!(p.grid_bg, Color32::from_rgb(35, 38, 40));
    assert_eq!(p.grid_sub, Color32::from_rgb(57, 60, 61));
    assert_eq!(p.grid_beat, Color32::from_rgb(101, 103, 104));
    assert_eq!(p.grid_bar, Color32::from_rgb(138, 140, 141));
    assert_eq!(p.active_row, Color32::from_rgb(90, 92, 93));
    let mut cfg = ColorConfig::default();
    cfg.rows.insert("gridBg".into(), hex_to_hsb("#bbbbbb"));
    let light = editor_palette(&native_palette(&cfg));
    assert_eq!(light.grid_sub, Color32::from_gray(194));
    assert_eq!(light.grid_beat, Color32::from_gray(207));
    assert_eq!(light.grid_bar, Color32::from_gray(219));
    cfg.rows.insert("gridLines".into(), hex_to_hsb("#555555"));
    let custom = editor_palette(&native_palette(&cfg));
    assert_eq!(custom.grid_bg.blend(custom.grid_sub), Color32::from_gray(168));
    for row in [custom.grid_bg, custom.active_row, custom.alternate_row] {
        let sub = row.blend(custom.grid_sub);
        assert!(custom.grid_beat.r() < sub.r() && sub.r() < row.r(), "dark subdivisions must stay between the beat and the row: {sub:?} on {row:?}");
    }
    assert_eq!(custom.grid_beat, Color32::from_gray(126));
    assert_eq!(custom.grid_bar, Color32::from_gray(91));
    assert!(custom.active_row.r() < custom.grid_bg.r());
    assert_eq!(custom.song_grid_beat, native_palette(&cfg).song_grid_beat);
}

#[test]
fn design_c_grid_keeps_beat_hierarchy_and_dense_snap_positions() {
    let p = crate::theme::DARK;
    let quiet = editor_palette(&p);
    assert!(quiet.grid_bg.r() < quiet.grid_sub.r() && quiet.grid_sub.r() < quiet.grid_beat.r() && quiet.grid_beat.r() < quiet.grid_bar.r());
    assert!(quiet.grid_sub.is_opaque() && quiet.grid_beat.is_opaque() && quiet.grid_bar.is_opaque());
    assert_eq!(quiet.song_grid_bar, p.song_grid_bar);
    let grid = spec(vec![(0., 500., 4)]);
    let dense = lane_marks(&grid, 0., 8000., 0.04);
    let bars: Vec<_> = dense.iter().filter(|m| m.kind == Kind::Bar).map(|m| m.x).collect();
    assert_eq!(bars, [0., 80., 160., 240.]); // the right edge belongs to the next viewport
}

fn spec(sections: Vec<(f64, f64, u32)>) -> Spec {
    Spec { sections, ..Spec::default() }
}

#[test]
fn stable_ticks_use_the_lowest_denominator() {
    let reduced: Vec<_> = (0..=12).map(|i| reduced_divisor(i, 12)).collect();
    assert_eq!(reduced, [1, 12, 6, 4, 3, 12, 2, 12, 3, 4, 6, 12, 1]);
    assert_eq!(stable_tick_color(1), Color32::WHITE);
    for d in [5, 7, 8, 9] {
        assert_eq!(stable_tick_color(d), Color32::from_rgb(255, 227, 76));
    }
    assert_eq!(stable_tick_color(12), Color32::from_rgb(171, 171, 186));
}

#[test]
fn long_snaps_are_visible_across_bars_zoom_and_tempo_changes() {
    let mut s = Spec { snap_grid: true, beats: 8, divisor: 1, ..spec(vec![(0., 500., 4), (6500., 250., 3)]) };
    let positions = |s: &Spec, zoom| marks(s, 0., 9000., zoom, true).into_iter().filter(|m| m.kind == Kind::LongSnap).map(|m| m.x).collect::<Vec<_>>();
    assert_eq!(positions(&s, 0.1), [0., 400., 650., 850.]);
    let bars: Vec<_> = marks(&s, 0., 6500., 0.1, true).into_iter().filter_map(|m| m.label).collect();
    assert_eq!(bars, [1, 2, 3, 4]);
    s.beats = 3;
    // Zooming down to bars must not hide every off-bar snap.
    assert_eq!(positions(&s, 0.02), [0., 30., 60., 90., 120., 130., 145., 160., 175.]);
    s.snap_grid = false;
    assert!(positions(&s, 0.1).is_empty());
}

/// 120 BPM 4/4 from 0 at 0.2 px/ms: a beat is 100 px, so every beat is drawn and every bar
/// numbered; bar 2 starts at 2000 ms, 400 px in.
#[test]
fn beats_and_numbered_bars() {
    let m = marks(&spec(vec![(0.0, 500.0, 4)]), 0.0, 2100.0, 0.2, true);
    let kinds: Vec<_> = m.iter().map(|m| (m.x, m.kind, m.label)).collect();
    assert_eq!(
        kinds,
        vec![(0.0, Kind::Bar, Some(1)), (100.0, Kind::Beat, None), (200.0, Kind::Beat, None), (300.0, Kind::Beat, None), (400.0, Kind::Bar, Some(2)),]
    );
}

/// Zoomed far out (a bar under 24 px) only bars are drawn, doubled until they span 28 px;
/// numbers go on bars doubled until 60 px.
#[test]
fn far_out_thins_bars_musically() {
    // A bar is 2000 ms; at 0.005 px/ms it is 10 px: stride 4 bars (40 px), numbers every 8 bars.
    let m = marks(&spec(vec![(0.0, 500.0, 4)]), 0.0, 64_000.0, 0.005, true);
    assert!(m.iter().all(|m| m.kind == Kind::Bar));
    assert_eq!(m.iter().map(|m| m.x).collect::<Vec<_>>(), vec![0.0, 40.0, 80.0, 120.0, 160.0, 200.0, 240.0, 280.0]);
    assert_eq!(m.iter().filter_map(|m| m.label).collect::<Vec<_>>(), vec![1, 9, 17, 25]);
}

/// Snap on Grid at 1/4: three coloured quarter steps between beats, the half step taller.
#[test]
fn snap_steps_between_beats() {
    let s = Spec { snap_grid: true, beats: 1, divisor: 4, ..spec(vec![(0.0, 500.0, 4)]) };
    let subs: Vec<_> = marks(&s, 0.0, 499.0, 0.2, true)
        .into_iter()
        .filter_map(|m| match m.kind {
            Kind::Sub(d) => Some((m.x, d)),
            _ => None,
        })
        .collect();
    assert_eq!(subs, vec![(25.0, 4), (50.0, 2), (75.0, 4)]);
    assert_eq!((snap_tick_height(2), snap_tick_height(4), snap_colour(2)), (9.0, 7.0, Color32::from_rgb(0xed, 0x11, 0x21)));
}

/// A 3-minute 180 BPM song over 1000 px (the Overview at 1x): the ruler and the lane grid both
/// draw marks, left to right, inside the window, at least 24 px apart; numbered bars at least
/// 60 px apart.
#[test]
fn whole_song_over_1000_px_keeps_sane_spacing() {
    let s = spec(vec![(0.0, 60_000.0 / 180.0, 4)]);
    let (end, width) = (180_000.0, 1000.0);
    for ruler in [true, false] {
        let m = marks(&s, 0.0, end, width / end, ruler);
        assert!(m.len() >= 10, "ruler {ruler}: {} marks", m.len());
        assert!(m.iter().all(|m| (0.0..=width as f32 + 0.5).contains(&m.x)), "ruler {ruler}: inside the window");
        for pair in m.windows(2) {
            assert!(pair[1].x - pair[0].x >= 24.0, "ruler {ruler}: {:?} then {:?}", pair[0], pair[1]);
        }
        let labels: Vec<f32> = m.iter().filter(|m| m.label.is_some()).map(|m| m.x).collect();
        assert!(!ruler || labels.len() >= 2, "the ruler numbers bars");
        assert!(labels.windows(2).all(|w| w[1] - w[0] >= 60.0), "ruler {ruler}: labels {labels:?}");
    }
}

/// A second tempo section starts its own bar count; a bar too close to it is not numbered.
#[test]
fn sections_number_on_and_leave_room() {
    // Bar 1 at 0, bar 2 at 2000; the section at 2050 starts bar 3. Bar 2 has 10 px of room.
    let m = marks(&spec(vec![(0.0, 500.0, 4), (2050.0, 500.0, 4)]), 0.0, 4200.0, 0.2, true);
    let labels: Vec<_> = m.iter().filter_map(|m| m.label.map(|l| (m.x, l))).collect();
    assert_eq!(labels, vec![(0.0, 1), (410.0, 3), (810.0, 4)]);
    assert_eq!(reduced_divisor(6, 8), 4);
    assert_eq!(reduced_divisor(-3, 4), 4);
}

#[test]
fn extreme_timing_points_keep_grid_work_proportional_to_pixels() {
    for beat in [0.0001, 1e-13, 1e-25, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let mut s = spec(vec![(0., beat, 4), (90000., 500., 4)]);
        s.editor_bars.push((0., beat, 4, 1));
        let m = marks(&s, 0., 180000., 1000. / 180000., true);
        assert!(m.len() <= 80, "{} marks", m.len());
        assert!(m.iter().all(|mark| mark.x.is_finite()));
        assert!(m.iter().any(|mark| mark.x >= 500.));
    }
}

#[test]
fn t12_extreme_map_uses_bounded_editor_beats_and_preserves_source() {
    let scratch = dawsu_test_support::Scratch::new("extreme-grid");
    let path = scratch.path("extreme.osu");
    for (raw, expected) in [("1e-13", 6.), ("100000", 60_000.), ("500", 500.)] {
        let source = format!("osu file format v14\n[General]\nMode: 0\n[TimingPoints]\n0,{raw},4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n");
        std::fs::write(&path, &source).unwrap();
        let doc = Document::read(&path).unwrap();
        assert_eq!(doc.file.to_bytes(), source.as_bytes());
        let spec = Spec::of(&doc);
        assert_eq!(spec.sections[0].1, expected);
        let now = std::time::Instant::now();
        let result = marks(&spec, 0., 180000., 1000. / 180000., true);
        eprintln!("{raw}: {} marks in {:?}", result.len(), now.elapsed());
        assert!(!result.is_empty() && result.len() <= 80);
        assert!(result.iter().all(|m| m.x.is_finite()));
    }
}

#[test]
fn merged_problem_bands_collapses_overlapping_ranges_and_ignores_non_finite() {
    let bands = merged_problem_bands(vec![100.0, f32::NAN, 104.0, 108.0, 200.0, f32::INFINITY], 4.5);
    assert_eq!(bands, vec![(95.5, 112.5), (195.5, 204.5)]);
    assert!(merged_problem_bands(vec![], 4.5).is_empty());
}

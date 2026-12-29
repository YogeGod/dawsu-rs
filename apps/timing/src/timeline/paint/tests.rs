use super::*;

#[test]
fn overview_pan_and_independent_gains_only_replace_affected_textures() {
    let mut session = Session::silent(std::env::temp_dir().join(format!("dawsu-gain-{}-{:?}", std::process::id(), std::thread::current().id())));
    session.demo();
    let doc = session.song.as_ref().unwrap();
    let ctx = egui::Context::default();
    let mut output = ctx.run_ui(Default::default(), |ui| {
        let mut cache = Cache::default();
        let area = Area::new(Rect::from_min_size(Pos2::ZERO, vec2(424., 400.)));
        cache.prepare(ui, area, doc, 0, false);
        cache.set_gains(1., 1.);
        let over = usize::MAX;
        let paint = |cache: &mut Cache, start| cache.wave(ui.painter(), doc, area.overview, over, start, start + 1000.);
        paint(&mut cache, 0.);
        let original = cache.waves[&over].id();
        cache.wave(ui.painter(), doc, area.lane(0), 0, 0., 500.);
        let row = cache.waves[&0].id();
        paint(&mut cache, 0.);
        assert_eq!(cache.waves[&over].id(), original);
        paint(&mut cache, 500.);
        assert_ne!(cache.waves[&over].id(), original);
        cache.set_gains(1., 2.);
        assert!(!cache.waves.contains_key(&over));
        assert_eq!(cache.waves[&0].id(), row);
        paint(&mut cache, 500.);
        cache.set_gains(4., 2.);
        assert!(cache.waves.contains_key(&over));
        assert!(!cache.waves.contains_key(&0));
    });
    output.textures_delta.clear();
}

#[test]
fn focused_overview_clips_windows_and_carries_only_the_active_tempo() {
    use dawsu_timing_session::Line;
    let span = Span { start: 2000., end: 3000. };
    assert_eq!(span.clip(100., 2000.), None);
    assert_eq!(span.clip(3100., 4000.), None);
    assert_eq!(span.clip(2600., 1700.), Some((2000., 2600.)));
    assert!(!span.contains(1999.));
    assert!(span.contains(3000.));
    let lines = [Line::new(0., 100., 4), Line::new(1500., 500., 4), Line::new(2250., 400., 4), Line::new(3100., 200., 4)];
    let trace = Trace::focused(&lines, span, 800);
    assert_eq!((trace.low, trace.high), (120., 150.));
    assert_eq!(trace.columns.len(), 2);
    assert_eq!(trace.columns[0].x, 0.);
    assert!(!trace.columns[0].marker);
    assert_eq!(trace.columns[1].x, 0.25);
    assert!(trace.columns[1].marker);
}

#[test]
fn display_gain_scales_signed_peaks_and_rms_without_lifting_silence() {
    let mut cols = [wave::Column::default(), wave::Column { min: -0.75, max: 0.25, rms: 0.125, ..Default::default() }];
    amplify(&mut cols, 2.);
    assert_eq!(cols[0], wave::Column::default());
    assert_eq!((cols[1].min, cols[1].max, cols[1].rms), (-1., 0.5, 0.25));
    amplify(&mut cols, 0.25);
    assert_eq!((cols[1].min, cols[1].max, cols[1].rms), (-0.25, 0.125, 0.0625));
}

#[test]
fn paused_boundary_highlights_the_edit_beat_without_moving_the_cursor() {
    let mut session = Session::silent(std::env::temp_dir().join(format!("dawsu-focus-{}-{:?}", std::process::id(), std::thread::current().id())));
    session.demo();
    let doc = session.song.as_ref().unwrap();
    let grid = Grid::new([500., 2500., 4500., 6500., 8500.], doc.duration_ms);
    let paused = focus(&grid, doc, 6499., false);
    assert_eq!(paused.cursor, grid.index(6499.));
    assert_ne!(paused.cursor, paused.active);
    assert_eq!(paused.active, grid.index(6500.));
    assert_eq!(paused.beat.unwrap().time_ms, 6500.);
    let playing = focus(&grid, doc, 6499., true);
    assert_eq!(playing.active, paused.cursor);
    assert_eq!(playing.beat.unwrap().time_ms, 6000.);
    assert!(show_scope(paused.beat, false, false));
    assert!(!show_scope(None, false, false));
    assert!(!show_scope(paused.beat, true, false));
    assert!(!show_scope(paused.beat, false, true));
}

#[test]
fn tempo_columns_keep_subpixel_extremes_and_exit_at_the_final_rate() {
    let trace = Trace::project([(0., 120.), (51., 160.), (52., 80.), (53., 130.), (54., 115.)], 100., 10);
    assert_eq!(trace.columns.len(), 2);
    let col = &trace.columns[1];
    assert_eq!((col.lo, col.hi, col.last), (80., 160., 115.));
    assert!((col.x - 0.51).abs() < 1e-6);
    assert_eq!(trace.height(160.), 1.);
    assert_eq!(trace.height(80.), 0.);
}

#[test]
fn tempo_projection_uses_only_the_last_preroll_change_and_ignores_the_tail() {
    let trace = Trace::project([(-500., 180.), (-10., 110.), (1001., 200.)], 1000., 400);
    assert_eq!(trace.columns.len(), 1);
    assert_eq!(trace.columns[0].x, 0.);
    assert_eq!(trace.height(110.), 0.5);
    assert_eq!(trace.labels.len(), 1);
    assert!(Trace::project([], 1000., 400).columns.is_empty());
}

#[test]
fn every_zoom_level_maps_ruler_marks_back_to_their_actual_times() {
    for zoom in [1, 2, 4, 8, 16] {
        let mut grid = Grid::new([0., 1800., 2600., 4700.], 4700.);
        grid.zoom(zoom, 1832., 0.35);
        let row = grid.row(grid.index(1832.));
        let rect = Rect::from_min_size(pos2(112., 0.), vec2(740., 28.));
        let ticks = ruler_ticks(row, rect);
        assert!((3..=12).contains(&ticks.len()));
        for (x, ms) in ticks {
            assert!(rect.x_range().contains(x));
            assert!((row.time(fraction(rect, x)) - ms).abs() < 0.001);
        }
    }
}

#[test]
fn irregular_ruler_prefers_hover_then_visible_playhead_then_top() {
    let grid = Grid::new([0., 2000., 2500., 4500., 6500.], 6500.);
    let visible = 1..4;
    let active = grid.index(3000.);
    assert_eq!(ruler_row(visible.clone(), active, None), 2);
    assert_eq!(ruler_row(visible.clone(), active, Some(2)), 3);
    assert_eq!(ruler_row(visible.clone(), active, Some(0)), 1);
    assert_eq!(ruler_row(visible.clone(), 0, None), 1);
    assert_eq!(ruler_row(visible, 4, None), 1);
}

#[test]
fn overview_height_change_replaces_the_cached_wave() {
    let mut session = Session::silent(std::env::temp_dir().join(format!("dawsu-ruler-{}-{:?}", std::process::id(), std::thread::current().id())));
    session.demo();
    let doc = session.song.as_ref().unwrap();
    let mut cache = Cache::default();
    let ctx = egui::Context::default();
    let mut output = ctx.run_ui(Default::default(), |ui| {
        let area = Area::new(Rect::from_min_size(Pos2::ZERO, vec2(424., 400.)));
        cache.prepare(ui, area, doc, 0, false);
        for height in [24, 40] {
            let rect = Rect::from_min_size(Pos2::ZERO, vec2(400., height as f32));
            cache.wave(ui.painter(), doc, rect, usize::MAX, 0., doc.duration_ms);
            assert_eq!(cache.waves[&usize::MAX].size(), [400, height]);
        }
        cache.wave(ui.painter(), doc, area.lane(0), 0, 0., 500.);
        cache.prepare(ui, area, doc, 0, false);
        assert_eq!(cache.waves.len(), 2);
        cache.prepare(ui, area, doc, 0, true);
        assert!(cache.waves.is_empty());
    });
    output.textures_delta.clear();
}

#[test]
fn signed_contours_join_between_samples_without_filling_to_zero_or_crossing_silence() {
    let sample = |v: f32| wave::Column { min: v, max: v, rms: v.abs(), tint: None, onset: false };
    let image = raster(&[sample(0.9), sample(0.2), sample(0.), sample(-0.7)], 32, false);
    let painted = |x, y| image[(x, y)] != C::TRANSPARENT;
    assert!((0..16).any(|y| painted(0, y) && painted(1, y)));
    assert!((16..32).all(|y| !painted(0, y) && !painted(1, y)));
    assert!((0..32).all(|y| !painted(2, y)));
    assert!((0..16).all(|y| !painted(3, y)));
    assert!((16..32).any(|y| painted(3, y)));
}

#[test]
fn faint_attack_has_a_local_cap_but_silent_columns_stay_empty() {
    let hit = |v| wave::Column { min: 0., max: v, rms: v, tint: Some((crate::theme::BASS, 1.)), onset: true };
    let image = raster(&[hit(0.), hit(0.0001), hit(0.)], 26, false);
    assert!((0..26).all(|y| image[(0, y)] == C::TRANSPARENT && image[(2, y)] == C::TRANSPARENT));
    assert!((0..26).any(|y| image[(1, y)].b() > 200));
    assert!((0..26).any(|y| image[(1, y)].r().saturating_sub(image[(1, y)].b()) > 50));
    assert!((0..26).filter(|&y| image[(1, y)] != C::TRANSPARENT).count() <= 4);
}

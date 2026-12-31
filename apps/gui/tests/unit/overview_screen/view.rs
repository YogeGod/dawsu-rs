use super::*;

#[test]
fn mapping_round_trips_and_zoom_keeps_the_centre() {
    let mut view = View::default();
    view.set_zoom(8.0);
    assert!((view.scroll - (0.5 - 1.0 / 16.0)).abs() < 1e-9, "zoom keeps the centre: {view:?}");
    let m = view.mapping(100.0, 1024.0, 10_000.0);
    for ms in [4400.0, 5000.0, 5600.0] {
        assert!((m.ms_at(m.x_of(ms)) - ms).abs() < 0.01, "{ms}");
    }
    assert!((m.x_of(5000.0) - (100.0 + 512.0)).abs() < 1e-3);
    assert!(!m.shows(1000.0));
    assert!((view.span() - 0.125).abs() < 1e-9);
}

#[test]
fn editor_view_is_the_same_mapping_at_every_zoom_and_scroll() {
    let mut proxy = crate::timeline::View::default();
    for tenth in 10..=80 {
        for step in 0..=10 {
            let zoom = tenth as f32 / 10.0;
            let view = View { zoom, scroll: f64::from(step) / 10.0 * (1.0 - 1.0 / f64::from(zoom)) };
            let m = view.mapping(220.0, 1000.0, 120_000.0);
            editor_view(&m, &mut proxy);
            for ms in [0.0, 1234.5, 60_000.0, 119_999.0] {
                assert!((220.0 + proxy.x_of(ms) - m.x_of(ms)).abs() < 0.01, "zoom {zoom} step {step} at {ms}");
            }
        }
    }
}

#[test]
fn zoom_to_keeps_the_anchor_and_the_limits() {
    let mut view = View::default();
    // 4x around 30 s at 250 px of a 1000 px lane of a 120 s song.
    view.zoom_to(30.0, 30_000.0, 250.0, 1000.0, 120_000.0);
    assert!((view.zoom - 4.0).abs() < 1e-4);
    assert!((view.mapping(0.0, 1000.0, 120_000.0).x_of(30_000.0) - 250.0).abs() < 0.01);
    view.zoom_to(1.0, 30_000.0, 250.0, 1000.0, 120_000.0);
    assert_eq!(view.zoom, MAX_ZOOM);
    assert!((view.mapping(0.0, 1000.0, 120_000.0).x_of(30_000.0) - 250.0).abs() < 0.01, "the anchor stays at the 8x limit");
    view.zoom_to(1000.0, 30_000.0, 250.0, 1000.0, 120_000.0);
    assert_eq!((view.zoom, view.scroll), (MIN_ZOOM, 0.0));
    view.scroll_to_ms(1e9, 120_000.0);
    assert_eq!(view.scroll, 0.0, "at 1x nothing scrolls");
}

#[test]
fn zooming_at_the_pointer_keeps_the_time_under_it() {
    let duration = 240_000.0;
    for (at, start) in [(0.0, 1.0), (0.3, 2.5), (0.77, 4.0), (1.0, 1.7)] {
        let mut view = View { zoom: start, scroll: 0.35 * (1.0 - 1.0 / f64::from(start)) };
        for factor in [1.2, 1.2, 1.0 / 1.2, 1.2] {
            let width = 1140.0;
            let before = view.mapping(460.0, width, duration);
            let x = 460.0 + width * at as f32;
            let ms = before.ms_at(x);
            view.zoom_at(factor, at);
            let moved = (view.mapping(460.0, width, duration).x_of(ms) - x).abs();
            assert!(moved < 1.0, "{at} from {start}x: {moved} px");
        }
        view.zoom_at(100.0, at);
        assert_eq!(view.zoom, MAX_ZOOM);
        view.zoom_at(0.0001, at);
        assert_eq!((view.zoom, view.scroll), (MIN_ZOOM, 0.0));
    }
}

#[test]
fn centring_keeps_the_zoom() {
    let mut view = View::around(0.0, 5_000.0, 60_000.0);
    let zoom = view.zoom;
    for ms in [30_000.0, 31_000.0, 12_000.0, 59_000.0] {
        view = view.centred(ms, 60_000.0);
        assert_eq!(view.zoom, zoom, "going through the differences never zooms out");
        let (start, end) = view.mapping(0.0, 1000.0, 60_000.0).window();
        assert!(start <= ms && ms <= end, "{ms} in {start}..{end}");
    }
}

#[test]
fn around_shows_the_whole_section_with_some_song_beside_it() {
    let duration = 240_000.0;
    let m = View::around(60_000.0, 100_000.0, duration).mapping(0.0, 1000.0, duration);
    assert!(m.x_of(60_000.0) > 20.0 && m.x_of(100_000.0) < 980.0, "{} {}", m.x_of(60_000.0), m.x_of(100_000.0));
    assert!(m.x_of(100_000.0) - m.x_of(60_000.0) > 800.0, "the section fills the view");
    // The ends of the song, a tiny section and the whole song stay inside the limits.
    assert_eq!(View::around(0.0, 40_000.0, duration).scroll, 0.0);
    assert_eq!(View::around(100_000.0, 100_010.0, duration).zoom, MAX_ZOOM);
    assert_eq!(View::around(0.0, duration, duration), View::default());
}

#[test]
fn a_glide_starts_and_ends_where_it_should() {
    let duration = 240_000.0;
    let (from, to) = (View::default(), View { zoom: 6.0, scroll: 0.5 });
    let glide = Glide::new(from, to, 10.0);
    assert!(!glide.at(10.0, duration).1);
    assert!((glide.at(10.0, duration).0.zoom - 1.0).abs() < 1e-5);
    let mut last = 1.0;
    for step in 1..20 {
        let (view, done) = glide.at(10.0 + GLIDE_S * f64::from(step) / 20.0, duration);
        assert!(!done && view.zoom >= last, "it zooms one way");
        last = view.zoom;
    }
    assert_eq!(glide.at(10.0 + GLIDE_S, duration), (to, true));
    assert_eq!(glide.at(10.0, f64::NAN), (to, true), "no song length: no glide");
}

#[test]
fn nearest_visible_and_volume_use_sorted_hits() {
    let hits = [(1000.0, 30), (1500.0, 60), (2000.0, 90)];
    assert_eq!(nearest(&hits, 1490.0, 20.0), Some((1500.0, 60)));
    assert_eq!(nearest(&hits, 1250.0, 20.0), None);
    assert_eq!(visible(&hits, 1000.0, 1500.0).len(), 2);
    assert_eq!(visible(&hits, 2100.0, 3000.0).len(), 0);
    assert_eq!(volume_at(&hits, 999.0), None);
    assert_eq!(volume_at(&hits, 1700.0), Some(60));
    assert_eq!(average_volume(&hits), Some(60));
    assert_eq!(average_volume(&[]), None);
}

#[test]
fn bar_beat_counts_bars_across_red_lines() {
    let sections = [(0.0, 500.0, 4), (3000.0, 400.0, 3)];
    assert_eq!(bar_beat(&sections, 0.0), Some((1, 1)));
    assert_eq!(bar_beat(&sections, 2600.0), Some((2, 2)));
    // 3000 ms is 1.5 bars in: the red line starts bar 3.
    assert_eq!(bar_beat(&sections, 3000.0), Some((3, 1)));
    assert_eq!(bar_beat(&sections, 4300.0), Some((4, 1)));
}

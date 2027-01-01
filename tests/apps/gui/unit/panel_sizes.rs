use super::*;

#[test]
fn panel_sizes_survive_a_restart_an_older_layout_and_a_broken_file() {
    let mut s: PanelSizes = serde_json::from_str(r#"{"inspector":287.0}"#).unwrap();
    assert_eq!(s.overview_height(600.), 45.);
    assert_eq!(s.inspector, 287.);
    s.set(Edge::Overview, false, 120.);
    let d = dawsu_test_support::Scratch::new("overview-size");
    s.write(&d.path("")).unwrap();
    let mut reopened = PanelSizes::read(&d.path(""));
    assert_eq!(reopened.overview_height(240.), 80.);
    assert_eq!(reopened.overview_height(600.), 120.);
    assert_eq!(reopened.volume, VOLUME.2);
    reopened.reset(Edge::Overview, false);
    assert_eq!(reopened.overview_height(600.), 45.);
    // Every panel, not only the Overview.
    {
        let dir = dawsu_test_support::Scratch::new("panel-sizes-roundtrip");
        let s = PanelSizes { inspector: 300.0, side: 320.0, mixer: Some(400.0), volume: 200.0, ..Default::default() };
        s.write(&dir.path("")).unwrap();
        assert_eq!(PanelSizes::read(&dir.path("")), s);
    }
    // Sizes out of range, no numbers at all and a broken file.
    {
        let mut s = PanelSizes::default();
        s.set(Edge::Inspector, false, 10.0);
        s.set(Edge::Side, false, 9_999.0);
        s.set(Edge::Lower, true, 5.0);
        s.set(Edge::Lower, false, 1_000.0);
        assert_eq!((s.inspector, s.side, s.mixer, s.volume), (INSPECTOR.0, SIDE.1, Some(MIXER.0), VOLUME.1));
        let nan = PanelSizes { inspector: f32::NAN, side: f32::INFINITY, mixer: Some(f32::NAN), volume: -3.0, ..Default::default() }.sanitized();
        assert_eq!((nan.inspector, nan.side, nan.mixer, nan.volume), (INSPECTOR.2, SIDE.2, None, VOLUME.0));
        let dir = dawsu_test_support::Scratch::new("panel-sizes-broken");
        std::fs::write(dir.path(FILE), b"{ not json").unwrap();
        assert_eq!(PanelSizes::read(&dir.path("")), PanelSizes::default(), "a broken file falls back to the defaults");
    }
}

#[test]
fn the_panels_leave_room_for_the_timeline_at_every_window_size() {
    let wide = PanelSizes { inspector: INSPECTOR.1, side: SIDE.1, ..Default::default() };
    let sizes = PanelSizes::default();
    for (w, left, right, grid) in [
        (601., 0., 0., 461.),
        (754., 0., 0., 614.),
        (755., 195., 0., 420.),
        (756., 195., 0., 421.),
        (960., 195., 0., 625.),
        (1024., 195., 0., 689.),
        (1091., 195., 0., 756.),
        (1092., 264., 268., 420.),
        (1093., 264., 268., 421.),
        (1920., 264., 268., 1138.),
    ] {
        let layout = sizes.workspace(w, true, true);
        assert_eq!((layout.left, layout.right, layout.grid), (left, right, grid), "{w}");
    }
    assert_eq!(sizes.workspace(960., false, true).right, 195.);
    assert_eq!(sizes.workspace(960., false, false).grid, 820.);
    assert!(wide.workspace(1589., true, true).compact);
    for w in [1590., 1591., 1920.] {
        let layout = wide.workspace(w, true, true);
        assert_eq!((layout.left, layout.right), (440., 480.));
        assert!(layout.grid >= MIN_TIMELINE_W);
    }
    // Volume and Mixer below it.
    {
        let sizes = PanelSizes { mixer: Some(275.), volume: 145., ..Default::default() };
        assert_eq!(sizes.lower_height(true, true, 850., 1920.), 420.);
        assert_eq!(sizes.lower_height(true, false, 800., 960.), 208.);
        assert_eq!(sizes.lower_height(true, false, 800., 601.), 58.);
        assert_eq!(sizes.lower_height(true, true, 800., 601.), 300.);
        assert_eq!(sizes.lower_height(false, true, 850., 1920.), 145.);
        assert_eq!(sizes.lower_height(true, false, 850., 1920.), 275.);
    }
}

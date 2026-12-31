use super::*;

/// The outline went straight across the head and tail circles: it must hold both whole
/// circles with a gap, and its round caps must follow the circles (corner radius = half height).
#[test]
fn the_slider_selection_outline_goes_around_the_head_and_tail_circles() {
    let (left, right, y, radius) = (100.0, 300.0, 50.0, 20.0);
    let (outline, corner) = slider_selection_outline(left, right, y, radius);
    for x in [left, right] {
        let circle = Rect::from_center_size(Pos2::new(x, y), egui::vec2(2.0 * radius, 2.0 * radius));
        assert!(outline.shrink(SELECTION_GAP - 0.01).contains_rect(circle), "{outline:?} holds the circle at {x} with a gap");
    }
    assert!((corner - outline.height() / 2.0).abs() < 0.01, "round caps follow the circles");
    assert!((outline.center().y - y).abs() < 0.01);
}

#[test]
fn point_selection_highlights_only_the_clicked_slider_endpoint_in_yellow() {
    let scratch = dawsu_test_support::Scratch::new("song-obj-point-outline");
    let map = scratch.path("SliderPoint.osu");
    std::fs::write(
        &map,
        concat!(
            "osu file format v14\r\n",
            "[General]\r\nMode:0\r\n",
            "[Metadata]\r\nTitle:Pt\r\nArtist:Test\r\nVersion:Hard\r\n",
            "[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n",
            "[TimingPoints]\r\n0,500,4,2,0,80,1,0\r\n",
            "[HitObjects]\r\n",
            "100,100,500,1,0,0:0:0:0:\r\n",
            "100,100,1000,2,0,L|240:100,1,140\r\n",
        ),
    )
    .unwrap();
    let mut app = Application::with_data_root(scratch.path("data"));
    app.request_open(map);
    while app.is_busy() {
        app.poll();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let song = crate::timeline::song(&app);
    let song_row = Rect::from_min_size(Pos2::new(100.0, 40.0), egui::vec2(600.0, 84.0));
    let lanes = Rect::from_min_size(Pos2::new(100.0, 150.0), egui::vec2(600.0, 200.0));
    let diameter = crate::timeline_ux::song_object_diameter(song_row.height());
    let radii = crate::wave::node_radii(&song.points, diameter);
    let mut view = View { start_ms: 0.0, ms_per_px: 5.0, ..View::default() };

    let render = |app: &Application, view: &View| -> (Vec<f32>, usize) {
        let ctx = egui::Context::default();
        let raw = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 400.0))), ..Default::default() };
        let mut out = ctx.run_ui(raw, |ui| {
            let p = ui.painter();
            let op = p.with_clip_rect(song_row);
            paint_selected_song_objects(p, &op, song_row, lanes, 100.0, 700.0, view, app, &song, &radii, 0..song.points.len(), 0..song.gameplay_spans.len());
        });
        out.textures_delta.clear();
        let mut yellow_circles = Vec::new();
        let mut yellow_stadiums = 0;
        for clipped in &out.shapes {
            match &clipped.shape {
                egui::Shape::Circle(c) if c.stroke.color == SELECTED_OUTLINE => yellow_circles.push(c.center.x),
                egui::Shape::Rect(r) if r.stroke.color == SELECTED_OUTLINE => yellow_stadiums += 1,
                _ => {}
            }
        }
        (yellow_circles, yellow_stadiums)
    };

    // 1. Slider head only (object 1 at 1000 ms).
    app.select_song_object(1, false);
    view.selected_song_points.clear();
    view.selected_song_points.insert((1, 1000));
    assert_eq!(circle_outline_color(&app, &view, "slider", 1, 1000.0), SELECTED_OUTLINE);
    assert_eq!(circle_outline_color(&app, &view, "slider", 1, 1500.0), Color32::WHITE);
    let (circles, stadiums) = render(&app, &view);
    assert_eq!(stadiums, 0, "head-only selection must not paint full-slider stadium outline");
    assert_eq!(circles, vec![100.0 + view.x_of(1000.0)], "only the slider head circle gets the yellow outline");

    // 2. Slider tail only (object 1 at 1500 ms).
    view.selected_song_points.clear();
    view.selected_song_points.insert((1, 1500));
    assert_eq!(circle_outline_color(&app, &view, "slider", 1, 1000.0), Color32::WHITE);
    assert_eq!(circle_outline_color(&app, &view, "slider", 1, 1500.0), SELECTED_OUTLINE);
    let (circles, stadiums) = render(&app, &view);
    assert_eq!(stadiums, 0, "tail-only selection must not paint full-slider stadium outline");
    assert_eq!(circles, vec![100.0 + view.x_of(1500.0)], "only the slider tail circle gets the yellow outline");

    // 3. Whole-slider body selection (no point entries).
    view.selected_song_points.clear();
    let (circles, stadiums) = render(&app, &view);
    assert_eq!(stadiums, 1, "body selection paints the yellow stadium outline");
    assert!(circles.is_empty(), "whole-slider stadium outline skips per-endpoint circle strokes");
}

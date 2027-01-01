use super::*;

#[test]
fn effective_tool_resolves_alt_draw_override_and_every_tool_has_icon() {
    assert_eq!(effective_tool(ToolKind::Select, false), ToolKind::Select);
    assert_eq!(effective_tool(ToolKind::Select, true), ToolKind::Draw);
    assert_eq!(effective_tool(ToolKind::Erase, true), ToolKind::Draw);
    for tool in ToolKind::ALL {
        assert!(!tool_icon_name(tool).is_empty());
    }
}

#[test]
fn song_bar_controls_and_the_overview_frame_stay_inside_their_row() {
    for width in [170.0_f32, 184.0, 190.0, 205.0, 250.0] {
        for height in [44.0_f32, 68.0, 84.0, 220.0] {
            let head = Rect::from_min_size(Pos2::new(0.0, 100.0), egui::vec2(width, height));
            let compact = height < 68.0;
            let title_y = if compact { head.top() + 11.0 } else { (head.center().y - 16.0).max(head.top() + 18.0) };
            let btn_h = if compact { 20.0 } else { 25.0 };
            let btn_y = if compact { (head.bottom() - btn_h - 3.0).max(head.top() + 21.0) } else { title_y + 14.0 };
            for (has_stem, running) in [(false, false), (true, false), (false, true)] {
                let layout = song_stem_pill_layout(head, has_stem, running);
                assert!(head.contains_rect(layout.pill), "w={width} h={height} pill {:?} escapes {head:?}", layout.pill);
                assert!(layout.pill.bottom() <= btn_y, "w={width} h={height} pill bottom {} overlaps buttons at {btn_y}", layout.pill.bottom());
                assert!(layout.title_max_x >= head.left() + 34.0);
                assert_eq!(layout.segmented, !running && width >= 190.0);
            }
        }
    }
    assert_eq!(clamp_song_height(10.0), SONG_H_MIN);
    assert_eq!(clamp_song_height(84.0), SONG_H_DEFAULT);
    assert_eq!(clamp_song_height(500.0), SONG_H_MAX);
    assert_eq!(clamp_song_height(f32::NAN), SONG_H_DEFAULT);
    let d44 = song_object_diameter(SONG_H_MIN);
    let d84 = song_object_diameter(SONG_H_DEFAULT);
    let d160 = song_object_diameter(160.0);
    let d220 = song_object_diameter(SONG_H_MAX);
    assert!(d44 >= 24.0, "44 px min Song bar must keep circles >= 24 px, got {d44}");
    assert!((d84 - SONG_H_DEFAULT * SONG_OBJECT_RATIO).abs() < 1e-3, "84 px must use 58% ratio (~48.7 px), got {d84}");
    assert!(d44 < d84 && d84 < d160 && d160 < d220, "diameter must grow monotonically: {d44}, {d84}, {d160}, {d220}");
    assert_eq!(d220, 96.0, "tall Song bars cap hit circle diameter at 96 px");
    for (h, d) in [(44.0, d44), (84.0, d84), (160.0, d160), (220.0, d220)] {
        assert!(d >= 24.0 && d <= h - 10.0, "diameter {d} must fit inside {h} px Song bar with padding");
    }
    assert_eq!(song_object_diameter(20.0), 16.0, "synthetic tiny height never panics clamp");
    assert!((song_object_diameter(f32::NAN) - d84).abs() < 1e-3, "non-finite height matches default 84 px diameter");
    let strip = Rect::from_min_max(Pos2::new(220.0, 800.0), Pos2::new(1020.0, 837.0));
    let w = overview_viewport_rect(strip, -1000.0, 15_000.0, 10_000.0).unwrap();
    assert_eq!(w.left(), strip.left());
    assert_eq!(w.right(), strip.right());
    // Very narrow zoomed-in window still stays visible (>= 4 px) and inside strip.
    let tiny = overview_viewport_rect(strip, 9999.0, 10_000.0, 10_000.0).unwrap();
    assert!(tiny.width() >= 4.0);
    assert!(tiny.left() >= strip.left() && tiny.right() <= strip.right());
}

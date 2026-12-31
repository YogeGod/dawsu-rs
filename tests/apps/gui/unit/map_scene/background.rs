use super::*;

#[test]
fn a_picture_fills_the_area_without_stretching() {
    for (size, area) in [(vec2(1920.0, 1080.0), vec2(1600.0, 172.0)), (vec2(500.0, 900.0), vec2(1024.0, 118.0)), (vec2(4000.0, 300.0), vec2(800.0, 200.0))] {
        let uv = cover(size, area);
        let shown = uv.size() * size;
        assert!((shown.x / shown.y - area.x / area.y).abs() < 1e-3, "{size:?} in {area:?}: {uv:?}");
        assert!(uv.min.x >= 0.0 && uv.min.y >= 0.0 && uv.max.x <= 1.0001 && uv.max.y <= 1.0001);
        assert!((uv.width() - 1.0).abs() < 1e-4 || (uv.height() - 1.0).abs() < 1e-4, "one side is whole");
    }
    assert_eq!(cover(Vec2::ZERO, vec2(10.0, 10.0)).size(), vec2(1.0, 1.0));
}

#[test]
fn a_very_tall_or_wide_picture_fits_a_texture() {
    for (w, h) in [(300, 9000), (9000, 300), (1920, 1080), (20, 4000)] {
        let [width, height] = shrunk(image::DynamicImage::new_rgb8(w, h)).image.size;
        assert!(width <= MAX_WIDTH as usize && height <= MAX_HEIGHT as usize && width > 0 && height > 0, "{w}x{h} became {width}x{height}");
        assert!(w > MAX_WIDTH || h > MAX_HEIGHT || (width, height) == (w as usize, h as usize), "a picture that fits stays as it is");
    }
}

#[test]
fn a_missing_picture_is_no_picture() {
    assert!(decode(Path::new("no such folder/map.osu")).is_none());
}

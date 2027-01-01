use super::*;

#[test]
fn a_very_long_or_missing_background_picture_is_no_problem() {
    for (w, h) in [(300, 9000), (9000, 300), (1920, 1080), (20, 4000)] {
        let [width, height] = shrunk(image::DynamicImage::new_rgb8(w, h)).image.size;
        assert!(width <= MAX_WIDTH as usize && height <= MAX_HEIGHT as usize && width > 0 && height > 0, "{w}x{h} became {width}x{height}");
        assert!(w > MAX_WIDTH || h > MAX_HEIGHT || (width, height) == (w as usize, h as usize), "a picture that fits stays as it is");
    }

    // No picture at all.
    assert!(decode(Path::new("no such folder/map.osu")).is_none());
}

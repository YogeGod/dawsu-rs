use super::*;

pub(crate) fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { min: [x, y], max: [x + w, y + h] }
}

/// A window picture `w` x `h` pixels where each pixel's red and green hold its x and y (mod 256)
/// and alpha is 0, so crops can be checked byte by byte.
fn picture(w: u32, h: u32) -> Vec<u8> {
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            rgba.extend_from_slice(&[(x % 256) as u8, (y % 256) as u8, 7, 0]);
        }
    }
    rgba
}

fn frame(rgba: &[u8], w: u32, h: u32, ppp: f32) -> RawFrame<'_> {
    RawFrame { rgba, width: w, height: h, pixels_per_point: ppp }
}

fn decode(png: &[u8]) -> image::RgbaImage {
    image::load_from_memory_with_format(png, image::ImageFormat::Png).unwrap().to_rgba8()
}

#[test]
fn windows_up_to_1920x1080_pixels_may_record_larger_ones_may_not() {
    assert!(!window_too_large([1920.0, 1080.0], 1.0));
    assert!(!window_too_large([1536.0, 864.0], 1.25), "1920x1080 pixels at 125 %");
    assert!(window_too_large([1921.0, 1080.0], 1.0));
    assert!(window_too_large([1920.0, 1081.0], 1.0));
    assert!(window_too_large([1600.0, 900.0], 1.25), "2000x1125 pixels");
    assert!(window_too_large([f32::NAN, 10.0], 1.0));
    assert!(TOO_LARGE.contains("make the window smaller to record"), "the owner's words");
}

#[test]
fn each_saved_frame_is_the_box_in_pixels_at_ppp_1_and_1_25() {
    for (ppp, want) in [(1.0, (200, 120)), (1.25, (250, 150))] {
        let (w, h) = ((1600.0 * ppp) as u32, (900.0 * ppp) as u32);
        let rgba = picture(w, h);
        let mut rec = Recorder::new(rect(40.0, 30.0, 200.0, 120.0));
        rec.push(frame(&rgba, w, h, ppp), 0);
        let kept = &rec.frames()[0];
        assert_eq!((kept.width, kept.height), want, "ppp {ppp}");
        assert!(!kept.clamped);
        let img = decode(&kept.png);
        assert_eq!(img.dimensions(), want);
        // The top-left pixel is the box's own corner: x = 40 * ppp, y = 30 * ppp, rounded.
        let corner = img.get_pixel(0, 0).0;
        assert_eq!([corner[0], corner[1]], [(40.0f32 * ppp).round() as u8, (30.0f32 * ppp).round() as u8], "ppp {ppp}");
        assert!(img.pixels().all(|p| p.0[3] == 255), "saved frames are fully opaque");
    }
}

#[test]
fn a_frame_from_a_window_resized_smaller_is_clamped_not_panicked_on() {
    let mut rec = Recorder::new(rect(1400.0, 700.0, 400.0, 300.0));
    let small = picture(1500, 800);
    rec.push(frame(&small, 1500, 800, 1.0), 0);
    let kept = &rec.frames()[0];
    assert_eq!((kept.width, kept.height), (100, 100));
    assert!(kept.clamped);
    // Wholly outside the picture: counted as unusable, nothing kept.
    let tiny = picture(1000, 600);
    rec.push(frame(&tiny, 1000, 600, 1.0), 250);
    assert_eq!((rec.frames().len(), rec.unusable()), (1, 1));
    // Bytes that do not match the size are unusable too.
    rec.push(frame(&tiny[..100], 1000, 600, 1.0), 500);
    assert_eq!(rec.unusable(), 2);
    assert_eq!(pixel_box(rect(10.0, 10.0, 5.0, 5.0), f32::NAN, [100, 100]), None);
}

#[test]
fn crop_copies_the_box_row_by_row() {
    let rgba = picture(10, 6);
    let out = crop_rgba(&rgba, [10, 6], PixelBox { x: 2, y: 3, width: 3, height: 2 }).unwrap();
    let px: Vec<[u8; 2]> = out.chunks(4).map(|p| [p[0], p[1]]).collect();
    assert_eq!(px, vec![[2, 3], [3, 3], [4, 3], [2, 4], [3, 4], [4, 4]]);
    assert_eq!(crop_rgba(&rgba, [10, 6], PixelBox { x: 8, y: 0, width: 3, height: 1 }), None, "past the right edge");
}

#[test]
fn the_recording_stops_at_20_frames() {
    let rgba = picture(64, 64);
    let mut rec = Recorder::new(rect(0.0, 0.0, 16.0, 16.0));
    for i in 0..25 {
        rec.push(frame(&rgba, 64, 64, 1.0), i * SHOT_EVERY_MS);
    }
    assert_eq!(rec.frames().len(), MAX_FRAMES as usize);
    assert_eq!(rec.tick(100), Some(EndReason::Done));
}

#[test]
fn the_recording_ends_when_every_picture_asked_for_came_kept_or_dropped() {
    let rgba = picture(64, 64);
    let mut rec = Recorder::new(rect(0.0, 0.0, 16.0, 16.0));
    for i in 0..3 {
        rec.push(frame(&rgba, 64, 64, 1.0), i * SHOT_EVERY_MS);
    }
    assert_eq!(rec.tick(5_000), None, "the app has not said how many it asked for");
    rec.finish_asking(5, false);
    assert_eq!(rec.tick(5_010), None, "two are still on their way");
    rec.set_dropped(2);
    assert_eq!(rec.tick(5_020), Some(EndReason::Done));
    assert_eq!(rec.dropped(), 2);
    // Ended: later pictures are not kept.
    rec.push(frame(&rgba, 64, 64, 1.0), 5_100);
    assert_eq!(rec.frames().len(), 3);
}

#[test]
fn an_owner_stop_ends_with_stopped() {
    let rgba = picture(64, 64);
    let mut rec = Recorder::new(rect(0.0, 0.0, 16.0, 16.0));
    rec.push(frame(&rgba, 64, 64, 1.0), 0);
    rec.finish_asking(1, true);
    assert_eq!(rec.tick(300), Some(EndReason::Stopped));
}

#[test]
fn a_hidden_window_ends_the_recording_after_7_seconds_with_what_it_has() {
    let mut rec = Recorder::new(rect(0.0, 0.0, 16.0, 16.0));
    assert_eq!(rec.tick(HIDDEN_TIMEOUT_MS - 1), None);
    assert_eq!(rec.tick(HIDDEN_TIMEOUT_MS), Some(EndReason::Hidden));
    assert!(rec.frames().is_empty());
}

#[test]
fn the_64_mib_cap_ends_the_recording_and_keeps_the_frames_under_it() {
    // Noise does not compress: about 4 MiB of PNG per 1024x1024 picture.
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let noise: Vec<u8> = (0..1024 * 1024 * 4)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed as u8
        })
        .collect();
    let mut rec = Recorder::new(rect(0.0, 0.0, 1024.0, 1024.0));
    for i in 0..MAX_FRAMES as u64 {
        rec.push(frame(&noise, 1024, 1024, 1.0), i * SHOT_EVERY_MS);
    }
    assert_eq!(rec.end(), Some(EndReason::SizeCap));
    assert!(rec.bytes <= FRAME_BYTES_CAP);
    assert!(rec.frames().len() < MAX_FRAMES as usize && !rec.frames().is_empty(), "{} frames", rec.frames().len());
    assert_eq!(rec.tick(1_000), Some(EndReason::SizeCap));
}

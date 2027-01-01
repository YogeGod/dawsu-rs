use super::*;

#[test]
fn a_hit_shows_its_own_color_a_muted_hit_is_grey_and_a_damaged_color_is_ignored() {
    // Colored by lane.
    let lane = NoteColors::Lane;
    let c = resolve_hitsound_fill(lane, true, Some(90), Some("#10b981"), Some([0xf5, 0x9e, 0x0b]));
    assert_eq!(c, crate::theme::MUTED_HIT);

    let c = resolve_hitsound_fill(lane, false, Some(90), Some("#10b981"), Some([0xf5, 0x9e, 0x0b]));
    assert_eq!(c, Color32::from_rgb(0xf5, 0x9e, 0x0b), "explicit event override must beat track color");

    let c = resolve_hitsound_fill(lane, false, Some(90), Some("#10b981"), None);
    assert_eq!(c, Color32::from_rgb(0x10, 0xb9, 0x81), "track color must beat default volume ramp");

    let c = resolve_hitsound_fill(lane, false, Some(90), None, None);
    assert_eq!(c, crate::theme::volume_colour(90), "default falls back to classic volume ramp");

    // Colored by volume.
    let volume = NoteColors::Volume;
    let c = resolve_hitsound_fill(volume, false, Some(90), Some("#10b981"), None);
    assert_eq!(c, crate::theme::volume_colour(90), "a lane color does not hide the volume");
    let c = resolve_hitsound_fill(volume, false, Some(20), Some("#10b981"), None);
    assert_eq!(c, crate::theme::volume_colour(20));
    let c = resolve_hitsound_fill(volume, false, Some(90), Some("#10b981"), Some([0xf5, 0x9e, 0x0b]));
    assert_eq!(c, Color32::from_rgb(0xf5, 0x9e, 0x0b), "a per-hit color still wins");
    let c = resolve_hitsound_fill(volume, true, Some(90), Some("#10b981"), Some([0xf5, 0x9e, 0x0b]));
    assert_eq!(c, crate::theme::MUTED_HIT, "muted still wins");
    assert_eq!(NoteColors::default(), NoteColors::Volume, "Volume is the default");

    // Keysounds.
    {
        let _palette = crate::smoke_tests::palette_lock();
        let (c, custom) = resolve_keysound_fill(0, 100, Some("#10b981"), Some("#f59e0b"));
        assert_eq!(c, crate::theme::palette().disabled);
        assert!(!custom);

        let (c, custom) = resolve_keysound_fill(2, 100, Some("#10b981"), Some("#f59e0b"));
        assert_eq!(c, Color32::from_rgb(0xf5, 0x9e, 0x0b));
        assert!(custom);

        let (c, custom) = resolve_keysound_fill(1, 100, Some("#10b981"), None);
        assert_eq!(c, Color32::from_rgb(0x10, 0xb9, 0x81));
        assert!(custom);
    }

    // A damaged color in a file.
    // "#" (1 byte) + "名前" (6 bytes) = 7 UTF-8 bytes; raw &s[1..3] panics if not ASCII-guarded.
    assert_eq!(parse_hex_color32("#名前"), None);
    assert_eq!(parse_hex_color32("#aあbc"), None);
    assert_eq!(parse_hex_color32("#10b981"), Some(Color32::from_rgb(0x10, 0xb9, 0x81)));
}

#[test]
fn hit_volume_bar_stays_clamped_inside_short_and_tall_rows() {
    for row_h in [20.0f32, 28.0, 44.0] {
        let row_top = 100.0;
        let mid = row_top + row_h * 0.5;
        for (radius, merged) in [(8.0, false), (14.0, false), (14.0, true)] {
            let radius = f32::min(radius, row_h / 2.0 - 1.0);
            let bottom = volume_meter_bottom(mid, radius, row_top, row_h, merged);
            let (track, fill) = hit_volume_bar_rects(200.0, bottom, row_top, row_h, 50);
            assert!(track.top() >= row_top);
            assert!(track.bottom() <= row_top + row_h);
            assert!(fill.width() > 0.0 && fill.width() < track.width());
            if merged {
                let (underline_top, _) = crate::hit_paint::merge_underline_y_range(row_top, row_h, mid, radius);
                assert!(track.bottom() <= underline_top, "the meter stays above the merge underline (row {row_h})");
            }
        }
    }
}

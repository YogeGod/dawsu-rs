use super::*;

#[test]
fn hitsound_fill_precedence_respects_muted_event_track_default() {
    let lane = NoteColors::Lane;
    let c = resolve_hitsound_fill(lane, true, Some(90), Some("#10b981"), Some([0xf5, 0x9e, 0x0b]));
    assert_eq!(c, crate::theme::MUTED_HIT);

    let c = resolve_hitsound_fill(lane, false, Some(90), Some("#10b981"), Some([0xf5, 0x9e, 0x0b]));
    assert_eq!(c, Color32::from_rgb(0xf5, 0x9e, 0x0b), "explicit event override must beat track color");

    let c = resolve_hitsound_fill(lane, false, Some(90), Some("#10b981"), None);
    assert_eq!(c, Color32::from_rgb(0x10, 0xb9, 0x81), "track color must beat default volume ramp");

    let c = resolve_hitsound_fill(lane, false, Some(90), None, None);
    assert_eq!(c, crate::theme::volume_colour(90), "default falls back to classic volume ramp");
}

#[test]
fn volume_mode_fills_with_volume_and_keeps_muted_and_per_hit_colors() {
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
}

#[test]
fn note_colors_choice_round_trips_through_the_data_folder() {
    let scratch = dawsu_test_support::Scratch::new("note-colors-file");
    let root = scratch.path("data");
    std::fs::create_dir_all(&root).unwrap();
    assert_eq!(read_note_colors(&root), NoteColors::Volume, "nothing saved yet");
    set_note_colors(&root, NoteColors::Lane).unwrap();
    assert_eq!(read_note_colors(&root), NoteColors::Lane);
    assert_eq!(note_colors(), NoteColors::Lane);
    set_note_colors(&root, NoteColors::Volume).unwrap();
    assert_eq!(read_note_colors(&root), NoteColors::Volume);
    assert_eq!(NoteColors::parse("garbage"), NoteColors::Volume);
}

#[test]
fn volume_meter_hides_on_small_or_crowded_notes() {
    let lane = NoteColors::Lane;
    assert!(volume_meter_visible(lane, 8.0, f32::INFINITY), "a lone default-size note shows it");
    assert!(volume_meter_visible(lane, 14.0, 16.0));
    assert!(!volume_meter_visible(lane, 6.5, f32::INFINITY), "too small to read");
    assert!(!volume_meter_visible(lane, 10.0, 15.0), "would touch the next note's meter");
}

#[test]
fn volume_meter_only_shows_in_lane_color_mode() {
    assert!(volume_meter_visible(NoteColors::Lane, 10., f32::INFINITY));
    assert!(!volume_meter_visible(NoteColors::Volume, 10., f32::INFINITY));
}

#[test]
fn keysound_fill_precedence_respects_state_note_track_default() {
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

#[test]
fn parse_hex_color32_rejects_7_byte_non_ascii_without_panicking() {
    // "#" (1 byte) + "名前" (6 bytes) = 7 UTF-8 bytes; raw &s[1..3] panics if not ASCII-guarded.
    assert_eq!(parse_hex_color32("#名前"), None);
    assert_eq!(parse_hex_color32("#aあbc"), None);
    assert_eq!(parse_hex_color32("#10b981"), Some(Color32::from_rgb(0x10, 0xb9, 0x81)));
}

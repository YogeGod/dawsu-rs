use super::*;

#[test]
fn the_scale_window_takes_the_clicked_key_and_never_empties_the_scale() {
    let canvas = Rect::from_min_size(pos2(10.0, 20.0), vec2(304.0, 112.0));
    let rects = key_rects(canvas);
    // Center of C# (pc = 1) overlaps the C/D white-key seam and must hit C#.
    let c_sharp_center = rects[1].1.center();
    assert_eq!(hit_key(canvas, c_sharp_center), Some(1));
    // Below the black key height on the first white key must hit C (pc = 0).
    let c_lower = pos2(rects[0].1.center().x, canvas.bottom() - 10.0);
    assert_eq!(hit_key(canvas, c_lower), Some(0));
    // Outside canvas returns None.
    assert_eq!(hit_key(canvas, pos2(0.0, 0.0)), None);
    let mut roll = Roll::default();
    assert!(roll.is_chromatic_scale());
    assert_eq!(roll.scale_display_name(), "Chromatic");

    // Toggling C# off from Chromatic creates a custom 11-note scale.
    roll.toggle_scale_pitch_class(1);
    assert_eq!(roll.scale_display_name(), "Custom");
    assert!(!roll.is_chromatic_scale());
    assert_eq!(roll.active_scale_mask() & (1 << 1), 0);

    // Toggling C# back on snaps cleanly back to Chromatic preset.
    roll.toggle_scale_pitch_class(1);
    assert!(roll.custom_scale_mask.is_none());
    assert_eq!(roll.scale, "chromatic");
    assert_eq!(roll.scale_display_name(), "Chromatic");

    // Removing 11 notes leaves 1 note; toggling the last remaining note is refused.
    for pc in 1..12u8 {
        roll.toggle_scale_pitch_class(pc);
    }
    assert_eq!(roll.active_scale_mask(), 1u16 << 0);
    roll.toggle_scale_pitch_class(0);
    assert_eq!(roll.active_scale_mask(), 1u16 << 0, "scale mask must never become empty");
    // A new root is always part of the scale.
    {
        let mut roll = Roll::default();
        roll.toggle_scale_pitch_class(3); // remove D# from chromatic -> custom mask without D#
        assert_eq!(roll.active_scale_mask() & (1 << 3), 0);
        roll.set_scale_root_pitch_class(3);
        assert_eq!(roll.scale_root, 3);
        assert_ne!(roll.active_scale_mask() & (1 << 3), 0, "root pitch class must stay included");
    }
}

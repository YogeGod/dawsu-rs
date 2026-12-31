use super::*;

#[test]
fn volume_change_mode_supports_absolute_scale_and_relative() {
    assert_eq!(VolumeChangeMode::Absolute.starting_amount(), 100);
    assert_eq!(VolumeChangeMode::Absolute.clamp_amount(150), 100);

    assert_eq!(VolumeChangeMode::Scale.starting_amount(), 100);
    assert_eq!(VolumeChangeMode::Scale.clamp_amount(-10), 0);
    assert_eq!(VolumeChangeMode::Scale.clamp_amount(500), 400);

    assert_eq!(VolumeChangeMode::Relative.starting_amount(), 0);
    assert_eq!(VolumeChangeMode::Relative.clamp_amount(-150), -100);
    assert_eq!(VolumeChangeMode::Relative.clamp_amount(120), 100);
}

#[test]
fn volume_readout_previews_live_slider_draft_for_uniform_and_mixed_ranges() {
    assert_eq!(format_volume_readout(80, 80, None), "80%");
    assert_eq!(format_volume_readout(80, 80, Some(45)), "45%");
    assert_eq!(format_volume_readout(60, 80, None), "60–80%");
    // Midpoint of 60..=80 is 70; dragging draft to 90 shifts by +20 -> 80..=100.
    assert_eq!(format_volume_readout(60, 80, Some(90)), "80–100%");
    // Dragging all the way to 100 clamps both ends to 5..=100.
    assert_eq!(format_volume_readout(60, 80, Some(100)), "90–100%");
}

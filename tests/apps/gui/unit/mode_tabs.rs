use super::*;

#[test]
fn the_active_pill_uses_flat_alpha_and_a_bottom_accent_bar() {
    let dr = Mode::Drums.palette();
    assert_eq!(active_fill(dr.accent), Color32::from_rgba_unmultiplied(245, 158, 11, 41));
    assert_eq!(active_border(dr.accent), Color32::from_rgba_unmultiplied(245, 158, 11, 122));

    let pill = Rect::from_min_size(pos2(10.0, 20.0), vec2(80.0, 26.0));
    let bar = accent_bar_rect(pill, false);
    assert_eq!(bar.left(), 17.0);
    assert_eq!(bar.right(), 83.0);
    assert_eq!(bar.height(), 2.0);
    assert_eq!(bar.bottom(), pill.bottom());
}

#[test]
fn inline_kit_visibility_respects_focus_studio_and_vst_presence() {
    assert!(!should_show_inline_kit(false, false, false, WorkspacePreset::Studio, true), "no map open");
    assert!(!should_show_inline_kit(true, false, true, WorkspacePreset::Studio, true), "hidden in Keysounds");
    assert!(should_show_inline_kit(true, false, false, WorkspacePreset::Focus, true), "legacy profiles also get Studio controls");
    assert!(should_show_inline_kit(true, false, false, WorkspacePreset::Studio, true), "shown in Studio Hitsounds when Drum VST loaded");
    assert!(should_show_inline_kit(true, true, false, WorkspacePreset::Focus, false), "shown in Focus Drums");
    assert!(should_show_inline_kit(true, true, false, WorkspacePreset::Studio, false), "shown in Studio Drums");
}

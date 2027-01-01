use super::*;

#[test]
fn inline_kit_visibility_respects_focus_studio_and_vst_presence() {
    assert!(!should_show_inline_kit(false, false, false, WorkspacePreset::Studio, true), "no map open");
    assert!(!should_show_inline_kit(true, false, true, WorkspacePreset::Studio, true), "hidden in Keysounds");
    assert!(should_show_inline_kit(true, false, false, WorkspacePreset::Focus, true), "legacy profiles also get Studio controls");
    assert!(should_show_inline_kit(true, false, false, WorkspacePreset::Studio, true), "shown in Studio Hitsounds when Drum VST loaded");
    assert!(should_show_inline_kit(true, true, false, WorkspacePreset::Focus, false), "shown in Focus Drums");
    assert!(should_show_inline_kit(true, true, false, WorkspacePreset::Studio, false), "shown in Studio Drums");
}

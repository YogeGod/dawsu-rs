use super::*;

#[test]
fn studio_toolbar_is_the_same_for_legacy_focus_profiles() {
    let old = ribbon_visibility(WorkspacePreset::Focus, false, false, true, false);
    let studio_hs = ribbon_visibility(WorkspacePreset::Studio, false, false, true, false);
    assert_eq!(old, studio_hs);
    assert!(studio_hs.drum_instrument);
    assert!(!studio_hs.keysound_instrument);
    assert!(studio_hs.event_color);
    assert!(studio_hs.object_lines);
    assert!(studio_hs.playhead);

    // Studio in Keysounds mode swaps Drum VST3 out and shows the Keysounds instrument well even with Drum VST loaded.
    let studio_keys = ribbon_visibility(WorkspacePreset::Studio, true, true, true, true);
    assert!(!studio_keys.drum_instrument);
    assert!(studio_keys.keysound_instrument);
}

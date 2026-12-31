use super::*;

#[test]
fn overlay_visibility_and_copy_match_hover_and_busy_states() {
    assert!(!should_show_overlay(0));
    assert!(should_show_overlay(1));
    assert!(should_show_overlay(3));

    let idle = overlay_copy(false);
    assert!(!idle.busy);
    assert!(idle.title.contains(".osu") && idle.title.contains(".osz") && idle.title.contains("folder"));

    let busy = overlay_copy(true);
    assert!(busy.busy);
    assert!(busy.title.contains("Wait"));
}

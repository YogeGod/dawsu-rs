use super::*;

#[test]
fn follow_mode_fsm_transitions_and_scroll_invariants() {
    let page = FollowStyle::PageScroll;
    let stationary = FollowStyle::StationaryCursor;

    // 1. Off never writes scroll_ms, playing or stopped, inside or outside the viewport.
    assert_eq!(FollowMode::Off.scroll_ms(true, 0.0, 1000.0, 950.0), None);
    assert_eq!(FollowMode::Off.scroll_ms(true, 0.0, 1000.0, 1500.0), None);
    assert_eq!(FollowMode::Off.scroll_ms(true, 500.0, 1000.0, 100.0), None);
    assert_eq!(FollowMode::Off.scroll_ms(false, 0.0, 1000.0, 1500.0), None);
    assert_eq!(FollowMode::Off.on_timeline_interaction(true), FollowMode::Off);

    // 2. Enabling follow enters Active(PageScroll); PageScroll pages at >90% or <start_ms while playing.
    let mode = FollowMode::Off.sync(true, page);
    assert_eq!(mode, FollowMode::Active(page));
    assert_eq!(mode.scroll_ms(true, 0.0, 1000.0, 890.0), None);
    assert_eq!(mode.scroll_ms(true, 0.0, 1000.0, 910.0), Some(810.0));
    assert_eq!(mode.scroll_ms(true, 500.0, 1000.0, 400.0), Some(300.0));
    assert_eq!(mode.scroll_ms(false, 0.0, 1000.0, 950.0), None);

    // 3. Switching style updates Active(PageScroll) -> Active(StationaryCursor).
    let mode = mode.sync(true, stationary);
    assert_eq!(mode, FollowMode::Active(stationary));
    assert_eq!(mode.scroll_ms(true, 0.0, 1000.0, 1200.0), Some(700.0));
    assert_eq!(mode.scroll_ms(false, 0.0, 1000.0, 1200.0), None);

    // 4. Timeline interaction while stopped keeps Active; during playback suspends to Suspended.
    assert_eq!(mode.on_timeline_interaction(false), FollowMode::Active(stationary));
    let suspended = mode.on_timeline_interaction(true);
    assert_eq!(suspended, FollowMode::Suspended);
    assert!(suspended.is_suspended());
    assert_eq!(suspended.scroll_ms(true, 0.0, 1000.0, 2500.0), None);
    assert_eq!(suspended.sync(true, stationary), FollowMode::Suspended);

    // 5. Clicking Follow while Suspended re-engages Active(style); clicking while Active turns Off.
    let (reengaged, pref_on) = suspended.on_toggle_button(page);
    assert_eq!((reengaged, pref_on), (FollowMode::Active(page), true));
    let (turned_off, pref_off) = reengaged.on_toggle_button(page);
    assert_eq!((turned_off, pref_off), (FollowMode::Off, false));

    // 6. Stopping playback automatically resumes Suspended -> Active(style).
    assert_eq!(FollowMode::Suspended.on_playback_state(true, page), FollowMode::Suspended);
    assert_eq!(FollowMode::Suspended.on_playback_state(false, page), FollowMode::Active(page));
    // Turning follow off in menu clears Suspended -> Off.
    assert_eq!(FollowMode::Suspended.sync(false, page), FollowMode::Off);
}

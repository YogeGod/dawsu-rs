use super::{RepaintState, repaint_policy};
use std::time::Duration;

fn ms(n: u64) -> Option<Duration> {
    Some(Duration::from_millis(n))
}

#[test]
fn playback_runs_at_the_display_rate_when_focused_and_16ms_when_not() {
    let playing = RepaintState { playing: true, focused: true, document_open: true, ..Default::default() };
    assert_eq!(repaint_policy(playing), ms(4));
    assert_eq!(repaint_policy(RepaintState { focused: false, ..playing }), ms(16));
    assert_eq!(repaint_policy(RepaintState { playing: false, stroke: true, ..playing }), ms(4), "a stroke follows the pointer");
}

#[test]
fn a_hit_animation_repaints_only_while_it_runs() {
    let idle = RepaintState { document_open: true, focused: true, ..Default::default() };
    assert_eq!(repaint_policy(RepaintState { animating: true, ..idle }), ms(4), "a pop runs at the display rate");
    assert_eq!(repaint_policy(idle), Some(Duration::from_secs(1)), "and drops back to the idle tick when it ends");
}

#[test]
fn midi_connected_keeps_16ms() {
    let s = RepaintState { midi_connected: true, document_open: true, ..Default::default() };
    assert_eq!(repaint_policy(s), ms(16), "live MIDI is read on the UI thread");
}

#[test]
fn spectrum_jobs_and_link_hold_16ms() {
    for s in [
        RepaintState { spectrum_open: true, ..Default::default() },
        RepaintState { background_jobs: true, ..Default::default() },
        RepaintState { osu_link: true, ..Default::default() },
    ] {
        assert_eq!(repaint_policy(s), ms(16), "{s:?}");
    }
}

#[test]
fn live_sync_keeps_33ms_cadence_when_idle() {
    let s = RepaintState { live_sync_enabled: true, document_open: true, ..Default::default() };
    assert_eq!(repaint_policy(s), ms(33), "Live Sync stays responsive to tosu updates while idle");
}

#[test]
fn idle_rests_at_one_second_or_waits_for_input() {
    assert_eq!(repaint_policy(RepaintState { document_open: true, focused: true, ..Default::default() }), Some(Duration::from_secs(1)));
    assert_eq!(repaint_policy(RepaintState::default()), None);
}

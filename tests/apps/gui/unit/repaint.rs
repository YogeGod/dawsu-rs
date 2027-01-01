use super::{RepaintState, repaint_policy};
use std::time::Duration;

fn ms(n: u64) -> Option<Duration> {
    Some(Duration::from_millis(n))
}

#[test]
fn the_window_draws_often_enough_for_what_is_running() {
    let playing = RepaintState { playing: true, focused: true, document_open: true, ..Default::default() };
    assert_eq!(repaint_policy(playing), ms(4));
    assert_eq!(repaint_policy(RepaintState { focused: false, ..playing }), ms(16));
    assert_eq!(repaint_policy(RepaintState { playing: false, stroke: true, ..playing }), ms(4), "a stroke follows the pointer");
    let idle = RepaintState { document_open: true, focused: true, ..Default::default() };
    assert_eq!(repaint_policy(RepaintState { animating: true, ..idle }), ms(4), "a pop runs at the display rate");
    assert_eq!(repaint_policy(idle), Some(Duration::from_secs(1)), "and drops back to the idle tick when it ends");
    let s = RepaintState { midi_connected: true, document_open: true, ..Default::default() };
    assert_eq!(repaint_policy(s), ms(16), "live MIDI is read on the UI thread");
    for s in [
        RepaintState { spectrum_open: true, ..Default::default() },
        RepaintState { background_jobs: true, ..Default::default() },
        RepaintState { osu_link: true, ..Default::default() },
    ] {
        assert_eq!(repaint_policy(s), ms(16), "{s:?}");
    }
    {
        let s = RepaintState { live_sync_enabled: true, document_open: true, ..Default::default() };
        assert_eq!(repaint_policy(s), ms(33), "Live Sync stays responsive to tosu updates while idle");
    }
    assert_eq!(repaint_policy(RepaintState { document_open: true, focused: true, ..Default::default() }), Some(Duration::from_secs(1)));
    assert_eq!(repaint_policy(RepaintState::default()), None);
}

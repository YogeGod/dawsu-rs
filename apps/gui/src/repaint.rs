//! When the window repaints (P2-05 S5, FIX-11): one pure rule for `finish_frame`.
//!
//! While audio plays the playhead and meters drive the frame rate: the next frame is asked for
//! 4 ms after this one ends, so vsync paces it (144 Hz on a 144 Hz display) and the 4 ms keeps a
//! loop bounded when vsync is off or the window is covered. Unfocused playback (osu! in front)
//! drops to 16 ms. Live MIDI is polled on the UI thread, so a connected listener keeps 16 ms.

use std::time::Duration;

/// What the app is doing this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RepaintState {
    pub playing: bool,
    pub recording: bool,
    pub meters_live: bool,
    pub stroke: bool,
    /// A hit placement pop or drag follow runs (`hit_motion`): frames only until it ends.
    pub animating: bool,
    pub focused: bool,
    pub midi_connected: bool,
    pub background_jobs: bool,
    pub osu_link: bool,
    pub live_sync_enabled: bool,
    pub spectrum_open: bool,
    pub document_open: bool,
}

/// The next repaint to ask for: after this long, or none (wait for input).
pub fn repaint_policy(s: RepaintState) -> Option<Duration> {
    const FRAME_FLOOR: Duration = Duration::from_millis(4);
    const ACTIVE: Duration = Duration::from_millis(16);
    if s.playing || s.recording || s.meters_live || s.stroke || s.animating {
        Some(if s.focused { FRAME_FLOOR } else { ACTIVE })
    } else if s.midi_connected || s.background_jobs || s.osu_link || s.spectrum_open {
        Some(ACTIVE)
    } else if s.live_sync_enabled {
        Some(Duration::from_millis(33))
    } else if s.document_open {
        Some(Duration::from_secs(1))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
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
}

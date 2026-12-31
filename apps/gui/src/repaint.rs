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
#[path = "../../../tests/apps/gui/unit/repaint.rs"]
mod tests;

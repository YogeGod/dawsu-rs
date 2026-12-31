//! Playhead snapping, grid seeking, and timeline vs. explicit navigation seek separation.

use crate::Application;
use dawsu_editor::tempo::SnapMode;
use dawsu_editor::tools::ToolTarget;
use dawsu_foundation::SongTime;

impl Application {
    pub fn grid_seek(&mut self, direction: i32) {
        self.grid_seek_steps(direction, 1);
    }

    pub(crate) fn grid_seek_steps(&mut self, direction: i32, count: u8) {
        let time = SongTime::from_ms(self.sync_preview_ms().unwrap_or_else(|| self.position_ms()));
        let playing = self.is_playing() || self.live_sync_is_playing() || self.playing_seek();
        if let Some(d) = self.doc_session.document.as_ref() {
            let composer = &d.composer;
            let target_ms = if playing {
                // Match osu!lazer (Editor.cs:1329 + EditorClock.cs:116-136): unsnapped continuous
                // seek while playing, scaled by BPM and running multiplier.
                let section = composer.tempo.section_at(time);
                let beat_len = if section.beat_length_ms > 0.0 { section.beat_length_ms } else { 500.0 };
                let bpm = 60_000.0 / beat_len;
                let running_mult = 1.0 + (250.0 / beat_len).floor();
                let delta = beat_len * f64::from(count) * (bpm / 120.0) * running_mult;
                time.ms() + delta * f64::from(direction.signum())
            } else if composer.snap_mode == SnapMode::Objects {
                step_object_times(composer.object_times(), time.ms(), direction, count)
                    .unwrap_or_else(|| (0..count).fold(time, |at, _| composer.tempo.grid_step(at, direction, composer.spacing)).ms())
            } else {
                (0..count).fold(time, |at, _| composer.tempo.grid_step(at, direction, composer.spacing)).ms()
            };
            self.seek_from_grid(target_ms);
        }
    }

    /// Snaps a ruler or song-row scrub time to the active grid or object snap. The exact time,
    /// clamped to the song, when `bypass_snap` (`Ctrl`/`Cmd`) is held or snapping is off.
    pub fn snap_playhead_ms(&self, raw_ms: f64, bypass_snap: bool) -> f64 {
        let duration = self.duration_ms();
        let clamped = if raw_ms.is_finite() { raw_ms.clamp(0.0, duration) } else { 0.0 };
        if bypass_snap {
            return clamped;
        }
        let Some(doc) = self.doc_session.document.as_ref() else {
            return clamped;
        };
        ToolTarget::snap(&doc.composer, SongTime::from_ms(clamped)).ms().clamp(0.0, duration)
    }

    /// Monotonic counter incremented only by deliberate user navigation jumps (`Go to Start`,
    /// `Go to Time`, bookmark jumps, problem jumps, Return-on-Stop), never by playback frames,
    /// ruler clicks/drags, audio output switches, or map open/reload cursor restoration.
    pub fn playhead_seek_revision(&self) -> u64 {
        self.playback.playhead_seek_revision
    }

    /// Seeks from a pointer click or drag on the visible timeline ruler / song row without
    /// publishing an out-of-view jump event (preventing viewport yanks near the 90–100% edge).
    pub fn seek_timeline(&mut self, ms: f64) {
        self.set_playback_position(ms);
        // The native ruler commits only on release. During a drag, stale leader ticks
        // and any queued wheel jump must not pull the pointer back to the old time.
        if self.plugins.live_sync.is_transport_synced(&self.shell.preferences)
            && self.shell.preferences.live_sync_direction == dawsu_live_sync::SyncDirection::Bidirectional
        {
            self.plugins.live_sync.last_observed_seek_rev = self.playback.playhead_seek_revision;
            self.plugins.live_sync.pending_outbound_uri = None;
            self.cancel_seek_resume(dawsu_audio::monotonic_now_ns());
            self.plugins.live_sync.clock_lock.suppress_inbound(dawsu_audio::monotonic_now_ns(), dawsu_live_sync::OUTBOUND_ECHO_SUPPRESS_NS);
        }
    }

    /// Internal cursor positioning shared by audio-device switches, song-decode completion,
    /// map open/reload initialization, and timeline scrubbing.
    pub(crate) fn set_playback_position(&mut self, ms: f64) {
        let clamped = if ms.is_finite() { ms.clamp(0.0, self.duration_ms()) } else { 0.0 };
        self.playback.playback_start = clamped;
        if let Some(a) = &self.playback.audio {
            a.seek(clamped);
        }
    }

    #[doc(hidden)]
    pub fn set_simulated_playing_for_tests(&mut self, playing: Option<bool>) {
        self.playback.simulated_playing = playing;
        if playing == Some(true) {
            self.playback.return_position = self.playback.playback_start;
        }
    }

    #[doc(hidden)]
    pub fn advance_simulated_playback_for_tests(&mut self, delta_ms: f64) {
        if self.playback.simulated_playing == Some(true) && delta_ms.is_finite() {
            self.playback.playback_start = (self.playback.playback_start + delta_ms).clamp(0.0, self.duration_ms());
        }
    }
}

/// Steps `count` distinct beatmap object timestamps forward (`direction > 0`) or backward
/// (`direction < 0`) from `current_ms` using sorted `Composer::object_times()`.
///
/// Uses a `0.05 ms` tolerance so sample-quantized audio positions near an object timestamp advance
/// cleanly to the next/previous object rather than stalling on the same object, while keeping
/// objects separated by 1 ms distinct. Never moves opposite to `direction` at the endpoints.
fn step_object_times(objects: &[SongTime], current_ms: f64, direction: i32, count: u8) -> Option<f64> {
    const OBJECT_STEP_EPS_MS: f64 = 0.05;
    if objects.is_empty() || direction == 0 || count == 0 || !current_ms.is_finite() {
        return None;
    }
    let mut at = current_ms;
    if direction > 0 {
        for _ in 0..count {
            let idx = objects.partition_point(|t| t.ms() <= at + OBJECT_STEP_EPS_MS);
            if let Some(next) = objects.get(idx) {
                at = next.ms();
            } else {
                break;
            }
        }
    } else {
        for _ in 0..count {
            let idx = objects.partition_point(|t| t.ms() < at - OBJECT_STEP_EPS_MS);
            if idx > 0 {
                at = objects[idx - 1].ms();
            } else {
                break;
            }
        }
    }
    Some(at)
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/playhead_snap.rs"]
mod tests;

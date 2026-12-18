//! Playhead snapping (`FIX-04`), musical timing snapshots, grid seeking, and timeline vs.
//! explicit navigation seek separation.

use crate::Application;
use dawsu_editor::tempo::{SnapMode, TempoMap};
use dawsu_editor::tools::ToolTarget;
use dawsu_foundation::SongTime;

/// Musical position/tempo/meter snapshot evaluated at a given song timestamp (ms).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MusicalSample {
    pub bpm_centi: u32,
    pub meter_num: u16,
    pub meter_den: u16,
    pub bar: i64,
    pub beat: u32,
    pub tick: u16,
}

/// Lock-free snapshot of document timing so push telemetry computes live red-line transitions
/// identically to `Document::editor_bar_at` without touching `Application`.
#[derive(Clone, Debug)]
pub struct MusicalTimingSnapshot {
    tempo: TempoMap,
    editor_bars: Vec<crate::editor_meter::EditorBarSection>,
    pub snap_label: String,
}

impl MusicalTimingSnapshot {
    pub fn at(&self, position_ms: f64) -> MusicalSample {
        let time = SongTime::from_ms(position_ms);
        let section = self.tempo.section_at(time);
        let bpm =
            if section.beat_length_ms > 0.0 && section.beat_length_ms.is_finite() { (60_000.0 / section.beat_length_ms).clamp(0.0, 4_000_000.0) } else { 0.0 };
        let bpm_centi = (bpm * 100.0).round() as u32;
        let index = self.editor_bars.partition_point(|bar| bar.start <= time.ms());
        let (bar_beat, (num, den)) = if let Some(bar_sec) = self.editor_bars.get(index.saturating_sub(1)) {
            (bar_sec.position(time.ms()), (bar_sec.numerator, bar_sec.denominator))
        } else {
            (self.tempo.bar_beat_at(time), (section.beats_per_bar, 4))
        };
        let tick = ((bar_beat.beat_fraction * 480.0 + 1e-9).floor() as u32).min(479) as u16;
        MusicalSample {
            bpm_centi,
            meter_num: num.min(u16::MAX as u32) as u16,
            meter_den: den.min(u16::MAX as u32) as u16,
            bar: bar_beat.bar,
            beat: bar_beat.beat,
            tick,
        }
    }
}

impl Application {
    pub fn musical_timing_snapshot(&self) -> Option<MusicalTimingSnapshot> {
        self.doc_session.document.as_ref().map(|document| {
            let composer = &document.composer;
            let snap_label = if composer.snap_enabled {
                if composer.snap_mode == SnapMode::Objects {
                    "Objects".into()
                } else {
                    format!("{}/{}", composer.spacing.beats(), composer.spacing.divisions())
                }
            } else {
                "Snap off".into()
            };
            MusicalTimingSnapshot { tempo: composer.tempo.clone(), editor_bars: document.editor_bars.clone(), snap_label }
        })
    }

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

    /// Snaps a timeline ruler or song-row scrub timestamp (`raw_ms`) to the active editor grid or
    /// object snap (`FIX-04`), returning the exact clamped timestamp when `bypass_snap`
    /// (`Ctrl`/`Cmd`) is held or snapping is disabled.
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
mod tests {
    use crate::Application;
    use dawsu_editor::tempo::SnapMode;
    use dawsu_test_support::Scratch;
    use std::fs;
    use std::time::Duration;

    fn open_tempo_change_map(scratch: &Scratch) -> (Application, std::path::PathBuf) {
        let map = scratch.path("Artist - TempoShift (Mapper) [Insane].osu");
        let osu = "\
osu file format v14

[General]
AudioFilename: audio.mp3
Mode: 0

[Metadata]
Title:TempoShift
Artist:Artist
Creator:Mapper
Version:Insane

[Editor]
Bookmarks: 500, 3200

[Difficulty]
HPDrainRate:5
CircleSize:4
OverallDifficulty:8
ApproachRate:9

[TimingPoints]
0,500,4,2,0,70,1,0
2000,300,4,2,0,80,1,0

[HitObjects]
256,192,1000,1,8,2:2:0:70:
256,192,1500,1,2,2:2:0:75:
256,192,2600,1,4,2:2:0:80:
256,192,4400,1,8,2:2:0:85:
";
        fs::write(&map, osu).expect("write test .osu");
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.request_open(map.clone());
        // Poll until loaded or the deadline passes; under load 1 s was too tight.
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        loop {
            app.poll();
            if (app.document().is_some() && !app.is_busy()) || std::time::Instant::now() >= deadline {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.document().is_some(), "map must finish loading");
        (app, map)
    }

    #[test]
    fn snap_playhead_ms_handles_divisors_mid_map_tempo_change_ctrl_bypass_and_modes() {
        let scratch = Scratch::new("fix04-app-snap");
        let (mut app, _) = open_tempo_change_map(&scratch);

        // 1/4 snap: 125 ms grid in 0..2000 ms (120 BPM), 75 ms grid from 2000 ms onward (200 BPM).
        app.set_snap_options(true, 1, 4, SnapMode::Grid);
        assert_eq!(app.snap_playhead_ms(1148.0, false), 1125.0);
        assert_eq!(app.snap_playhead_ms(1148.0, true), 1148.0, "Ctrl/Cmd bypasses snap");
        assert_eq!(app.snap_playhead_ms(2162.0, false), 2150.0);
        assert_eq!(app.snap_playhead_ms(2162.0, true), 2162.0);
        // Near the 2000 ms red line from the earlier section, lazer snap picks the red line at 2000 ms.
        assert_eq!(app.snap_playhead_ms(1960.0, false), 2000.0);

        // 1/3 snap in the 200 BPM section (100 ms steps): 2241 ms -> 2200 ms.
        app.set_snap_options(true, 1, 3, SnapMode::Grid);
        assert!((app.snap_playhead_ms(2241.0, false) - 2200.0).abs() < 1e-6);

        // Objects mode snaps to nearest gameplay object unless Ctrl/Cmd is held.
        app.set_snap_options(true, 1, 4, SnapMode::Objects);
        assert_eq!(app.snap_playhead_ms(2420.0, false), 2600.0);
        assert_eq!(app.snap_playhead_ms(2420.0, true), 2420.0);

        // Snap disabled returns exact unsnapped position.
        app.set_snap_options(false, 1, 4, SnapMode::Grid);
        assert_eq!(app.snap_playhead_ms(2162.0, false), 2162.0);
    }

    #[test]
    fn internal_open_reload_and_timeline_scrub_do_not_bump_explicit_seek_revision() {
        let scratch = Scratch::new("fix04-seek-revision");
        let (mut app, map) = open_tempo_change_map(&scratch);

        // Initial map open must leave explicit seek revision at 0.
        assert_eq!(app.playhead_seek_revision(), 0);

        // Timeline ruler click/scrub updates cursor without bumping explicit jump revision.
        app.seek_timeline(1250.0);
        assert_eq!(app.position_ms(), 1250.0);
        assert_eq!(app.playhead_seek_revision(), 0);

        // Reloading the same map while stopped restores cursor internally without bumping revision.
        app.request_open(map);
        for _ in 0..200 {
            app.poll();
            if !app.is_busy() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(app.playhead_seek_revision(), 0);

        // Deliberate navigation commands bump playhead_seek_revision.
        app.jump_to_bookmark(3200.0);
        assert_eq!(app.position_ms(), 3200.0);
        let rev_after_bookmark = app.playhead_seek_revision();
        assert_eq!(rev_after_bookmark, 1);

        app.command("start");
        assert_eq!(app.position_ms(), 0.0);
        assert_eq!(app.playhead_seek_revision(), rev_after_bookmark + 1);
    }

    #[test]
    fn grid_seek_steps_snaps_to_objects_when_objects_mode_selected() {
        let scratch = Scratch::new("fix04-objects-scroll-snap");
        let (mut app, _) = open_tempo_change_map(&scratch);
        // Objects in open_tempo_change_map are at 1000, 1500, 2600, 4400 ms.
        app.set_snap_options(true, 1, 4, SnapMode::Objects);
        app.seek(0.0);

        // Single-step forward walks strictly from object to object.
        app.command("seekForward");
        assert_eq!(app.position_ms(), 1000.0);
        app.command("seekForward");
        assert_eq!(app.position_ms(), 1500.0);
        app.command("seekForward");
        assert_eq!(app.position_ms(), 2600.0);
        app.command("seekForward");
        assert_eq!(app.position_ms(), 4400.0);
        // Past the last object: stays at the last object rather than jumping backward or off-object.
        app.command("seekForward");
        assert_eq!(app.position_ms(), 4400.0);

        // Single-step backward walks strictly backward through objects, including from sub-sample drift.
        app.seek(2600.02);
        app.command("seekBack");
        assert_eq!(app.position_ms(), 1500.0);
        app.command("seekBack");
        assert_eq!(app.position_ms(), 1000.0);
        // At first object: stays on first object rather than moving forward.
        app.command("seekBack");
        assert_eq!(app.position_ms(), 1000.0);

        // Far seek (Shift+Wheel / Shift+Arrow) jumps up to 4 objects and clamps at ends.
        app.seek(0.0);
        app.command("seekForwardFar");
        assert_eq!(app.position_ms(), 4400.0);
        app.command("seekBackFar");
        assert_eq!(app.position_ms(), 1000.0);

        // Switching back to Grid mode restores beat-grid stepping (125 ms at 120 BPM, 1/4 snap).
        app.set_snap_options(true, 1, 4, SnapMode::Grid);
        app.seek(1000.0);
        app.command("seekForward");
        assert_eq!(app.position_ms(), 1125.0);
    }
}

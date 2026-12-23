//! Layer 6 orchestration for `osu!stable` Editor Live Sync.
//!
//! Owns [`LiveSyncHandle`] (`pub(crate)` on [`Application`]), drains non-blocking [`LiveSyncSource`]
//! events (120 Hz read-only direct reader on Windows + automatic `tosu` fallback) in
//! [`Application::poll`], drives [`ClockLock`] + [`AudioEngine::set_sync_rate_ratio`], and gates
//! non-destructive song-bus muting in `SongInOsu` mode.

#[cfg(feature = "sync-diagnostics")]
pub(crate) mod diagnostics;

use crate::live_sync_merge::compute_status;
use crate::live_sync_ops::PendingOutboundUri;
use crate::osu_link::tosu_launch::TosuLaunchOutcome;
use crate::{Application, Document, Preferences};
use dawsu_live_sync::{
    ClockLock, Endpoint, LiveObjectHitsoundDelta, LiveSelectionSnapshot, LiveSyncEvent, LiveSyncSource, LiveSyncStatus, SyncAction, SyncAudioRouting,
    SyncConflict, SyncDirection, TelemetrySource, TosuSnapshot, TransportState, WakeCallback,
};
use std::path::PathBuf;
use std::process::Child;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Instant;

/// Read-only snapshot of coarse Live Sync state exposed to `apps/native` via `ViewStateToken`.
///
/// Does not carry 60 Hz drift values (read those directly through [`Application::live_sync_drift_ms`]).
#[derive(Clone, Debug, PartialEq)]
pub struct LiveSyncView {
    pub enabled: bool,
    /// Off because a project file is open.
    pub paused: bool,
    pub status: LiveSyncStatus,
    pub direction: SyncDirection,
    pub audio_routing: SyncAudioRouting,
    pub offset_ms: f32,
    pub control_osu_play: bool,
    pub auto_push_edits: bool,
    pub auto_switch_diff: bool,
    pub connected_v2: bool,
    pub connected_precise: bool,
    pub active_source: TelemetrySource,
    pub direct_reader_available: bool,
    pub delivery_status: Option<&'static str>,
    pub pending_conflict_count: usize,
    pub conflict_times_ms: Vec<f64>,
    pub last_orphaned_count: usize,
    pub mismatch_path: Option<PathBuf>,
    pub mismatch_name: Option<String>,
    pub last_error: Option<String>,
    pub port: u16,
    pub tosu_path: Option<PathBuf>,
    pub tosu_not_found: bool,
}

/// Internal Live Sync runtime state owned `pub(crate)` by [`Application`].
pub(crate) struct LiveSyncHandle {
    #[cfg(feature = "sync-diagnostics")]
    pub(crate) trace: diagnostics::Trace,
    source: Option<LiveSyncSource>,
    /// A project file is open (`Application::pause_live_sync`).
    pub(crate) paused: bool,
    pub(crate) simulated_source: bool,
    wake: Option<WakeCallback>,
    pub(crate) clock_lock: ClockLock,
    pub(crate) latest_snapshot: Option<TosuSnapshot>,
    pub(crate) status: LiveSyncStatus,
    pub(crate) connected_v2: bool,
    pub(crate) connected_precise: bool,
    pub(crate) active_source: TelemetrySource,
    // The top bar reads this every frame. Resolving the profile path here
    // would synchronously open the data directory even with Live Sync off.
    direct_allowed: bool,
    pub(crate) direct_signatures_missing: bool,
    pub(crate) pending_conflicts: Vec<SyncConflict>,
    pub(crate) last_orphaned_count: usize,
    pub(crate) parse_job: Option<mpsc::Receiver<crate::live_sync_merge::DiskParseOutcome>>,
    pub(crate) outbound_job: Option<mpsc::Receiver<Result<(), String>>>,
    pub(crate) outbound_job_is_reload: bool,
    pub(crate) reload_suppress_until_ns: Option<i64>,

    pub(crate) tosu_launch_job: Option<mpsc::Receiver<TosuLaunchOutcome>>,
    pub(crate) tosu_launch_cancel: Option<Arc<AtomicBool>>,
    pub(crate) spawned_tosu: Option<Child>,
    pub(crate) tosu_launch_attempted: bool,
    pub(crate) tosu_not_found: bool,
    last_precise_tick_ns: Option<i64>,
    pub(crate) last_transport_sample_ns: Option<i64>,
    pub(crate) last_observed_seek_rev: u64,
    pub(crate) pending_outbound_uri: Option<PendingOutboundUri>,
    pub(crate) seek_landing: Option<crate::live_sync_ops::SeekLanding>,
    pub(crate) last_outbound_uri_at: Option<Instant>,
    pub(crate) pending_play_toggle: Option<bool>,
    #[cfg(test)]
    pub(crate) sent_play_toggles_for_tests: Vec<bool>,
    #[cfg(test)]
    pub(crate) dispatched_outbound_uris_for_tests: Vec<(f64, Vec<u32>)>,
    pub(crate) cycle_triggered: bool,
    pub(crate) pending_beat_divisor: Option<u32>,
    pub(crate) beat_divisor_push_due: Option<(u32, Instant)>,
    pub(crate) last_snapshot_beat_divisor: Option<u32>,
    pub(crate) pending_live_hitsound_deltas: Vec<LiveObjectHitsoundDelta>,
    pub(crate) pending_live_selection: Option<LiveSelectionSnapshot>,
    pub(crate) last_observed_edit_version: Option<u64>,
    pub(crate) auto_push_due: Option<(u64, Instant)>,
    pub(crate) auto_push_last_failed_version: Option<u64>,
    pub(crate) last_drift_ms: f64,
    pub(crate) last_error: Option<String>,
    last_applied_rate_ratio: f64,
    active_port: u16,
    pub(crate) last_auto_switch_path: Option<PathBuf>,
    was_song_muted_by_sync: bool,
    coarse_revision: u64,
}

impl Default for LiveSyncHandle {
    fn default() -> Self {
        Self {
            #[cfg(feature = "sync-diagnostics")]
            trace: diagnostics::Trace::default(),
            source: None,
            paused: false,
            simulated_source: false,
            wake: None,
            clock_lock: ClockLock::new(),
            latest_snapshot: None,
            status: LiveSyncStatus::Off,
            connected_v2: false,
            connected_precise: false,
            active_source: if cfg!(windows) { TelemetrySource::Direct } else { TelemetrySource::Tosu },
            direct_allowed: false,
            direct_signatures_missing: false,
            pending_conflicts: Vec::new(),
            last_orphaned_count: 0,
            parse_job: None,
            outbound_job: None,
            outbound_job_is_reload: false,
            reload_suppress_until_ns: None,

            tosu_launch_job: None,
            tosu_launch_cancel: None,
            spawned_tosu: None,
            tosu_launch_attempted: false,
            tosu_not_found: false,
            last_precise_tick_ns: None,
            last_transport_sample_ns: None,
            last_observed_seek_rev: 0,
            pending_outbound_uri: None,
            seek_landing: None,
            last_outbound_uri_at: None,
            pending_play_toggle: None,
            #[cfg(test)]
            sent_play_toggles_for_tests: Vec::new(),
            #[cfg(test)]
            dispatched_outbound_uris_for_tests: Vec::new(),
            cycle_triggered: false,
            pending_beat_divisor: None,
            beat_divisor_push_due: None,
            last_snapshot_beat_divisor: None,
            pending_live_hitsound_deltas: Vec::new(),
            pending_live_selection: None,
            last_observed_edit_version: None,
            auto_push_due: None,
            auto_push_last_failed_version: None,
            last_drift_ms: 0.0,
            last_error: None,
            last_applied_rate_ratio: 1.0,
            active_port: dawsu_live_sync::DEFAULT_TOSU_PORT,
            last_auto_switch_path: None,
            was_song_muted_by_sync: false,
            coarse_revision: 0,
        }
    }
}

impl Drop for LiveSyncHandle {
    fn drop(&mut self) {
        self.stop_spawned_tosu();
    }
}

impl LiveSyncHandle {
    pub(crate) fn stop_spawned_tosu(&mut self) {
        if let Some(flag) = self.tosu_launch_cancel.take() {
            flag.store(true, Ordering::Release);
        }
        if let Some(mut child) = self.spawned_tosu.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    pub(crate) fn stop_spawned_tosu_async(&mut self) {
        if let Some(flag) = self.tosu_launch_cancel.take() {
            flag.store(true, Ordering::Release);
        }
        if let Some(mut child) = self.spawned_tosu.take() {
            let _ = std::thread::Builder::new().name("dawsu-tosu-stop".into()).spawn(move || {
                let _ = child.kill();
                let _ = child.wait();
            });
        }
    }

    pub(crate) fn from_preferences(prefs: &Preferences, enable_direct: bool) -> Self {
        let mut handle = Self::default();
        #[cfg(feature = "sync-diagnostics")]
        if enable_direct {
            handle.trace = diagnostics::Trace::for_test_profile();
        }
        handle.direct_allowed = enable_direct;
        handle.active_port = prefs.live_sync_port;
        handle.active_source = if enable_direct && cfg!(windows) { TelemetrySource::Direct } else { TelemetrySource::Tosu };
        if prefs.live_sync_enabled {
            handle.source = Some(LiveSyncSource::start(prefs.live_sync_port, None, enable_direct));
            handle.status = LiveSyncStatus::WaitingForTosu;
        }
        handle
    }

    pub(crate) fn coarse_revision(&self) -> u64 {
        self.coarse_revision
    }

    pub(crate) fn bump_coarse_revision(&mut self) {
        self.coarse_revision = self.coarse_revision.wrapping_add(1);
    }

    pub(crate) fn is_transport_synced(&self, prefs: &Preferences) -> bool {
        prefs.live_sync_enabled && self.status == LiveSyncStatus::Synced && prefs.live_sync_direction != SyncDirection::EditsOnly
    }

    pub(crate) fn on_document_changed(&mut self, prefs: &Preferences, doc: Option<&Document>) {
        #[cfg(feature = "sync-diagnostics")]
        self.trace.record(format!("document_change open={}", doc.is_some()));
        self.clock_lock.reset();
        self.pending_conflicts.clear();
        self.last_orphaned_count = 0;
        self.parse_job = None;
        self.last_drift_ms = 0.0;
        self.last_auto_switch_path = None;
        self.clear_pending_session();
        self.last_observed_edit_version = doc.map(|d| d.composer.history.version());
        self.auto_push_due = None;
        self.auto_push_last_failed_version = None;
        self.recompute_status(prefs, doc);
        self.bump_coarse_revision();
    }

    pub(crate) fn recompute_status(&mut self, prefs: &Preferences, doc: Option<&Document>) -> bool {
        let next = compute_status(prefs.live_sync_enabled && !self.paused, self.connected_v2, self.connected_precise, self.latest_snapshot.as_ref(), doc);
        if next != self.status {
            let left_synced = self.status == LiveSyncStatus::Synced && next != LiveSyncStatus::Synced;
            #[cfg(feature = "sync-diagnostics")]
            self.trace.transition(&next);
            self.status = next;
            // Clear pending Stage 2B diffs on ANY status transition (including MapMismatch -> Synced)
            // so stale deltas from a previous difficulty can never apply to the newly synced map.
            self.pending_live_hitsound_deltas.clear();
            self.pending_live_selection = None;
            if left_synced {
                self.clock_lock.reset();
                self.last_drift_ms = 0.0;
                self.clear_pending_transport();
            }
            self.bump_coarse_revision();
            true
        } else {
            false
        }
    }

    fn clear_pending_session(&mut self) {
        self.clear_pending_transport();
        self.pending_beat_divisor = None;
        self.beat_divisor_push_due = None;
        self.last_snapshot_beat_divisor = None;
        self.pending_live_hitsound_deltas.clear();
        self.pending_live_selection = None;
    }

    fn clear_pending_transport(&mut self) {
        self.last_transport_sample_ns = None;
        self.pending_outbound_uri = None;
        self.seek_landing = None;
        self.last_outbound_uri_at = None;
        self.pending_play_toggle = None;
        self.cycle_triggered = false;
        // A late worker result must never suppress edits on the next difficulty.
        self.outbound_job_is_reload = false;
        self.reload_suppress_until_ns = None;
    }

    pub(crate) fn set_test_synced_inner(&mut self, playing: bool) {
        self.connected_v2 = true;
        self.connected_precise = true;
        self.status = LiveSyncStatus::Synced;
        if playing {
            let _ = self.clock_lock.ingest_sample(0, 1_000.0);
            let _ = self.clock_lock.ingest_sample(20_000_000, 1_020.0);
            let _ = self.clock_lock.ingest_sample(40_000_000, 1_040.0);
        } else {
            self.clock_lock.reset();
        }
        self.bump_coarse_revision();
    }

    #[cfg(test)]
    pub(crate) fn set_test_synced(&mut self, playing: bool) {
        self.set_test_synced_inner(playing);
    }
}

impl Application {
    /// Coarse Live Sync view snapshot for `apps/native`.
    pub fn live_sync_view(&self) -> LiveSyncView {
        let (mismatch_path, mismatch_name) = match &self.plugins.live_sync.status {
            LiveSyncStatus::MapMismatch { active_osu_path, display_name } => {
                ((!active_osu_path.as_os_str().is_empty()).then(|| active_osu_path.clone()), Some(display_name.clone()))
            }
            _ => (None, None),
        };
        LiveSyncView {
            enabled: self.live_sync_runs(),
            paused: self.plugins.live_sync.paused,
            status: self.plugins.live_sync.status.clone(),
            direction: self.shell.preferences.live_sync_direction,
            audio_routing: self.shell.preferences.live_sync_audio_routing,
            offset_ms: self.shell.preferences.live_sync_offset_ms,
            control_osu_play: self.shell.preferences.live_sync_control_osu_play,
            auto_push_edits: self.shell.preferences.live_sync_auto_push_edits,
            auto_switch_diff: self.shell.preferences.live_sync_auto_switch_diff,
            connected_v2: self.plugins.live_sync.connected_v2,
            connected_precise: self.plugins.live_sync.connected_precise,
            active_source: self.plugins.live_sync.active_source,
            direct_reader_available: cfg!(windows) && self.plugins.live_sync.direct_allowed && !self.plugins.live_sync.direct_signatures_missing,
            delivery_status: self.delivery_status(),
            pending_conflict_count: self.dispute_count(),
            conflict_times_ms: self.plugins.live_sync.pending_conflicts.iter().map(|c| c.time_ms).collect(),
            last_orphaned_count: self.plugins.live_sync.last_orphaned_count,
            mismatch_path,
            mismatch_name,
            last_error: self.plugins.live_sync.last_error.clone(),
            port: if self.plugins.live_sync.active_port != 0 {
                self.plugins.live_sync.active_port
            } else if self.shell.preferences.live_sync_port != 0 {
                self.shell.preferences.live_sync_port
            } else {
                dawsu_live_sync::DEFAULT_TOSU_PORT
            },
            tosu_path: self.shell.preferences.live_sync_tosu_path.clone(),
            tosu_not_found: self.plugins.live_sync.tosu_not_found,
        }
    }

    /// Latest follower drift in milliseconds (direct getter — never bumps `view_revision`).
    pub fn live_sync_drift_ms(&self) -> f64 {
        self.plugins.live_sync.last_drift_ms
    }

    /// True while Live Sync's `osu!stable` leader is actively playing (used to keep `VisualOnly`
    /// playhead tracking at 60 Hz even when `dawsu!` audio is paused).
    pub fn live_sync_is_playing(&self) -> bool {
        self.plugins.live_sync.is_transport_synced(&self.shell.preferences) && self.plugins.live_sync.clock_lock.transport() == TransportState::Playing
    }

    /// Observed leader inter-packet interval while playing, in milliseconds (if measured).
    pub fn live_sync_tick_ms(&self) -> Option<f64> {
        self.plugins.live_sync.clock_lock.observed_tick_ms()
    }

    /// Registers an immediate UI wake callback (e.g. `egui::Context::request_repaint`) invoked by
    /// Live Sync telemetry and the MIDI listener. Register before selecting a MIDI port.
    pub fn set_live_sync_wake(&mut self, wake: WakeCallback) {
        self.keysound.midi_recorder.listener.wake = Some(wake.clone());
        self.plugins.live_sync.wake = Some(wake);
        if self.shell.preferences.live_sync_enabled && self.plugins.live_sync.source.is_some() {
            let port = if self.plugins.live_sync.active_port != 0 { self.plugins.live_sync.active_port } else { dawsu_live_sync::DEFAULT_TOSU_PORT };
            let enable_direct = !self.is_isolated_live_sync_root();
            if let Some(old) = self.plugins.live_sync.source.take() {
                old.shutdown_async();
            }
            self.plugins.live_sync.source = Some(LiveSyncSource::start(port, self.plugins.live_sync.wake.clone(), enable_direct));
        }
    }

    /// Switched on, and not paused by an open project.
    pub(crate) fn live_sync_runs(&self) -> bool {
        self.shell.preferences.live_sync_enabled && !self.plugins.live_sync.paused
    }

    /// osu! has the map open, never the project's copy of it, so Live Sync rests while a project
    /// file is open. The mapper's choice stays for the next map.
    pub(crate) fn pause_live_sync(&mut self, paused: bool) {
        if self.plugins.live_sync.paused == paused {
            return;
        }
        let enabled = self.shell.preferences.live_sync_enabled;
        self.plugins.live_sync.paused = false;
        if enabled {
            self.set_live_sync_enabled(!paused);
            // That also wrote the switch down as the mapper's choice.
            self.shell.preferences.live_sync_enabled = true;
            self.save_preferences();
        }
        self.plugins.live_sync.paused = paused;
        self.plugins.live_sync.bump_coarse_revision();
    }

    pub fn set_live_sync_enabled(&mut self, enabled: bool) {
        if self.plugins.live_sync.paused {
            return;
        }
        if self.shell.preferences.live_sync_enabled == enabled && self.plugins.live_sync.source.is_some() == enabled {
            return;
        }
        #[cfg(feature = "sync-diagnostics")]
        self.plugins.live_sync.trace.record(format!("sync_enabled={enabled}"));
        if !enabled {
            self.set_live_reload_on_return(false);
        }
        self.shell.preferences.live_sync_enabled = enabled;
        self.plugins.live_sync.last_error = None;
        if enabled {
            let port = if self.shell.preferences.live_sync_port == 0 { dawsu_live_sync::DEFAULT_TOSU_PORT } else { self.shell.preferences.live_sync_port };
            let enable_direct = !self.is_isolated_live_sync_root();
            self.plugins.live_sync.active_port = port;
            self.plugins.live_sync.source = Some(LiveSyncSource::start(port, self.plugins.live_sync.wake.clone(), enable_direct));
            self.plugins.live_sync.connected_v2 = false;
            self.plugins.live_sync.connected_precise = false;
            self.plugins.live_sync.active_source = if enable_direct && cfg!(windows) { TelemetrySource::Direct } else { TelemetrySource::Tosu };
            self.plugins.live_sync.direct_signatures_missing = false;
            self.plugins.live_sync.last_precise_tick_ns = None;
            self.plugins.live_sync.tosu_not_found = false;
            self.plugins.live_sync.tosu_launch_attempted = false;
            self.plugins.live_sync.last_observed_seek_rev = self.playback.playhead_seek_revision;
            self.plugins.live_sync.clear_pending_session();
            self.plugins.live_sync.last_observed_edit_version = self.doc_session.document.as_ref().map(|d| d.composer.history.version());
            self.plugins.live_sync.auto_push_due = None;
            self.plugins.live_sync.auto_push_last_failed_version = None;
            self.plugins.live_sync.latest_snapshot = None;
            self.plugins.live_sync.clock_lock.reset();
            self.plugins.live_sync.last_drift_ms = 0.0;
            self.plugins.live_sync.status = LiveSyncStatus::WaitingForTosu;
            if !cfg!(windows) {
                self.spawn_tosu_auto_launch();
            }
        } else {
            if let Some(source) = self.plugins.live_sync.source.take() {
                source.shutdown_async();
            }
            self.plugins.live_sync.tosu_launch_job = None;
            self.plugins.live_sync.tosu_launch_attempted = false;
            self.plugins.live_sync.tosu_not_found = false;
            self.plugins.live_sync.direct_signatures_missing = false;
            self.plugins.live_sync.stop_spawned_tosu_async();
            self.plugins.live_sync.connected_v2 = false;
            self.plugins.live_sync.connected_precise = false;
            self.plugins.live_sync.last_precise_tick_ns = None;
            self.plugins.live_sync.clear_pending_session();
            self.plugins.live_sync.auto_push_due = None;
            self.plugins.live_sync.auto_push_last_failed_version = None;
            self.plugins.live_sync.latest_snapshot = None;
            self.plugins.live_sync.clock_lock.reset();
            self.plugins.live_sync.last_drift_ms = 0.0;
            self.plugins.live_sync.last_auto_switch_path = None;
            self.plugins.live_sync.parse_job = None;
            self.plugins.live_sync.status = LiveSyncStatus::Off;
            self.reset_live_sync_rate_ratio();
            self.refresh_live_sync_audio_gains(true);
            self.sync_live_sync_audio_cycle();
        }
        self.plugins.live_sync.bump_coarse_revision();
        self.save_preferences();
    }

    /// Non-destructive song-bus mute flag used by [`Application::playback_song_gain`].
    pub(crate) fn live_sync_mutes_song(&self) -> bool {
        self.plugins.live_sync.is_transport_synced(&self.shell.preferences)
            && matches!(self.shell.preferences.live_sync_audio_routing, SyncAudioRouting::SongInOsu | SyncAudioRouting::VisualOnly)
            && (self.is_playing() || self.plugins.live_sync.clock_lock.transport() == TransportState::Playing)
    }

    /// Non-destructive hitsound-bus mute flag while synced in `VisualOnly` mode.
    pub(crate) fn live_sync_mutes_hitsounds(&self) -> bool {
        self.plugins.live_sync.is_transport_synced(&self.shell.preferences)
            && self.shell.preferences.live_sync_audio_routing == SyncAudioRouting::VisualOnly
            && (self.is_playing() || self.plugins.live_sync.clock_lock.transport() == TransportState::Playing)
    }

    /// Stops playback at exact `target_ms`, resets any micro-rate trim, and bypasses
    /// `preferences.return_on_stop` so the playhead stays locked to `osu!stable`.
    pub(crate) fn pause_for_live_sync(&mut self, target_ms: f64) {
        self.jobs.pending_play_on_song = false;
        let clamped = if target_ms.is_finite() { target_ms.clamp(0.0, self.duration_ms()) } else { 0.0 };
        self.playback.playback_start = clamped;
        if let Some(sim) = &mut self.playback.simulated_playing {
            *sim = false;
        }
        self.plugins.live_sync.last_applied_rate_ratio = 1.0;
        if let Some(a) = &self.playback.audio {
            a.set_sync_rate_ratio(1.0);
            a.play(false);
            a.seek(clamped);
            a.gains(self.playback_song_gain(), self.shell.preferences.master_gain);
            a.hitsound_gain(self.playback_hitsound_gain());
        }
        self.plugins.live_sync.was_song_muted_by_sync = self.live_sync_mutes_song();
        self.playback.playhead_seek_revision = self.playback.playhead_seek_revision.wrapping_add(1);
        self.plugins.live_sync.last_observed_seek_rev = self.playback.playhead_seek_revision;
    }

    /// Starts playback (or moves the playhead silently in `VisualOnly` mode) at `target_ms` and `rate`.
    pub(crate) fn start_for_live_sync(&mut self, target_ms: f64, rate: f64) {
        if self.doc_session.document.is_none() {
            return;
        }
        let clamped_ms = if target_ms.is_finite() { target_ms.clamp(0.0, self.duration_ms()) } else { 0.0 };
        let clamped_rate = if rate.is_finite() { rate.clamp(0.25, 1.5) } else { 1.0 };
        if (self.playback.playback_speed - clamped_rate).abs() > 0.005 {
            self.playback.playback_speed = if (clamped_rate - 1.0).abs() < 0.001 { 1.0 } else { clamped_rate };
            self.sync_audio();
        }
        if self.shell.preferences.live_sync_audio_routing == SyncAudioRouting::VisualOnly {
            if self.is_playing() {
                self.pause_for_live_sync(clamped_ms);
            } else {
                self.set_playback_position(clamped_ms);
                self.plugins.live_sync.last_observed_seek_rev = self.playback.playhead_seek_revision;
            }
            return;
        }
        if self.is_playing() && (self.position_ms() - clamped_ms).abs() <= 40.0 {
            return;
        }
        self.set_playback_position(clamped_ms);
        self.plugins.live_sync.last_observed_seek_rev = self.playback.playhead_seek_revision;
        self.playback.return_position = clamped_ms;
        if self.jobs.song_loading {
            self.jobs.pending_play_on_song = true;
            return;
        }
        self.sync_edited_schedule();
        if let Some(sim) = &mut self.playback.simulated_playing {
            *sim = true;
        }
        self.plugins.live_sync.last_applied_rate_ratio = 1.0;
        if let Some(a) = &self.playback.audio {
            a.set_sync_rate_ratio(1.0);
            a.gains(self.playback_song_gain(), self.shell.preferences.master_gain);
            a.hitsound_gain(self.playback_hitsound_gain());
            a.play(true);
        }
        self.plugins.live_sync.was_song_muted_by_sync = self.live_sync_mutes_song();
        #[cfg(test)]
        {
            self.playback.started_play_count += 1;
        }
    }

    /// Non-blocking per-frame Live Sync poll called from [`Application::poll`].
    pub(crate) fn poll_live_sync(&mut self) {
        #[cfg(feature = "sync-diagnostics")]
        self.trace_live_sync_frame();
        self.poll_live_sync_outbound();
        self.poll_live_sync_tosu_launch();
        self.poll_live_sync_disk_merge();

        if !self.live_sync_runs() {
            self.plugins.live_sync.last_observed_seek_rev = self.playback.playhead_seek_revision;
            self.plugins.live_sync.pending_outbound_uri = None;
            return;
        }
        if self.plugins.live_sync.simulated_source {
            return self.apply_live_sync_events(Vec::new());
        }
        let allow_auto_tosu = !cfg!(windows) || self.plugins.live_sync.direct_signatures_missing;
        if allow_auto_tosu && !self.plugins.live_sync.connected_v2 && !self.plugins.live_sync.tosu_launch_attempted {
            self.spawn_tosu_auto_launch();
        }
        let desired_port = if self.shell.preferences.live_sync_port == 0 { dawsu_live_sync::DEFAULT_TOSU_PORT } else { self.shell.preferences.live_sync_port };
        if self.plugins.live_sync.source.is_none() || self.plugins.live_sync.active_port != desired_port {
            let enable_direct = !self.is_isolated_live_sync_root();
            if let Some(old) = self.plugins.live_sync.source.take() {
                old.shutdown_async();
            }
            self.plugins.live_sync.active_port = desired_port;
            self.plugins.live_sync.source = Some(LiveSyncSource::start(desired_port, self.plugins.live_sync.wake.clone(), enable_direct));
        }

        let mut events = Vec::new();
        if let Some(source) = self.plugins.live_sync.source.as_mut() {
            while let Some(ev) = source.try_recv() {
                events.push(ev);
            }
        }

        self.apply_live_sync_events(events);
    }

    fn apply_live_sync_events(&mut self, events: Vec<LiveSyncEvent>) {
        let mut status_dirty = false;
        let mut samples: Vec<(i64, f64)> = Vec::new();
        let mut live_divisor_update: Option<u32> = None;
        for ev in events {
            #[cfg(feature = "sync-diagnostics")]
            self.plugins.live_sync.trace.observe(&ev);
            match ev {
                LiveSyncEvent::Connected { endpoint, source } => {
                    if self.plugins.live_sync.active_source != source {
                        self.plugins.live_sync.active_source = source;
                        self.plugins.live_sync.last_transport_sample_ns = None;
                        self.plugins.live_sync.clock_lock.reset();
                        self.plugins.live_sync.last_precise_tick_ns = None;
                        samples.clear();
                        self.plugins.live_sync.bump_coarse_revision();
                    }
                    if source == TelemetrySource::Direct && self.plugins.live_sync.direct_signatures_missing {
                        self.plugins.live_sync.direct_signatures_missing = false;
                        self.plugins.live_sync.bump_coarse_revision();
                    }
                    match endpoint {
                        Endpoint::V2 => self.plugins.live_sync.connected_v2 = true,
                        Endpoint::Precise => self.plugins.live_sync.connected_precise = true,
                    }
                    status_dirty = true;
                }
                LiveSyncEvent::Disconnected { endpoint, source } => {
                    if source == self.plugins.live_sync.active_source {
                        if source == TelemetrySource::Direct {
                            self.plugins.live_sync.connected_v2 = false;
                            self.plugins.live_sync.connected_precise = false;
                            self.plugins.live_sync.last_precise_tick_ns = None;
                            self.plugins.live_sync.latest_snapshot = None;
                            self.plugins.live_sync.last_snapshot_beat_divisor = None;
                            self.plugins.live_sync.pending_live_hitsound_deltas.clear();
                            self.plugins.live_sync.pending_live_selection = None;
                            self.plugins.live_sync.reload_suppress_until_ns = None;
                        } else {
                            match endpoint {
                                Endpoint::V2 => {
                                    self.plugins.live_sync.connected_v2 = false;
                                    self.plugins.live_sync.latest_snapshot = None;
                                }
                                Endpoint::Precise => self.plugins.live_sync.connected_precise = false,
                            }
                        }
                        status_dirty = true;
                    }
                }
                LiveSyncEvent::V2Snapshot { snapshot, received_at, source } => {
                    if self.plugins.live_sync.active_source != source {
                        self.plugins.live_sync.active_source = source;
                        self.plugins.live_sync.last_transport_sample_ns = None;
                        self.plugins.live_sync.clock_lock.reset();
                        self.plugins.live_sync.last_precise_tick_ns = None;
                        samples.clear();
                        self.plugins.live_sync.bump_coarse_revision();
                    }
                    if source == TelemetrySource::Direct && self.plugins.live_sync.direct_signatures_missing {
                        self.plugins.live_sync.direct_signatures_missing = false;
                        self.plugins.live_sync.bump_coarse_revision();
                    }
                    self.plugins.live_sync.connected_v2 = true;
                    let snapshot = *snapshot;
                    let arrival_ns = dawsu_audio::dll::monotonic_rel_ns(received_at);
                    let precise_fresh = self.plugins.live_sync.last_precise_tick_ns.is_some_and(|t| arrival_ns.saturating_sub(t) < 250_000_000);
                    if !precise_fresh && let Some(live_ms) = snapshot.live_time_ms {
                        samples.push((arrival_ns, live_ms));
                    }
                    if let Some(div) = snapshot.live_beat_divisor
                        && self.plugins.live_sync.last_snapshot_beat_divisor != Some(div)
                    {
                        self.plugins.live_sync.last_snapshot_beat_divisor = Some(div);
                        live_divisor_update = Some(div);
                    }
                    let beatmap_changed =
                        self.plugins.live_sync.latest_snapshot.as_ref().and_then(|s| s.beatmap_file.as_deref()) != snapshot.beatmap_file.as_deref();
                    if beatmap_changed {
                        #[cfg(feature = "sync-diagnostics")]
                        self.plugins.live_sync.trace.record("leader_map_changed".into());
                        self.plugins.live_sync.pending_live_hitsound_deltas.clear();
                        self.plugins.live_sync.pending_live_selection = None;
                    }
                    self.plugins.live_sync.latest_snapshot = Some(snapshot);
                    self.plugins.live_sync.tosu_not_found = false;
                    status_dirty = true;
                }
                LiveSyncEvent::PreciseTick { current_time_ms, received_at, source } => {
                    if self.plugins.live_sync.active_source != source {
                        self.plugins.live_sync.active_source = source;
                        self.plugins.live_sync.last_transport_sample_ns = None;
                        self.plugins.live_sync.clock_lock.reset();
                        samples.clear();
                        self.plugins.live_sync.bump_coarse_revision();
                    }
                    self.plugins.live_sync.connected_precise = true;
                    let arrival_ns = dawsu_audio::dll::monotonic_rel_ns(received_at);
                    self.plugins.live_sync.last_precise_tick_ns = Some(arrival_ns);
                    samples.push((arrival_ns, current_time_ms));
                }
                LiveSyncEvent::LiveEditorDiff { diff, source, .. } => {
                    let active_bm = self.plugins.live_sync.latest_snapshot.as_ref().and_then(|s| s.beatmap_file.as_deref());
                    let bm_matches =
                        active_bm.is_some_and(|bm| if cfg!(windows) { bm.eq_ignore_ascii_case(&diff.beatmap_file) } else { bm == diff.beatmap_file });
                    if source == self.plugins.live_sync.active_source && bm_matches {
                        let diff = *diff;
                        self.plugins.live_sync.pending_live_hitsound_deltas.extend(diff.hitsound_deltas);
                        if let Some(sel) = diff.selection_changed {
                            self.plugins.live_sync.pending_live_selection = Some(sel);
                        }
                    }
                }
                LiveSyncEvent::DirectSignaturesMissing => {
                    if !self.plugins.live_sync.direct_signatures_missing {
                        self.plugins.live_sync.direct_signatures_missing = true;
                        self.plugins.live_sync.bump_coarse_revision();
                        self.bump_view_revision();
                        self.spawn_tosu_auto_launch();
                    }
                }
            }
        }

        if status_dirty {
            let changed = self.plugins.live_sync.recompute_status(&self.shell.preferences, self.doc_session.document.as_ref());
            if changed {
                if self.plugins.live_sync.status != LiveSyncStatus::Synced {
                    self.reset_live_sync_rate_ratio();
                }
                self.sync_live_sync_audio_cycle();
                self.bump_view_revision();
            }
            self.maybe_auto_switch_live_sync_diff();
        }

        if let Some(div) = live_divisor_update
            && self.plugins.live_sync.status == LiveSyncStatus::Synced
        {
            self.apply_live_beat_divisor(div);
        }
        let now_ns = dawsu_audio::monotonic_now_ns();
        self.flush_live_sync_editor_diffs(now_ns);

        if self.plugins.live_sync.is_transport_synced(&self.shell.preferences) {
            self.capture_pending_user_seek(now_ns);
            samples.sort_by_key(|(ns, _)| *ns);
            let offset_ms = f64::from(self.shell.preferences.live_sync_offset_ms);
            for (arrival_ns, live_ms) in samples {
                self.ingest_live_sync_sample(arrival_ns, live_ms, offset_ms);
            }

            let now_ns = dawsu_audio::monotonic_now_ns();
            if self.holding_seek_position() {
                self.plugins.live_sync.last_drift_ms = 0.;
            } else if self.shell.preferences.live_sync_audio_routing == SyncAudioRouting::VisualOnly {
                self.poll_visual_follow(now_ns, offset_ms);
            } else {
                let audible_ms = self.playback.audio.as_ref().and_then(|a| a.audible_song_ms(now_ns)).unwrap_or_else(|| self.position_ms());
                let action = self.plugins.live_sync.clock_lock.evaluate_drift(now_ns, audible_ms, offset_ms, self.is_playing());
                self.plugins.live_sync.last_drift_ms = self.plugins.live_sync.clock_lock.last_drift_ms();
                // `evaluate_drift` already applied `offset_ms` to `target_ms`; pass 0.0 here so it is never doubled.
                self.apply_live_sync_action(action, 0.0);
            }

            self.poll_pending_play(now_ns);
            self.poll_live_sync_cycle(now_ns);
            self.flush_pending_outbound_uri(now_ns);
        } else if (self.plugins.live_sync.last_applied_rate_ratio - 1.0).abs() > 1e-4 {
            self.reset_live_sync_rate_ratio();
        }

        self.refresh_live_sync_audio_gains(false);
        self.poll_live_sync_auto_push();
    }

    pub(crate) fn apply_live_sync_action(&mut self, action: SyncAction, offset_ms: f64) {
        match action {
            SyncAction::None => {}
            SyncAction::StartPlayback { target_ms, rate } => {
                // A batch of landing ticks may arrive before the queued pause is dispatched.
                if self.plugins.live_sync.pending_play_toggle != Some(false) && self.plugins.live_sync.pending_outbound_uri.is_none() {
                    self.start_for_live_sync((target_ms + offset_ms).max(0.0), rate);
                }
            }
            SyncAction::PausePlayback { target_ms } => {
                if self.plugins.live_sync.pending_play_toggle != Some(true) {
                    self.pause_for_live_sync((target_ms + offset_ms).max(0.0));
                }
            }
            SyncAction::SetRate(rate) => {
                let clamped = rate.clamp(0.25, 1.5);
                if (self.playback.playback_speed - clamped).abs() > 0.005 {
                    self.playback.playback_speed = if (clamped - 1.0).abs() < 0.001 { 1.0 } else { clamped };
                    self.sync_audio();
                    self.bump_view_revision();
                }
            }
            SyncAction::SetRateRatio(ratio) => {
                if self.shell.preferences.live_sync_audio_routing != SyncAudioRouting::VisualOnly
                    && (ratio - self.plugins.live_sync.last_applied_rate_ratio).abs() > 1e-4
                {
                    self.plugins.live_sync.last_applied_rate_ratio = ratio;
                    if let Some(a) = &self.playback.audio {
                        a.set_sync_rate_ratio(ratio);
                    }
                }
            }
            SyncAction::HardSeek { target_ms } => {
                if self.plugins.live_sync.pending_outbound_uri.is_none() {
                    self.set_playback_position((target_ms + offset_ms).max(0.0));
                    self.plugins.live_sync.last_observed_seek_rev = self.playback.playhead_seek_revision;
                }
            }
        }
    }

    pub(crate) fn reset_live_sync_rate_ratio(&mut self) {
        self.plugins.live_sync.last_applied_rate_ratio = 1.0;
        if let Some(a) = &self.playback.audio {
            a.set_sync_rate_ratio(1.0);
        }
    }

    pub(crate) fn refresh_live_sync_audio_gains(&mut self, force: bool) {
        let muted = self.live_sync_mutes_song();
        if force || muted != self.plugins.live_sync.was_song_muted_by_sync {
            self.plugins.live_sync.was_song_muted_by_sync = muted;
            if let Some(a) = &self.playback.audio {
                a.gains(self.playback_song_gain(), self.shell.preferences.master_gain);
                a.hitsound_gain(self.playback_hitsound_gain());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_uses_the_source_capability_chosen_at_startup() {
        let mut app = Application::headless();
        assert!(!app.live_sync_view().direct_reader_available);
        let prefs = Preferences { live_sync_enabled: false, ..Default::default() };
        app.plugins.live_sync = LiveSyncHandle::from_preferences(&prefs, true);
        assert_eq!(app.live_sync_view().direct_reader_available, cfg!(windows));
        app.plugins.live_sync.direct_signatures_missing = true;
        assert!(!app.live_sync_view().direct_reader_available);
    }

    #[test]
    fn visual_follow_holds_the_local_drag_through_stale_ticks_and_resumes_on_landing() {
        let mut app = Application::headless();
        app.shell.preferences.live_sync_direction = SyncDirection::Bidirectional;
        app.shell.preferences.live_sync_audio_routing = SyncAudioRouting::VisualOnly;
        app.set_live_sync_synced_for_tests(true, true);
        let now = dawsu_audio::monotonic_now_ns();
        app.seek_timeline(2_500.);
        app.ingest_live_sync_sample(now + 8_000_000, 1_048., 0.);
        app.poll_visual_follow(now + 16_000_000, 0.);
        assert_eq!(app.position_ms(), 2_500., "a stale tick must not overwrite the drag");
        let release = now + 20_000_000;
        app.plugins.live_sync.clock_lock.await_outbound_seek(release, 2_500., 500_000_000, false);
        app.ingest_live_sync_sample(release + 8_000_000, 1_068., 0.);
        app.poll_visual_follow(release + 16_000_000, 0.);
        assert_eq!(app.position_ms(), 2_500., "keep the target until the seek lands");
        app.ingest_live_sync_sample(release + 24_000_000, 2_500., 0.);
        app.poll_visual_follow(release + 32_000_000, 0.);
        assert!((app.position_ms() - 2_508.).abs() < 1.);
        assert!(!app.is_playing());
    }
}

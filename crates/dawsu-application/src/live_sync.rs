//! Layer 6 orchestration for `osu!stable` Editor Live Sync.
//!
//! Owns [`LiveSyncHandle`] (`pub(crate)` on [`Application`]), drains non-blocking `tosu` WebSocket
//! events in [`Application::poll`], drives [`ClockLock`] + [`AudioEngine::set_sync_rate_ratio`],
//! gates non-destructive song-bus muting in `SongInOsu` mode, and dispatches Phase 2 outbound
//! `osu://edit/` seeks and opt-in `Space` Play/Pause commands off the UI thread.

use crate::live_sync_merge::{DiskParseOutcome, compute_status, expected_window_title_for_doc};
use crate::osu_link::tosu_launch::TosuLaunchOutcome;
use crate::{Application, Document, Preferences};
use dawsu_live_sync::{
    ClockLock, Endpoint, LiveSyncClient, LiveSyncStatus, OUTBOUND_ECHO_SUPPRESS_NS, OUTBOUND_PLAY_SUPPRESS_NS, SyncAction, SyncAudioRouting, SyncConflict,
    SyncDirection, TosuSnapshot, TransportState, WakeCallback, WsEvent, apply_conflict_resolution,
};
use std::path::PathBuf;
use std::process::Child;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

/// Read-only snapshot of coarse Live Sync state exposed to `apps/native` via `ViewStateToken`.
///
/// Does not carry 60 Hz drift values (read those directly through [`Application::live_sync_drift_ms`]).
#[derive(Clone, Debug, PartialEq)]
pub struct LiveSyncView {
    pub enabled: bool,
    pub status: LiveSyncStatus,
    pub direction: SyncDirection,
    pub audio_routing: SyncAudioRouting,
    pub offset_ms: f32,
    pub control_osu_play: bool,
    pub auto_push_edits: bool,
    pub auto_switch_diff: bool,
    pub connected_v2: bool,
    pub connected_precise: bool,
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
    client: Option<LiveSyncClient>,
    wake: Option<WakeCallback>,
    pub(crate) clock_lock: ClockLock,
    latest_snapshot: Option<TosuSnapshot>,
    pub(crate) status: LiveSyncStatus,
    connected_v2: bool,
    connected_precise: bool,
    pub(crate) pending_conflicts: Vec<SyncConflict>,
    pub(crate) last_orphaned_count: usize,
    pub(crate) parse_job: Option<mpsc::Receiver<DiskParseOutcome>>,
    pub(crate) outbound_job: Option<mpsc::Receiver<Result<(), String>>>,
    pub(crate) tosu_launch_job: Option<mpsc::Receiver<TosuLaunchOutcome>>,
    pub(crate) tosu_launch_cancel: Option<Arc<AtomicBool>>,
    pub(crate) spawned_tosu: Option<Child>,
    pub(crate) tosu_launch_attempted: bool,
    pub(crate) tosu_not_found: bool,
    last_precise_tick_ns: Option<i64>,
    last_observed_seek_rev: u64,
    pending_outbound_seek: Option<(f64, Instant)>,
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
            client: None,
            wake: None,
            clock_lock: ClockLock::new(),
            latest_snapshot: None,
            status: LiveSyncStatus::Off,
            connected_v2: false,
            connected_precise: false,
            pending_conflicts: Vec::new(),
            last_orphaned_count: 0,
            parse_job: None,
            outbound_job: None,
            tosu_launch_job: None,
            tosu_launch_cancel: None,
            spawned_tosu: None,
            tosu_launch_attempted: false,
            tosu_not_found: false,
            last_precise_tick_ns: None,
            last_observed_seek_rev: 0,
            pending_outbound_seek: None,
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

    pub(crate) fn from_preferences(prefs: &Preferences) -> Self {
        let mut handle = Self::default();
        handle.active_port = prefs.live_sync_port;
        if prefs.live_sync_enabled {
            handle.client = Some(LiveSyncClient::start(prefs.live_sync_port));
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
        self.clock_lock.reset();
        self.pending_conflicts.clear();
        self.last_orphaned_count = 0;
        self.parse_job = None;
        self.last_drift_ms = 0.0;
        self.last_auto_switch_path = None;
        self.last_observed_edit_version = doc.map(|d| d.composer.history.version());
        self.auto_push_due = None;
        self.auto_push_last_failed_version = None;
        self.recompute_status(prefs, doc);
        self.bump_coarse_revision();
    }

    pub(crate) fn recompute_status(&mut self, prefs: &Preferences, doc: Option<&Document>) -> bool {
        let next = compute_status(prefs.live_sync_enabled, self.connected_v2, self.connected_precise, self.latest_snapshot.as_ref(), doc);
        if next != self.status {
            let left_synced = self.status == LiveSyncStatus::Synced && next != LiveSyncStatus::Synced;
            self.status = next;
            if left_synced {
                self.clock_lock.reset();
                self.last_drift_ms = 0.0;
            }
            self.bump_coarse_revision();
            true
        } else {
            false
        }
    }

    #[cfg(test)]
    pub(crate) fn set_test_synced(&mut self, playing: bool) {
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
}

impl Application {
    /// Coarse Live Sync view snapshot for `apps/native`.
    pub fn live_sync_view(&self) -> LiveSyncView {
        let (mismatch_path, mismatch_name) = match &self.live_sync.status {
            LiveSyncStatus::MapMismatch { active_osu_path, display_name } => {
                ((!active_osu_path.as_os_str().is_empty()).then(|| active_osu_path.clone()), Some(display_name.clone()))
            }
            _ => (None, None),
        };
        LiveSyncView {
            enabled: self.preferences.live_sync_enabled,
            status: self.live_sync.status.clone(),
            direction: self.preferences.live_sync_direction,
            audio_routing: self.preferences.live_sync_audio_routing,
            offset_ms: self.preferences.live_sync_offset_ms,
            control_osu_play: self.preferences.live_sync_control_osu_play,
            auto_push_edits: self.preferences.live_sync_auto_push_edits,
            auto_switch_diff: self.preferences.live_sync_auto_switch_diff,
            connected_v2: self.live_sync.connected_v2,
            connected_precise: self.live_sync.connected_precise,
            pending_conflict_count: self.live_sync.pending_conflicts.len(),
            conflict_times_ms: self.live_sync.pending_conflicts.iter().map(|c| c.time_ms).collect(),
            last_orphaned_count: self.live_sync.last_orphaned_count,
            mismatch_path,
            mismatch_name,
            last_error: self.live_sync.last_error.clone(),
            port: if self.live_sync.active_port != 0 {
                self.live_sync.active_port
            } else if self.preferences.live_sync_port != 0 {
                self.preferences.live_sync_port
            } else {
                dawsu_live_sync::DEFAULT_TOSU_PORT
            },
            tosu_path: self.preferences.live_sync_tosu_path.clone(),
            tosu_not_found: self.live_sync.tosu_not_found,
        }
    }

    /// Latest follower drift in milliseconds (direct getter — never bumps `view_revision`).
    pub fn live_sync_drift_ms(&self) -> f64 {
        self.live_sync.last_drift_ms
    }

    /// True while Live Sync's `osu!stable` leader is actively playing (used to keep `VisualOnly`
    /// playhead tracking at 60 Hz even when `dawsu!` audio is paused).
    pub fn live_sync_is_playing(&self) -> bool {
        self.live_sync.is_transport_synced(&self.preferences) && self.live_sync.clock_lock.transport() == TransportState::Playing
    }

    /// Observed `tosu` inter-packet interval while playing, in milliseconds (if measured).
    pub fn live_sync_tick_ms(&self) -> Option<f64> {
        self.live_sync.clock_lock.observed_tick_ms()
    }

    /// Registers an immediate UI wake callback (e.g. `egui::Context::request_repaint`) invoked by
    /// the Live Sync WebSocket worker threads on every incoming `tosu` frame.
    pub fn set_live_sync_wake(&mut self, wake: WakeCallback) {
        self.live_sync.wake = Some(wake);
        if self.preferences.live_sync_enabled && self.live_sync.client.is_some() {
            let port = if self.live_sync.active_port != 0 { self.live_sync.active_port } else { dawsu_live_sync::DEFAULT_TOSU_PORT };
            if let Some(old) = self.live_sync.client.take() {
                old.shutdown_async();
            }
            self.live_sync.client = Some(LiveSyncClient::start_with_wake(port, self.live_sync.wake.clone()));
        }
    }

    pub fn set_live_sync_enabled(&mut self, enabled: bool) {
        if self.preferences.live_sync_enabled == enabled && self.live_sync.client.is_some() == enabled {
            return;
        }
        self.preferences.live_sync_enabled = enabled;
        self.live_sync.last_error = None;
        if enabled {
            let port = if self.preferences.live_sync_port == 0 { dawsu_live_sync::DEFAULT_TOSU_PORT } else { self.preferences.live_sync_port };
            self.live_sync.active_port = port;
            self.live_sync.client = Some(LiveSyncClient::start_with_wake(port, self.live_sync.wake.clone()));
            self.live_sync.connected_v2 = false;
            self.live_sync.connected_precise = false;
            self.live_sync.last_precise_tick_ns = None;
            self.live_sync.tosu_not_found = false;
            self.live_sync.tosu_launch_attempted = false;
            self.live_sync.last_observed_seek_rev = self.playhead_seek_revision;
            self.live_sync.pending_outbound_seek = None;
            self.live_sync.last_observed_edit_version = self.document.as_ref().map(|d| d.composer.history.version());
            self.live_sync.auto_push_due = None;
            self.live_sync.auto_push_last_failed_version = None;
            self.live_sync.latest_snapshot = None;
            self.live_sync.clock_lock.reset();
            self.live_sync.last_drift_ms = 0.0;
            self.live_sync.status = LiveSyncStatus::WaitingForTosu;
            self.spawn_tosu_auto_launch();
        } else {
            if let Some(client) = self.live_sync.client.take() {
                client.shutdown_async();
            }
            self.live_sync.tosu_launch_job = None;
            self.live_sync.tosu_launch_attempted = false;
            self.live_sync.tosu_not_found = false;
            self.live_sync.stop_spawned_tosu_async();
            self.live_sync.connected_v2 = false;
            self.live_sync.connected_precise = false;
            self.live_sync.last_precise_tick_ns = None;
            self.live_sync.pending_outbound_seek = None;
            self.live_sync.auto_push_due = None;
            self.live_sync.auto_push_last_failed_version = None;
            self.live_sync.latest_snapshot = None;
            self.live_sync.clock_lock.reset();
            self.live_sync.last_drift_ms = 0.0;
            self.live_sync.last_auto_switch_path = None;
            self.live_sync.parse_job = None;
            self.live_sync.status = LiveSyncStatus::Off;
            self.reset_live_sync_rate_ratio();
            self.refresh_live_sync_audio_gains(true);
        }
        self.live_sync.bump_coarse_revision();
        self.save_preferences();
    }

    pub fn set_live_sync_direction(&mut self, dir: SyncDirection) {
        if self.preferences.live_sync_direction == dir {
            return;
        }
        self.preferences.live_sync_direction = dir;
        if dir == SyncDirection::EditsOnly {
            self.live_sync.clock_lock.reset();
            self.live_sync.last_drift_ms = 0.0;
            self.reset_live_sync_rate_ratio();
            self.refresh_live_sync_audio_gains(true);
        }
        self.live_sync.bump_coarse_revision();
        self.save_preferences();
    }

    pub fn set_live_sync_audio_routing(&mut self, routing: SyncAudioRouting) {
        if self.preferences.live_sync_audio_routing == routing {
            return;
        }
        self.preferences.live_sync_audio_routing = routing;
        if routing == SyncAudioRouting::VisualOnly && self.live_sync.is_transport_synced(&self.preferences) && self.is_playing() {
            let pos = self.position_ms();
            self.pause_for_live_sync(pos);
        }
        self.refresh_live_sync_audio_gains(true);
        self.live_sync.bump_coarse_revision();
        self.save_preferences();
    }

    pub fn set_live_sync_offset_ms(&mut self, offset_ms: f32) {
        let clamped = if offset_ms.is_finite() { offset_ms.clamp(-150.0, 150.0) } else { 0.0 };
        if (self.preferences.live_sync_offset_ms - clamped).abs() < 1e-4 {
            return;
        }
        self.preferences.live_sync_offset_ms = clamped;
        self.live_sync.bump_coarse_revision();
        self.save_preferences();
    }

    pub fn set_live_sync_control_osu_play(&mut self, enabled: bool) {
        if self.preferences.live_sync_control_osu_play == enabled {
            return;
        }
        self.preferences.live_sync_control_osu_play = enabled;
        self.live_sync.bump_coarse_revision();
        self.save_preferences();
    }

    pub fn set_live_sync_auto_push_edits(&mut self, enabled: bool) {
        if self.preferences.live_sync_auto_push_edits == enabled {
            return;
        }
        self.preferences.live_sync_auto_push_edits = enabled;
        if !enabled {
            self.live_sync.auto_push_due = None;
        }
        self.live_sync.bump_coarse_revision();
        self.save_preferences();
    }

    pub fn set_live_sync_auto_switch_diff(&mut self, enabled: bool) {
        if self.preferences.live_sync_auto_switch_diff == enabled {
            return;
        }
        self.preferences.live_sync_auto_switch_diff = enabled;
        self.live_sync.last_auto_switch_path = None;
        self.live_sync.bump_coarse_revision();
        self.save_preferences();
    }

    /// Resolves pending 3-way hitsound merge conflicts (`take_osu == false` keeps dawsu!'s hits;
    /// `take_osu == true` adopts osu!'s hits in one undoable `"Resolve osu! sync conflicts"` step).
    pub fn resolve_live_sync_conflicts(&mut self, take_osu: bool) {
        if self.live_sync.pending_conflicts.is_empty() {
            return;
        }
        let conflicts = std::mem::take(&mut self.live_sync.pending_conflicts);
        let count = conflicts.len();
        if let Some(doc) = self.document.as_mut() {
            let _ = doc.composer.history.apply("Resolve osu! sync conflicts", take_osu, |h| {
                apply_conflict_resolution(h, &conflicts, take_osu);
                Ok::<_, std::convert::Infallible>(())
            });
        }
        if take_osu {
            self.sync_audio();
            self.status = format!("Applied osu!'s hitsounds on {count} conflicted moment(s).");
        } else {
            self.status = format!("Kept dawsu!'s hitsounds on {count} conflicted moment(s).");
        }
        self.live_sync.bump_coarse_revision();
        self.bump_view_revision();
    }

    /// Opens the mismatched `osu!stable` difficulty when clean, or explains why it cannot switch yet.
    pub fn switch_to_live_sync_map(&mut self) {
        let LiveSyncStatus::MapMismatch { active_osu_path, .. } = &self.live_sync.status else {
            return;
        };
        if active_osu_path.as_os_str().is_empty() {
            self.status = "osu!'s active beatmap path could not be resolved inside your Songs folder.".into();
            self.bump_view_revision();
            return;
        }
        if self.is_dirty() {
            self.status = "Save or discard your edits before switching to osu!'s active difficulty.".into();
            self.bump_view_revision();
            return;
        }
        let target = active_osu_path.clone();
        self.live_sync.last_auto_switch_path = Some(target.clone());
        self.request_open(target);
    }

    /// Forwards a committed dawsu! seek to `osu!stable` via `osu://edit/MM:SS:mmm` when Live Sync
    /// is enabled, `Synced`, and in `Bidirectional` mode.
    pub fn notify_outbound_seek(&mut self, ms: f64) {
        self.live_sync.last_observed_seek_rev = self.playhead_seek_revision;
        self.live_sync.pending_outbound_seek = None;
        if !self.preferences.live_sync_enabled
            || self.live_sync.status != LiveSyncStatus::Synced
            || self.preferences.live_sync_direction != SyncDirection::Bidirectional
            || self.document.is_none()
            || self.is_isolated_live_sync_root()
        {
            return;
        }
        let now_ns = dawsu_audio::monotonic_now_ns();
        self.live_sync.clock_lock.suppress_inbound(now_ns, OUTBOUND_ECHO_SUPPRESS_NS);
        if self.live_sync.outbound_job.is_some() {
            self.live_sync.pending_outbound_seek = Some((ms, Instant::now()));
            return;
        }
        let osu_exe = self.live_sync.latest_snapshot.as_ref().and_then(|s| s.resolved_osu_exe.clone());
        let (tx, rx) = mpsc::channel();
        self.live_sync.outbound_job = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(crate::osu_link::send_osu_edit_seek(ms, osu_exe.as_deref()));
        });
    }

    /// Forwards a dawsu! Play/Pause toggle (`Space`) to `osu!stable` when `tosu`'s reported
    /// transport state differs from `now_playing`.
    pub fn notify_outbound_play_toggle(&mut self, now_playing: bool) {
        self.live_sync.last_observed_seek_rev = self.playhead_seek_revision;
        self.live_sync.pending_outbound_seek = None;
        if !self.preferences.live_sync_enabled
            || self.live_sync.status != LiveSyncStatus::Synced
            || self.preferences.live_sync_direction != SyncDirection::Bidirectional
            || !self.preferences.live_sync_control_osu_play
            || self.is_isolated_live_sync_root()
        {
            return;
        }
        let tosu_playing = self.live_sync.clock_lock.transport() == TransportState::Playing;
        if tosu_playing == now_playing {
            return;
        }
        let Some(doc) = self.document.as_ref() else {
            return;
        };
        let expected_title = expected_window_title_for_doc(doc);
        if expected_title.is_empty() {
            return;
        }
        let now_ns = dawsu_audio::monotonic_now_ns();
        self.live_sync.clock_lock.suppress_inbound(now_ns, OUTBOUND_PLAY_SUPPRESS_NS);
        self.live_sync.pending_outbound_seek = None;
        if self.live_sync.outbound_job.is_some() {
            return;
        }
        let seek_ms = if now_playing {
            let dawsu_pos = self.position_ms();
            let tosu_pos = self.live_sync.clock_lock.leader_song_ms(now_ns).or_else(|| self.live_sync.latest_snapshot.as_ref().and_then(|s| s.live_time_ms));
            tosu_pos.is_none_or(|t| (dawsu_pos - t).abs() > 40.0).then_some(dawsu_pos)
        } else {
            None
        };
        let osu_exe = self.live_sync.latest_snapshot.as_ref().and_then(|s| s.resolved_osu_exe.clone());
        let (tx, rx) = mpsc::channel();
        self.live_sync.outbound_job = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(crate::osu_link::send_osu_play_pause_at(&expected_title, seek_ms, osu_exe.as_deref()));
        });
    }

    /// Non-destructive song-bus mute flag used by [`Application::playback_song_gain`].
    pub(crate) fn live_sync_mutes_song(&self) -> bool {
        self.live_sync.is_transport_synced(&self.preferences)
            && matches!(self.preferences.live_sync_audio_routing, SyncAudioRouting::SongInOsu | SyncAudioRouting::VisualOnly)
            && (self.is_playing() || self.live_sync.clock_lock.transport() == TransportState::Playing)
    }

    /// Non-destructive hitsound-bus mute flag while synced in `VisualOnly` mode.
    pub(crate) fn live_sync_mutes_hitsounds(&self) -> bool {
        self.live_sync.is_transport_synced(&self.preferences)
            && self.preferences.live_sync_audio_routing == SyncAudioRouting::VisualOnly
            && (self.is_playing() || self.live_sync.clock_lock.transport() == TransportState::Playing)
    }

    /// Stops playback at exact `target_ms`, resets any micro-rate trim, and bypasses
    /// `preferences.return_on_stop` so the playhead stays locked to `osu!stable`.
    pub(crate) fn pause_for_live_sync(&mut self, target_ms: f64) {
        self.pending_play_on_song = false;
        let clamped = if target_ms.is_finite() { target_ms.clamp(0.0, self.duration_ms()) } else { 0.0 };
        self.playback_start = clamped;
        if let Some(sim) = &mut self.simulated_playing {
            *sim = false;
        }
        self.live_sync.last_applied_rate_ratio = 1.0;
        if let Some(a) = &self.audio {
            a.set_sync_rate_ratio(1.0);
            a.play(false);
            a.seek(clamped);
            a.gains(self.playback_song_gain(), self.preferences.master_gain);
            a.hitsound_gain(self.playback_hitsound_gain());
        }
        self.live_sync.was_song_muted_by_sync = self.live_sync_mutes_song();
        self.playhead_seek_revision = self.playhead_seek_revision.wrapping_add(1);
        self.live_sync.last_observed_seek_rev = self.playhead_seek_revision;
    }

    /// Starts playback (or moves the playhead silently in `VisualOnly` mode) at `target_ms` and `rate`.
    pub(crate) fn start_for_live_sync(&mut self, target_ms: f64, rate: f64) {
        if self.document.is_none() {
            return;
        }
        let clamped_ms = if target_ms.is_finite() { target_ms.clamp(0.0, self.duration_ms()) } else { 0.0 };
        let clamped_rate = if rate.is_finite() { rate.clamp(0.25, 1.5) } else { 1.0 };
        if (self.playback_speed - clamped_rate).abs() > 0.005 {
            self.playback_speed = if (clamped_rate - 1.0).abs() < 0.001 { 1.0 } else { clamped_rate };
            self.sync_audio();
        }
        if self.preferences.live_sync_audio_routing == SyncAudioRouting::VisualOnly {
            if self.is_playing() {
                self.pause_for_live_sync(clamped_ms);
            } else {
                self.set_playback_position(clamped_ms);
                self.live_sync.last_observed_seek_rev = self.playhead_seek_revision;
            }
            return;
        }
        if self.is_playing() && (self.position_ms() - clamped_ms).abs() <= 40.0 {
            return;
        }
        self.set_playback_position(clamped_ms);
        self.live_sync.last_observed_seek_rev = self.playhead_seek_revision;
        self.return_position = clamped_ms;
        if self.song_loading {
            self.pending_play_on_song = true;
            return;
        }
        if let Some(sim) = &mut self.simulated_playing {
            *sim = true;
        }
        self.live_sync.last_applied_rate_ratio = 1.0;
        if let Some(a) = &self.audio {
            a.set_sync_rate_ratio(1.0);
            a.gains(self.playback_song_gain(), self.preferences.master_gain);
            a.hitsound_gain(self.playback_hitsound_gain());
            a.play(true);
        }
        self.live_sync.was_song_muted_by_sync = self.live_sync_mutes_song();
        #[cfg(test)]
        {
            self.started_play_count += 1;
        }
    }

    /// Non-blocking per-frame Live Sync poll called from [`Application::poll`].
    pub(crate) fn poll_live_sync(&mut self) {
        self.poll_live_sync_outbound();
        self.poll_live_sync_tosu_launch();
        self.poll_live_sync_disk_merge();

        if !self.preferences.live_sync_enabled {
            self.live_sync.last_observed_seek_rev = self.playhead_seek_revision;
            self.live_sync.pending_outbound_seek = None;
            return;
        }
        if !self.live_sync.connected_v2 && !self.live_sync.tosu_launch_attempted {
            self.spawn_tosu_auto_launch();
        }
        let desired_port = if self.preferences.live_sync_port == 0 { dawsu_live_sync::DEFAULT_TOSU_PORT } else { self.preferences.live_sync_port };
        if self.live_sync.client.is_none() || self.live_sync.active_port != desired_port {
            if let Some(old) = self.live_sync.client.take() {
                old.shutdown_async();
            }
            self.live_sync.active_port = desired_port;
            self.live_sync.client = Some(LiveSyncClient::start_with_wake(desired_port, self.live_sync.wake.clone()));
        }

        let mut events = Vec::new();
        if let Some(client) = &self.live_sync.client {
            while let Some(ev) = client.try_recv() {
                events.push(ev);
            }
        }

        let mut status_dirty = false;
        let mut samples: Vec<(i64, f64)> = Vec::new();
        for ev in events {
            match ev {
                WsEvent::Connected { endpoint } => {
                    match endpoint {
                        Endpoint::V2 => self.live_sync.connected_v2 = true,
                        Endpoint::Precise => self.live_sync.connected_precise = true,
                    }
                    status_dirty = true;
                }
                WsEvent::Disconnected { endpoint } => {
                    match endpoint {
                        Endpoint::V2 => {
                            self.live_sync.connected_v2 = false;
                            self.live_sync.latest_snapshot = None;
                        }
                        Endpoint::Precise => self.live_sync.connected_precise = false,
                    }
                    status_dirty = true;
                }
                WsEvent::V2Snapshot { snapshot, received_at } => {
                    let snapshot = *snapshot;
                    let arrival_ns = dawsu_audio::dll::monotonic_rel_ns(received_at);
                    let precise_fresh = self.live_sync.last_precise_tick_ns.is_some_and(|t| arrival_ns.saturating_sub(t) < 250_000_000);
                    if !precise_fresh && let Some(live_ms) = snapshot.live_time_ms {
                        samples.push((arrival_ns, live_ms));
                    }
                    self.live_sync.latest_snapshot = Some(snapshot);
                    self.live_sync.tosu_not_found = false;
                    status_dirty = true;
                }
                WsEvent::PreciseTick { current_time_ms, received_at } => {
                    let arrival_ns = dawsu_audio::dll::monotonic_rel_ns(received_at);
                    self.live_sync.last_precise_tick_ns = Some(arrival_ns);
                    samples.push((arrival_ns, current_time_ms));
                }
                WsEvent::ExternalDelta { .. } => {
                    // Reserved Phase 3 extension hook for read-only loopback hit deltas.
                }
            }
        }

        if status_dirty {
            let changed = self.live_sync.recompute_status(&self.preferences, self.document.as_ref());
            if changed {
                if self.live_sync.status != LiveSyncStatus::Synced {
                    self.reset_live_sync_rate_ratio();
                }
                self.bump_view_revision();
            }
            self.maybe_auto_switch_live_sync_diff();
        }

        if self.live_sync.is_transport_synced(&self.preferences) {
            samples.sort_by_key(|(ns, _)| *ns);
            let offset_ms = f64::from(self.preferences.live_sync_offset_ms);
            for (arrival_ns, live_ms) in samples {
                let step = self.live_sync.clock_lock.ingest_sample(arrival_ns, live_ms);
                for action in step.actions {
                    self.apply_live_sync_action(action, offset_ms);
                }
            }

            let now_ns = dawsu_audio::monotonic_now_ns();
            if self.preferences.live_sync_audio_routing == SyncAudioRouting::VisualOnly {
                self.live_sync.last_drift_ms = 0.0;
                if let Some(pause_ms) = self.live_sync.clock_lock.check_stale_pause(now_ns) {
                    self.set_playback_position((pause_ms + offset_ms).max(0.0));
                    self.live_sync.last_observed_seek_rev = self.playhead_seek_revision;
                }
                if self.is_playing() {
                    let pos = self.position_ms();
                    self.pause_for_live_sync(pos);
                }
                if self.live_sync.clock_lock.transport() == TransportState::Playing
                    && let Some(leader_ms) = self.live_sync.clock_lock.leader_song_ms(now_ns)
                {
                    self.set_playback_position((leader_ms + offset_ms).max(0.0));
                    self.live_sync.last_observed_seek_rev = self.playhead_seek_revision;
                }
            } else {
                let audible_ms = self.audio.as_ref().and_then(|a| a.audible_song_ms(now_ns)).unwrap_or_else(|| self.position_ms());
                let action = self.live_sync.clock_lock.evaluate_drift(now_ns, audible_ms, offset_ms, self.is_playing());
                self.live_sync.last_drift_ms = self.live_sync.clock_lock.last_drift_ms();
                // `evaluate_drift` already applied `offset_ms` to `target_ms`; pass 0.0 here so it is never doubled.
                self.apply_live_sync_action(action, 0.0);
            }

            // Forward any user-driven playhead move (song-object click like `01:19:982 (1)`,
            // wheel scroll, arrow keys, bookmarks) to `osu!stable` after an 80 ms coalesce window.
            if self.playhead_seek_revision != self.live_sync.last_observed_seek_rev {
                self.live_sync.last_observed_seek_rev = self.playhead_seek_revision;
                if self.preferences.live_sync_direction == SyncDirection::Bidirectional
                    && !self.is_stroke_open()
                    && !self.live_sync.clock_lock.is_suppressed(now_ns)
                {
                    self.live_sync.pending_outbound_seek = Some((self.position_ms(), Instant::now()));
                }
            }
            if let Some((ms, since)) = self.live_sync.pending_outbound_seek
                && since.elapsed() >= Duration::from_millis(25)
                && self.live_sync.outbound_job.is_none()
            {
                self.notify_outbound_seek(ms);
            }
        } else if (self.live_sync.last_applied_rate_ratio - 1.0).abs() > 1e-4 {
            self.reset_live_sync_rate_ratio();
        }

        self.refresh_live_sync_audio_gains(false);
        self.poll_live_sync_auto_push();
    }

    pub(crate) fn apply_live_sync_action(&mut self, action: SyncAction, offset_ms: f64) {
        match action {
            SyncAction::None => {}
            SyncAction::StartPlayback { target_ms, rate } => {
                self.start_for_live_sync((target_ms + offset_ms).max(0.0), rate);
            }
            SyncAction::PausePlayback { target_ms } => {
                self.pause_for_live_sync((target_ms + offset_ms).max(0.0));
            }
            SyncAction::SetRate(rate) => {
                let clamped = rate.clamp(0.25, 1.5);
                if (self.playback_speed - clamped).abs() > 0.005 {
                    self.playback_speed = if (clamped - 1.0).abs() < 0.001 { 1.0 } else { clamped };
                    self.sync_audio();
                    self.bump_view_revision();
                }
            }
            SyncAction::SetRateRatio(ratio) => {
                if self.preferences.live_sync_audio_routing != SyncAudioRouting::VisualOnly && (ratio - self.live_sync.last_applied_rate_ratio).abs() > 1e-4 {
                    self.live_sync.last_applied_rate_ratio = ratio;
                    if let Some(a) = &self.audio {
                        a.set_sync_rate_ratio(ratio);
                    }
                }
            }
            SyncAction::HardSeek { target_ms } => {
                self.set_playback_position((target_ms + offset_ms).max(0.0));
                self.live_sync.last_observed_seek_rev = self.playhead_seek_revision;
            }
        }
    }

    fn reset_live_sync_rate_ratio(&mut self) {
        self.live_sync.last_applied_rate_ratio = 1.0;
        if let Some(a) = &self.audio {
            a.set_sync_rate_ratio(1.0);
        }
    }

    fn refresh_live_sync_audio_gains(&mut self, force: bool) {
        let muted = self.live_sync_mutes_song();
        if force || muted != self.live_sync.was_song_muted_by_sync {
            self.live_sync.was_song_muted_by_sync = muted;
            if let Some(a) = &self.audio {
                a.gains(self.playback_song_gain(), self.preferences.master_gain);
                a.hitsound_gain(self.playback_hitsound_gain());
            }
        }
    }
}

//! Lockstep Cycle, Song Object selection sync, Beat Snap Divisor sync, and unified outbound URI
//! dispatch for `osu!stable` Editor Live Sync.

use crate::Application;
use crate::live_sync_merge::expected_window_title_for_doc;
use dawsu_editor::tempo::SnapSpacing;
use dawsu_live_sync::{
    LiveSyncStatus, MAX_OSU_EDIT_SELECTION_COMBOS, OUTBOUND_ECHO_SUPPRESS_NS, OUTBOUND_PLAY_SUPPRESS_NS, SyncAudioRouting, SyncDirection, TransportState,
    apply_conflict_resolution,
};
use dawsu_osu_format::OsuFile;
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// Coalesce delay for wheel/keyboard seeks and selection changes so rapid bursts send one crisp URI.
pub(crate) const OUTBOUND_COALESCE_DELAY: Duration = Duration::from_millis(65);

/// Fallback suppression ceiling while awaiting `osu!stable` seek landing (lifts immediately on ack).
const OUTBOUND_SEEK_AWAIT_NS: i64 = 500_000_000;

mod seek;
pub(crate) use seek::SeekLanding;

/// Minimum cycle locator separation (ms) before lockstep Cycle wraps/skips `osu!stable`.
const MIN_CYCLE_SPAN_MS: f64 = 40.0;

/// Lead threshold (ms) before the right locator so outbound wrap lands cleanly before overshoot.
const CYCLE_TRIGGER_LEAD_MS: f64 = 15.0;

/// Valid `osu!stable` editor `[Editor] BeatDivisor` values.
pub(crate) const OSU_BEAT_DIVISORS: [u32; 8] = [1, 2, 3, 4, 6, 8, 12, 16];

/// Single pending outbound `osu://edit/` URI (plain seek or selection highlight).
#[derive(Clone, Debug)]
pub(crate) struct PendingOutboundUri {
    pub(crate) ms: f64,
    pub(crate) combos: Vec<u32>,
    pub(crate) queued_at: Instant,
    pub(crate) delay: Duration,
}

/// Parses an `[Editor] BeatDivisor` value into one of `osu!stable`'s supported snap divisors.
pub(crate) fn parse_osu_beat_divisor(raw: &str) -> Option<u32> {
    let val: f64 = raw.trim().parse().ok()?;
    if !val.is_finite() || !(1.0..=16.0).contains(&val) {
        return None;
    }
    let rounded = val.round();
    if (val - rounded).abs() > 1e-6 {
        return None;
    }
    let div = rounded as u32;
    OSU_BEAT_DIVISORS.contains(&div).then_some(div)
}

/// Returns the newly changed `[Editor] BeatDivisor` when `new_file` updated it to a valid `osu!`
/// beat snap divisor different from `prev_file`.
pub(crate) fn changed_osu_file_beat_divisor(prev_file: &OsuFile, new_file: &OsuFile) -> Option<u32> {
    let prev_div = prev_file.value("Editor", "BeatDivisor").as_deref().and_then(parse_osu_beat_divisor);
    let new_div = new_file.value("Editor", "BeatDivisor").as_deref().and_then(parse_osu_beat_divisor);
    new_div.filter(|_| new_div != prev_div)
}

/// Computes the lockstep Cycle jump target for `osu!stable` given leader position and locators.
///
/// Supports both normal Loop (`left < right`: wrap `right -> left` once `leader >= right - 15 ms`)
/// and Skip Cycle (`left > right`: jump `right -> left` while `leader` is inside `[right - 15, left - 15)`).
/// Returns `None` when the span is narrower than 40 ms or no jump is due.
pub(crate) fn live_sync_cycle_target(leader_ms: f64, left: f64, right: f64) -> Option<f64> {
    if !leader_ms.is_finite() || !left.is_finite() || !right.is_finite() {
        return None;
    }
    if (right - left).abs() < MIN_CYCLE_SPAN_MS {
        return None;
    }
    if left < right {
        (leader_ms >= right - CYCLE_TRIGGER_LEAD_MS).then_some(left.max(0.0))
    } else {
        (leader_ms >= right - CYCLE_TRIGGER_LEAD_MS && leader_ms < left - CYCLE_TRIGGER_LEAD_MS).then_some(left.max(0.0))
    }
}

impl Application {
    /// True while Live Sync actively locks transport with `osu!stable` (`Synced` and not `EditsOnly`).
    pub fn live_sync_osu_scroll_active(&self) -> bool {
        self.plugins.live_sync.is_transport_synced(&self.shell.preferences)
    }

    /// Cycle range forwarded to `dawsu-audio`. Suppressed while Live Sync is transport-synced so
    /// `dawsu-audio` never wraps independently against `osu!stable`.
    pub(crate) fn effective_audio_cycle(&self) -> Option<(f64, f64)> {
        if self.plugins.live_sync.is_transport_synced(&self.shell.preferences) {
            None
        } else {
            self.editor_view.cycle.then_some((self.editor_view.locator_left, self.editor_view.locator_right))
        }
    }

    /// Re-synchronizes `dawsu-audio`'s Cycle range with the current Live Sync transport state.
    pub(crate) fn sync_live_sync_audio_cycle(&mut self) {
        self.plugins.live_sync.cycle_triggered = false;
        if let Some(a) = &self.playback.audio {
            a.cycle(self.effective_audio_cycle());
        }
    }

    pub(crate) fn confirmed_stable_pause(&self, now_ns: i64) -> bool {
        self.plugins.live_sync.clock_lock.confirmed_pause(now_ns)
    }

    pub(crate) fn ingest_live_sync_sample(&mut self, arrival_ns: i64, live_ms: f64, offset_ms: f64) {
        if live_ms.is_finite() {
            self.plugins.live_sync.last_transport_sample_ns = Some(arrival_ns);
            // A paused leader may never send a second, advancing tick. Align on attach
            // without echoing the seek or overriding an in-flight local command.
            let clock = &self.plugins.live_sync.clock_lock;
            if !self.is_playing()
                && clock.leader_song_ms(arrival_ns).is_none()
                && !clock.is_suppressed(arrival_ns)
                && self.plugins.live_sync.seek_landing.is_none()
            {
                self.apply_live_sync_action(dawsu_live_sync::SyncAction::HardSeek { target_ms: live_ms }, offset_ms);
            }
        }
        let step = self.plugins.live_sync.clock_lock.ingest_sample(arrival_ns, live_ms);
        self.observe_seek(arrival_ns, live_ms, offset_ms);
        // Rearm only after seeing the leader leave the trigger range. Check every tick so a
        // short loop can land and reach its next boundary in the same UI frame.
        if self.plugins.live_sync.cycle_triggered
            && live_ms.is_finite()
            && !self.plugins.live_sync.clock_lock.is_suppressed(arrival_ns)
            && live_sync_cycle_target(live_ms, self.editor_view.locator_left, self.editor_view.locator_right).is_none()
        {
            self.plugins.live_sync.cycle_triggered = false;
        }
        for action in step.actions {
            self.apply_live_sync_action(action, offset_ms);
        }
        #[cfg(feature = "sync-diagnostics")]
        {
            let paused = self.confirmed_stable_pause(arrival_ns);
            let clock = &self.plugins.live_sync.clock_lock;
            self.plugins.live_sync.trace.transport_observed(
                arrival_ns,
                live_ms,
                paused,
                clock.transport() == TransportState::Playing && !clock.is_suppressed(arrival_ns),
            );
        }
    }

    /// Drives lockstep Cycle (Loop `L < R` and Skip `L > R`) in `Bidirectional` Live Sync by
    /// wrapping `osu!stable` and `dawsu!` together through one outbound seek URI.
    pub(crate) fn poll_live_sync_cycle(&mut self, now_ns: i64) {
        if !self.editor_view.cycle || self.is_isolated_live_sync_root() {
            return;
        }
        let Some(target_ms) = self.prepare_cycle_seek(now_ns) else {
            return;
        };
        let expected_title = self.doc_session.document.as_ref().map(expected_window_title_for_doc).unwrap_or_default();
        let osu_exe = self.plugins.live_sync.latest_snapshot.as_ref().and_then(|s| s.resolved_osu_exe.clone());
        let (tx, rx) = mpsc::channel();
        self.plugins.live_sync.outbound_job = Some(rx);
        self.plugins.live_sync.outbound_job_is_reload = false;
        let may_resume = self.playing_seek();
        #[cfg(feature = "sync-diagnostics")]
        let trace = self.plugins.live_sync.trace.worker();
        std::thread::spawn(move || {
            #[cfg(feature = "sync-diagnostics")]
            let _span = trace.enter();
            let _ = tx.send(crate::osu_link::send_osu_edit_seek(target_ms, &[], osu_exe.as_deref(), may_resume, &expected_title));
        });
    }

    fn prepare_cycle_seek(&mut self, now_ns: i64) -> Option<f64> {
        let can_cycle = self.editor_view.cycle
            && self.plugins.live_sync.is_transport_synced(&self.shell.preferences)
            && self.shell.preferences.live_sync_direction == SyncDirection::Bidirectional
            && !self.is_stroke_open()
            && self.plugins.live_sync.pending_outbound_uri.is_none()
            && self.plugins.live_sync.clock_lock.transport() == TransportState::Playing;

        if !can_cycle
            || self.discard_if_silent(now_ns)
            || self.plugins.live_sync.cycle_triggered
            || self.plugins.live_sync.seek_landing.as_ref().is_some_and(|s| s.awaiting_reply(now_ns))
            || self.plugins.live_sync.outbound_job.is_some()
            || self.plugins.live_sync.clock_lock.is_suppressed(now_ns)
        {
            return None;
        }

        let target_ms = self
            .plugins
            .live_sync
            .clock_lock
            .leader_song_ms(now_ns)
            .and_then(|ms| live_sync_cycle_target(ms, self.editor_view.locator_left, self.editor_view.locator_right))?;

        #[cfg(feature = "sync-diagnostics")]
        self.plugins.live_sync.trace.command(format!("cycle target={target_ms}"));
        self.plugins.live_sync.cycle_triggered = true;
        // Park dawsu! cleanly at `target_ms` and release suppression the instant `osu!stable`
        // lands at `target_ms`, eliminating post-wrap phase overshoot and backward stutter.
        let offset_ms = f64::from(self.shell.preferences.live_sync_offset_ms);
        self.pause_for_live_sync((target_ms + offset_ms).max(0.0));
        self.plugins.live_sync.seek_landing = Some(SeekLanding::new(now_ns, target_ms, self.controls_leader_playback(), false));
        self.plugins.live_sync.clock_lock.await_outbound_seek(now_ns, target_ms, OUTBOUND_SEEK_AWAIT_NS, true);
        Some(target_ms)
    }

    /// Computes `(earliest_ms, verified_combos)` for the currently selected Song Objects in object
    /// time order. Returns an empty `combos` vec whenever the mode does not support combo numbers,
    /// selection includes a spinner or exceeds [`MAX_OSU_EDIT_SELECTION_COMBOS`], or `osu!stable`'s
    /// greedy forward combo scan would highlight different objects than selected in `dawsu!`.
    pub(crate) fn selection_outbound_uri_parts(&self) -> Option<(f64, Vec<u32>)> {
        let doc = self.doc_session.document.as_ref()?;
        let selected = self.selected_song_objects();
        if selected.is_empty() {
            return None;
        }
        let objects = doc.file.hit_objects_shared();
        if objects.is_empty() {
            return None;
        }

        let mut time_order: Vec<usize> = (0..objects.len()).collect();
        time_order.sort_by(|&a, &b| objects[a].time().total_cmp(&objects[b].time()).then(a.cmp(&b)));

        let picked: Vec<usize> = time_order.iter().copied().filter(|idx| selected.contains(idx)).collect();
        let &first_idx = picked.first()?;
        let earliest_ms = objects[first_idx].time();

        let mode = doc.file.value("General", "Mode").and_then(|v| v.trim().parse::<u8>().ok()).unwrap_or(0);
        let supports_combos = matches!(mode, 0 | 2);
        if !supports_combos || picked.len() > MAX_OSU_EDIT_SELECTION_COMBOS {
            return Some((earliest_ms, Vec::new()));
        }
        if picked.iter().any(|&idx| objects[idx].spinner_end().is_some()) {
            return Some((earliest_ms, Vec::new()));
        }

        let (combos, _) = crate::presentation::combo_info(doc);
        let target_combos: Vec<u32> = picked.iter().map(|&idx| combos[idx].0).collect();
        if target_combos.contains(&0) {
            return Some((earliest_ms, Vec::new()));
        }

        // Verify osu!stable's greedy forward scan from `earliest_ms` selects the exact same indices.
        let start_pos = time_order.iter().position(|&idx| objects[idx].time() >= earliest_ms - 1.0).unwrap_or(0);
        let mut cursor = start_pos;
        let mut matched = Vec::with_capacity(picked.len());
        for &want in &target_combos {
            let mut found = None;
            while cursor < time_order.len() {
                let idx = time_order[cursor];
                cursor += 1;
                if objects[idx].spinner_end().is_some() {
                    continue;
                }
                if combos[idx].0 == want {
                    found = Some(idx);
                    break;
                }
            }
            match found {
                Some(idx) => matched.push(idx),
                None => break,
            }
        }

        if matched == picked { Some((earliest_ms, target_combos)) } else { Some((earliest_ms, Vec::new())) }
    }

    /// Forwards a committed `dawsu!` seek to `osu!stable` via `osu://edit/MM:SS:mmm` when Live Sync
    /// is enabled, `Synced`, and in `Bidirectional` mode.
    pub fn notify_outbound_seek(&mut self, ms: f64) {
        self.dispatch_outbound_uri(ms, Vec::new(), true);
    }

    /// Forwards the current Song Object selection to `osu!stable` immediately (single or multi-select).
    pub fn notify_outbound_selection(&mut self) {
        if let Some((ms, combos)) = self.selection_outbound_uri_parts() {
            self.dispatch_outbound_uri(ms, combos, true);
        }
    }

    /// Queues the current Song Object selection with the 65 ms coalesce window (used for `←`/`→`
    /// keyboard stepping so holding an arrow key dispatches one clean highlight URI).
    pub fn queue_outbound_selection(&mut self) {
        if let Some((ms, combos)) = self.selection_outbound_uri_parts() {
            self.dispatch_outbound_uri(ms, combos, false);
        }
    }

    /// Handles a Song-row click in `editor_screen.rs`: sends a plain timestamp when clicking a single
    /// slider repeat/tail (so `osu!` stays on the tail instead of jumping to the head) or when
    /// Shift-clicking deselected the last object; otherwise sends the full selection highlight URI.
    pub fn notify_outbound_selection_or_point(&mut self, clicked_ms: f64) {
        let single_slider_tail = {
            let selected = self.selected_song_objects();
            if selected.len() == 1
                && let Some(&idx) = selected.iter().next()
                && let Some(start_ms) = self.doc_session.document.as_ref().and_then(|d| d.file.hit_objects().get(idx).map(|o| o.time()))
            {
                clicked_ms > start_ms + 1.0
            } else {
                false
            }
        };
        if single_slider_tail {
            self.dispatch_outbound_uri(clicked_ms, Vec::new(), true);
            return;
        }
        if let Some((ms, combos)) = self.selection_outbound_uri_parts() {
            self.dispatch_outbound_uri(ms, combos, true);
        } else {
            self.dispatch_outbound_uri(clicked_ms, Vec::new(), true);
        }
    }

    pub(crate) fn dispatch_outbound_uri(&mut self, ms: f64, combos: Vec<u32>, immediate: bool) {
        self.plugins.live_sync.last_observed_seek_rev = self.playback.playhead_seek_revision;
        if !self.shell.preferences.live_sync_enabled
            || self.plugins.live_sync.status != LiveSyncStatus::Synced
            || self.shell.preferences.live_sync_direction != SyncDirection::Bidirectional
            || self.doc_session.document.is_none()
        {
            self.plugins.live_sync.pending_outbound_uri = None;
            return;
        }
        let now_ns = dawsu_audio::monotonic_now_ns();
        if self.discard_if_silent(now_ns) {
            return;
        }
        let waiting = self.plugins.live_sync.seek_landing.as_ref().is_some_and(|s| s.awaiting_reply(now_ns));
        let burst_remaining = if immediate && self.plugins.live_sync.clock_lock.is_suppressed(now_ns) {
            self.plugins.live_sync.last_outbound_uri_at.and_then(|last| OUTBOUND_COALESCE_DELAY.checked_sub(last.elapsed())).filter(|d| !d.is_zero())
        } else {
            None
        };
        if !immediate || waiting || self.reload_settling(now_ns) || self.plugins.live_sync.outbound_job.is_some() || burst_remaining.is_some() {
            #[cfg(feature = "sync-diagnostics")]
            self.plugins.live_sync.trace.record(format!("queued target={ms} waiting_for_reply={waiting}"));
            let delay = if !immediate { OUTBOUND_COALESCE_DELAY } else { burst_remaining.unwrap_or(Duration::ZERO) };
            self.plugins.live_sync.pending_outbound_uri = Some(PendingOutboundUri { ms, combos, queued_at: Instant::now(), delay });
            self.plugins.live_sync.clock_lock.suppress_inbound(now_ns, delay.as_nanos() as i64 + OUTBOUND_ECHO_SUPPRESS_NS);
            return;
        }
        self.plugins.live_sync.pending_outbound_uri = None;
        #[cfg(feature = "sync-diagnostics")]
        self.plugins.live_sync.trace.command(format!("seek target={ms} selection_count={}", combos.len()));
        self.plugins.live_sync.last_outbound_uri_at = Some(Instant::now());
        let clock = &self.plugins.live_sync.clock_lock;
        let confirmed = self.plugins.live_sync.seek_landing.as_ref().is_none_or(SeekLanding::confirmed)
            && clock.leader_song_ms(now_ns).is_some_and(|t| (ms - t).abs() <= 2.);
        let inherit_play = self.plugins.live_sync.seek_landing.as_ref().is_some_and(|s| !s.expired(now_ns)) && self.playing_seek();
        let playing =
            self.controls_leader_playback() && self.plugins.live_sync.pending_play_toggle != Some(false) && (inherit_play || clock.leader_playing(now_ns));
        self.plugins.live_sync.seek_landing = Some(SeekLanding::new(now_ns, ms, playing, confirmed));
        self.plugins.live_sync.clock_lock.await_outbound_seek(now_ns, ms, OUTBOUND_SEEK_AWAIT_NS, false);
        if self.is_isolated_live_sync_root() {
            #[cfg(test)]
            {
                self.plugins.live_sync.dispatched_outbound_uris_for_tests.push((ms, combos));
            }
            return;
        }
        let expected_title = self.doc_session.document.as_ref().map(expected_window_title_for_doc).unwrap_or_default();
        let osu_exe = self.plugins.live_sync.latest_snapshot.as_ref().and_then(|s| s.resolved_osu_exe.clone());
        let (tx, rx) = mpsc::channel();
        self.plugins.live_sync.outbound_job = Some(rx);
        self.plugins.live_sync.outbound_job_is_reload = false;
        let may_resume = self.playing_seek();
        #[cfg(feature = "sync-diagnostics")]
        let trace = self.plugins.live_sync.trace.worker();
        std::thread::spawn(move || {
            #[cfg(feature = "sync-diagnostics")]
            let _span = trace.enter();
            let _ = tx.send(crate::osu_link::send_osu_edit_seek(ms, &combos, osu_exe.as_deref(), may_resume, &expected_title));
        });
    }

    /// Captures a local user seek (`playhead_seek_revision`) before inbound ticks or drift run so
    /// `evaluate_drift` never bounces the playhead back or erases the queued outbound seek.
    pub(crate) fn capture_pending_user_seek(&mut self, now_ns: i64) {
        if self.playback.playhead_seek_revision == self.plugins.live_sync.last_observed_seek_rev || self.discard_if_silent(now_ns) {
            return;
        }
        self.plugins.live_sync.last_observed_seek_rev = self.playback.playhead_seek_revision;
        if self.shell.preferences.live_sync_direction == SyncDirection::Bidirectional && !self.is_stroke_open() {
            self.plugins.live_sync.pending_outbound_uri =
                Some(PendingOutboundUri { ms: self.playback.playback_start, combos: Vec::new(), queued_at: Instant::now(), delay: OUTBOUND_COALESCE_DELAY });
            self.plugins.live_sync.clock_lock.suppress_inbound(now_ns, OUTBOUND_COALESCE_DELAY.as_nanos() as i64 + OUTBOUND_ECHO_SUPPRESS_NS);
        }
    }

    /// Watches `playhead_seek_revision` for user wheel/keyboard seeks and flushes any matured
    /// `pending_outbound_uri` once no outbound worker is in flight.
    pub(crate) fn flush_pending_outbound_uri(&mut self, now_ns: i64) {
        self.capture_pending_user_seek(now_ns);
        if self.plugins.live_sync.seek_landing.as_ref().is_some_and(|s| s.awaiting_reply(now_ns)) {
            return;
        }
        if self.reload_settling(now_ns) {
            return;
        }
        let ready = self.plugins.live_sync.pending_outbound_uri.as_ref().is_some_and(|p| p.queued_at.elapsed() >= p.delay)
            && self.plugins.live_sync.outbound_job.is_none();
        if ready && let Some(pending) = self.plugins.live_sync.pending_outbound_uri.take() {
            self.dispatch_outbound_uri(pending.ms, pending.combos, true);
        }
    }

    pub(crate) fn controls_leader_playback(&self) -> bool {
        self.plugins.live_sync.is_transport_synced(&self.shell.preferences)
            && self.shell.preferences.live_sync_direction == SyncDirection::Bidirectional
            && self.shell.preferences.live_sync_control_osu_play
    }

    /// The play button controls the leader even when the local audio engine is intentionally paused.
    pub fn transport_playing(&self) -> bool {
        if self.controls_leader_playback() {
            return self
                .plugins
                .live_sync
                .pending_play_toggle
                .unwrap_or_else(|| self.playing_seek() || self.plugins.live_sync.clock_lock.leader_playing(dawsu_audio::monotonic_now_ns()));
        }
        self.is_playing()
    }

    /// A parked or visual-only follower should stay at the leader position on Stop.
    pub(crate) fn stop_transport(&mut self) {
        #[cfg(feature = "sync-diagnostics")]
        self.plugins.live_sync.trace.command("stop_requested".into());
        if self.is_playing() {
            // Capture a same-frame wheel step before Stop can return the local cursor to its start.
            if self.plugins.live_sync.is_transport_synced(&self.shell.preferences) {
                self.capture_pending_user_seek(dawsu_audio::monotonic_now_ns());
            }
            self.stop();
            self.plugins.live_sync.last_observed_seek_rev = self.playback.playhead_seek_revision;
        }
        self.jobs.pending_play_on_song = false;
        self.notify_outbound_play_toggle(false);
        self.commit_tap_take();
    }

    /// Forwards a `dawsu!` Play/Pause toggle (`Space`) to `osu!stable` when the leader's reported
    /// transport state differs from `now_playing`.
    pub fn notify_outbound_play_toggle(&mut self, now_playing: bool) {
        self.plugins.live_sync.pending_play_toggle = None;
        if self.plugins.live_sync.is_transport_synced(&self.shell.preferences) {
            self.capture_pending_user_seek(dawsu_audio::monotonic_now_ns());
        }
        if !self.controls_leader_playback() || self.discard_if_silent(dawsu_audio::monotonic_now_ns()) {
            return;
        }
        if !now_playing && self.cancel_stationary_resume() {
            return;
        }
        if self.playing_seek() || self.plugins.live_sync.outbound_job.is_some() || self.reload_settling(dawsu_audio::monotonic_now_ns()) {
            self.plugins.live_sync.pending_play_toggle = Some(now_playing);
            return;
        }
        let now_ns = dawsu_audio::monotonic_now_ns();
        if self.plugins.live_sync.clock_lock.leader_playing(now_ns) == now_playing {
            return;
        }
        let Some(doc) = self.doc_session.document.as_ref() else {
            return;
        };
        let expected_title = expected_window_title_for_doc(doc);
        if expected_title.is_empty() {
            return;
        }
        if now_playing {
            if self.wait_for_play_position(now_ns) {
                return;
            }
        } else if let Some(pending) = &mut self.plugins.live_sync.pending_outbound_uri {
            pending.delay = Duration::ZERO;
        }
        #[cfg(feature = "sync-diagnostics")]
        self.plugins.live_sync.trace.command(format!("toggle play={now_playing}"));
        self.plugins.live_sync.clock_lock.expect_playback(now_ns, OUTBOUND_PLAY_SUPPRESS_NS, now_playing);
        if self.is_isolated_live_sync_root() {
            #[cfg(test)]
            self.plugins.live_sync.sent_play_toggles_for_tests.push(now_playing);
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.plugins.live_sync.outbound_job = Some(rx);
        self.plugins.live_sync.outbound_job_is_reload = false;
        #[cfg(feature = "sync-diagnostics")]
        let trace = self.plugins.live_sync.trace.worker();
        std::thread::spawn(move || {
            #[cfg(feature = "sync-diagnostics")]
            let _span = trace.enter();
            let _ = tx.send(crate::osu_link::send_osu_play_pause_at(&expected_title));
        });
    }

    pub(crate) fn waiting_for_leader_position(&self) -> bool {
        let leader = self
            .plugins
            .live_sync
            .clock_lock
            .leader_song_ms(dawsu_audio::monotonic_now_ns())
            .or_else(|| self.plugins.live_sync.latest_snapshot.as_ref()?.live_time_ms);
        self.plugins.live_sync.pending_outbound_uri.is_some()
            || self.plugins.live_sync.seek_landing.is_some()
            || leader.is_some_and(|ms| (ms - self.position_ms()).abs() > 40.)
    }

    fn seek_play_timeout(&mut self) {
        self.plugins.live_sync.seek_landing = None;
        self.plugins.live_sync.pending_play_toggle = None;
        #[cfg(feature = "sync-diagnostics")]
        self.plugins.live_sync.trace.record("seek_timeout".into());
        self.shell.status = "osu!stable did not confirm the seek. Playback stayed paused.".into();
        self.plugins.live_sync.last_error = Some(self.shell.status.clone());
        self.plugins.live_sync.bump_coarse_revision();
        self.bump_view_revision();
    }

    // Launching osu!.exe only confirms process creation. Wait for the editor clock
    // before sending Space, and let a newer seek or a second press replace the request.
    fn wait_for_play_position(&mut self, now_ns: i64) -> bool {
        if let Some(next) = self.plugins.live_sync.pending_outbound_uri.take() {
            self.dispatch_outbound_uri(next.ms, next.combos, true);
            self.plugins.live_sync.pending_play_toggle = Some(true);
            return true;
        }
        if let Some(sent) = &self.plugins.live_sync.seek_landing {
            if sent.confirmed() {
                self.plugins.live_sync.seek_landing = None;
                return false;
            }
            if !sent.expired(now_ns) {
                self.plugins.live_sync.pending_play_toggle = Some(true);
            } else {
                self.seek_play_timeout();
            }
            return true;
        }
        if self.waiting_for_leader_position() {
            self.notify_outbound_seek(self.position_ms());
            self.plugins.live_sync.pending_play_toggle = Some(true);
            return true;
        }
        false
    }

    /// Applies an inbound `osu!stable` beat divisor (from `.osu` merge or live telemetry) while
    /// keeping `SnapMode::Objects` intact if currently selected.
    pub(crate) fn apply_live_beat_divisor(&mut self, divisor: u32) {
        if !OSU_BEAT_DIVISORS.contains(&divisor) {
            return;
        }
        let Ok(desired) = SnapSpacing::fraction(divisor) else {
            return;
        };
        self.plugins.live_sync.pending_beat_divisor = None;
        self.plugins.live_sync.beat_divisor_push_due = None;
        if let Some(doc) = self.doc_session.document.as_mut()
            && doc.composer.spacing != desired
        {
            doc.composer.spacing = desired;
            self.bump_view_revision();
        }
    }

    /// Records a `dawsu!` beat-snap divisor change for outbound `[Editor] BeatDivisor` sync while
    /// Live Sync is `Synced` + `Bidirectional`. Does nothing when Sync is off.
    pub(crate) fn on_live_sync_snap_changed(&mut self, beats: u32, divisions: u32) {
        if !self.shell.preferences.live_sync_enabled
            || self.plugins.live_sync.status != LiveSyncStatus::Synced
            || self.shell.preferences.live_sync_direction != SyncDirection::Bidirectional
            || beats != 1
            || !OSU_BEAT_DIVISORS.contains(&divisions)
        {
            return;
        }
        let Some(doc) = self.doc_session.document.as_ref() else {
            return;
        };
        let file_div = doc.file.value("Editor", "BeatDivisor").as_deref().and_then(parse_osu_beat_divisor);
        let live_matches = self.plugins.live_sync.last_snapshot_beat_divisor.is_none_or(|d| d == divisions);
        if file_div == Some(divisions) && live_matches {
            self.plugins.live_sync.pending_beat_divisor = None;
            self.plugins.live_sync.beat_divisor_push_due = None;
            return;
        }
        self.plugins.live_sync.pending_beat_divisor = Some(divisions);
        if self.shell.preferences.live_sync_auto_push_edits && !crate::practice::is_practice_mapset_path(&doc.path) {
            self.plugins.live_sync.beat_divisor_push_due = Some((divisions, Instant::now()));
        }
    }

    /// Test helper: places Live Sync in `Synced` state without spawning sockets or memory readers.
    #[doc(hidden)]
    pub fn set_live_sync_synced_for_tests(&mut self, enabled: bool, playing: bool) {
        self.shell.preferences.live_sync_enabled = enabled;
        self.plugins.live_sync.simulated_source = enabled;
        if enabled {
            self.plugins.live_sync.set_test_synced(playing);
        } else {
            self.plugins.live_sync.status = LiveSyncStatus::Off;
            self.plugins.live_sync.clock_lock.reset();
            self.plugins.live_sync.bump_coarse_revision();
        }
        self.sync_live_sync_audio_cycle();
        self.bump_view_revision();
    }

    pub fn set_live_sync_direction(&mut self, dir: SyncDirection) {
        if self.shell.preferences.live_sync_direction == dir {
            return;
        }
        self.set_live_reload_on_return(false);
        self.shell.preferences.live_sync_direction = dir;
        self.plugins.live_sync.last_transport_sample_ns = None;
        self.plugins.live_sync.pending_play_toggle = None;
        self.plugins.live_sync.pending_outbound_uri = None;
        self.plugins.live_sync.last_observed_seek_rev = self.playback.playhead_seek_revision;
        self.plugins.live_sync.last_outbound_uri_at = None;
        self.plugins.live_sync.seek_landing = None;
        if dir == SyncDirection::EditsOnly {
            self.plugins.live_sync.clock_lock.reset();
            self.plugins.live_sync.last_drift_ms = 0.0;
            self.reset_live_sync_rate_ratio();
            self.refresh_live_sync_audio_gains(true);
        }
        self.sync_live_sync_audio_cycle();
        self.plugins.live_sync.bump_coarse_revision();
        self.save_preferences();
    }

    pub fn set_live_sync_audio_routing(&mut self, routing: SyncAudioRouting) {
        if self.shell.preferences.live_sync_audio_routing == routing {
            return;
        }
        self.shell.preferences.live_sync_audio_routing = routing;
        if routing == SyncAudioRouting::VisualOnly && self.plugins.live_sync.is_transport_synced(&self.shell.preferences) && self.is_playing() {
            let pos = self.position_ms();
            self.pause_for_live_sync(pos);
        }
        self.refresh_live_sync_audio_gains(true);
        self.plugins.live_sync.bump_coarse_revision();
        self.save_preferences();
    }

    pub fn set_live_sync_offset_ms(&mut self, offset_ms: f32) {
        let clamped = if offset_ms.is_finite() { offset_ms.clamp(-150.0, 150.0) } else { 0.0 };
        if (self.shell.preferences.live_sync_offset_ms - clamped).abs() < 1e-4 {
            return;
        }
        self.shell.preferences.live_sync_offset_ms = clamped;
        self.plugins.live_sync.bump_coarse_revision();
        self.save_preferences();
    }

    pub fn set_live_sync_control_osu_play(&mut self, enabled: bool) {
        if self.shell.preferences.live_sync_control_osu_play == enabled {
            return;
        }
        self.shell.preferences.live_sync_control_osu_play = enabled;
        self.plugins.live_sync.seek_landing = None;
        self.plugins.live_sync.pending_play_toggle = None;
        self.plugins.live_sync.bump_coarse_revision();
        self.save_preferences();
    }

    pub fn set_live_sync_auto_push_edits(&mut self, enabled: bool) {
        if self.shell.preferences.live_sync_auto_push_edits == enabled {
            return;
        }
        self.shell.preferences.live_sync_auto_push_edits = enabled;
        if !enabled {
            self.set_live_reload_on_return(false);
            self.plugins.live_sync.auto_push_due = None;
            self.plugins.live_sync.beat_divisor_push_due = None;
        }
        self.plugins.live_sync.bump_coarse_revision();
        self.save_preferences();
    }

    pub fn set_live_sync_auto_switch_diff(&mut self, enabled: bool) {
        if self.shell.preferences.live_sync_auto_switch_diff == enabled {
            return;
        }
        self.shell.preferences.live_sync_auto_switch_diff = enabled;
        self.plugins.live_sync.last_auto_switch_path = None;
        self.plugins.live_sync.bump_coarse_revision();
        self.save_preferences();
    }

    /// Resolves pending 3-way hitsound merge conflicts (`take_osu == false` keeps dawsu!'s hits;
    /// `take_osu == true` adopts osu!'s hits in one undoable `"Resolve osu! sync conflicts"` step).
    pub fn resolve_live_sync_conflicts(&mut self, take_osu: bool) {
        if !self.edit_disputed() {
            return;
        }
        let count = self.dispute_count();
        let conflicts = std::mem::take(&mut self.plugins.live_sync.pending_conflicts);
        if let Some(doc) = self.doc_session.document.as_mut() {
            let bodies = std::mem::take(&mut doc.delivery.body_conflicts);
            for conflict in &conflicts {
                doc.delivery.observed.remove(&conflict.moment_id);
                if take_osu {
                    doc.delivery.observed.insert(conflict.moment_id, conflict.incoming_hits.clone());
                    doc.delivery.protected.remove(&conflict.moment_id);
                    doc.delivery.noted.remove(&conflict.moment_id);
                }
            }
            for (i, state) in &bodies {
                doc.delivery.observed_bodies.remove(i);
                if take_osu {
                    doc.delivery.observed_bodies.insert(*i, state.clone());
                    doc.delivery.protected_bodies.remove(i);
                    doc.delivery.noted_bodies.remove(i);
                }
            }
            if take_osu {
                let _ = doc.composer.history.apply("Resolve osu! sync conflicts", true, |h| {
                    for (i, state) in bodies {
                        h.set_body_state(i, state);
                    }
                    apply_conflict_resolution(h, &conflicts, true);
                    Ok::<_, std::convert::Infallible>(())
                });
            } else {
                // The conflict blocked the automatic save: the next poll starts it again.
                self.plugins.live_sync.last_observed_edit_version = None;
                self.plugins.live_sync.auto_push_last_failed_version = None;
            }
        }
        let hits = if count == 1 { "1 hit".to_string() } else { format!("{count} hits") };
        if take_osu {
            self.sync_audio();
            self.shell.status = format!("Took osu!'s version of {hits}.");
        } else {
            self.shell.status = format!("Kept dawsu!'s version of {hits}.");
        }
        self.plugins.live_sync.bump_coarse_revision();
        self.bump_view_revision();
    }

    /// Opens the mismatched `osu!stable` difficulty when clean, or explains why it cannot switch yet.
    pub fn switch_to_live_sync_map(&mut self) {
        let LiveSyncStatus::MapMismatch { active_osu_path, .. } = &self.plugins.live_sync.status else {
            return;
        };
        if active_osu_path.as_os_str().is_empty() {
            self.shell.status = "osu!'s active beatmap path could not be resolved inside your Songs folder.".into();
            self.bump_view_revision();
            return;
        }
        if self.is_dirty() {
            self.shell.status = "Save or discard your edits before switching to osu!'s active difficulty.".into();
            self.bump_view_revision();
            return;
        }
        let target = active_osu_path.clone();
        self.plugins.live_sync.last_auto_switch_path = Some(target.clone());
        self.request_open(target);
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/live_sync_ops/tests/mod.rs"]
mod tests;

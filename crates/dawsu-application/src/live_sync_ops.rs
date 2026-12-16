//! Lockstep Cycle, Song Object selection sync, Beat Snap Divisor sync, and unified outbound URI
//! dispatch for `osu!stable` Editor Live Sync.

use crate::live_sync_merge::expected_window_title_for_doc;
use crate::Application;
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
    /// Used by `apps/native` to mimic `osu!`'s centered beat-snapped scroll ONLY while Live Sync is
    /// active, leaving saved preferences and offline editor behavior completely untouched.
    pub fn live_sync_osu_scroll_active(&self) -> bool {
        self.live_sync.is_transport_synced(&self.preferences)
    }

    /// Cycle range forwarded to `dawsu-audio`. Suppressed while Live Sync is transport-synced so
    /// `dawsu-audio` never wraps independently against `osu!stable`; restored immediately when Sync
    /// turns off or enters `EditsOnly`.
    pub(crate) fn effective_audio_cycle(&self) -> Option<(f64, f64)> {
        if self.live_sync.is_transport_synced(&self.preferences) {
            None
        } else {
            self.cycle.then_some((self.locator_left, self.locator_right))
        }
    }

    /// Re-synchronizes `dawsu-audio`'s Cycle range with the current Live Sync transport state.
    pub(crate) fn sync_live_sync_audio_cycle(&mut self) {
        self.live_sync.cycle_triggered = false;
        if let Some(a) = &self.audio {
            a.cycle(self.effective_audio_cycle());
        }
    }

    pub(crate) fn ingest_live_sync_sample(&mut self, arrival_ns: i64, live_ms: f64, offset_ms: f64) {
        let step = self.live_sync.clock_lock.ingest_sample(arrival_ns, live_ms);
        // Rearm only after seeing the leader leave the trigger range. Check every tick so a
        // short loop can land and reach its next boundary in the same UI frame.
        if self.live_sync.cycle_triggered
            && live_ms.is_finite()
            && !self.live_sync.clock_lock.is_suppressed(arrival_ns)
            && live_sync_cycle_target(live_ms, self.locator_left, self.locator_right).is_none()
        {
            self.live_sync.cycle_triggered = false;
        }
        for action in step.actions {
            self.apply_live_sync_action(action, offset_ms);
        }
    }

    /// Drives lockstep Cycle (Loop `L < R` and Skip `L > R`) in `Bidirectional` Live Sync by
    /// wrapping `osu!stable` and `dawsu!` together through one outbound seek URI.
    pub(crate) fn poll_live_sync_cycle(&mut self, now_ns: i64) {
        if !self.cycle || self.is_isolated_live_sync_root() {
            return;
        }
        let Some(target_ms) = self.prepare_cycle_seek(now_ns) else {
            return;
        };
        let osu_exe = self.live_sync.latest_snapshot.as_ref().and_then(|s| s.resolved_osu_exe.clone());
        let (tx, rx) = mpsc::channel();
        self.live_sync.outbound_job = Some(rx);
        self.live_sync.outbound_job_is_reload = false;
        std::thread::spawn(move || {
            let _ = tx.send(crate::osu_link::send_osu_edit_seek(target_ms, &[], osu_exe.as_deref()));
        });
    }

    fn prepare_cycle_seek(&mut self, now_ns: i64) -> Option<f64> {
        let can_cycle = self.cycle
            && self.live_sync.is_transport_synced(&self.preferences)
            && self.preferences.live_sync_direction == SyncDirection::Bidirectional
            && !self.is_stroke_open()
            && self.live_sync.clock_lock.transport() == TransportState::Playing;

        if !can_cycle || self.live_sync.cycle_triggered || self.live_sync.outbound_job.is_some() || self.live_sync.clock_lock.is_suppressed(now_ns) {
            return None;
        }

        let target_ms = self.live_sync.clock_lock.leader_song_ms(now_ns).and_then(|ms| live_sync_cycle_target(ms, self.locator_left, self.locator_right))?;

        self.live_sync.cycle_triggered = true;
        self.live_sync.pending_outbound_uri = None;
        // Park dawsu! cleanly at `target_ms` and release suppression the instant `osu!stable`
        // lands at `target_ms`, eliminating post-wrap phase overshoot and backward stutter.
        let offset_ms = f64::from(self.preferences.live_sync_offset_ms);
        self.pause_for_live_sync((target_ms + offset_ms).max(0.0));
        self.live_sync.clock_lock.await_outbound_seek(now_ns, target_ms, 500_000_000, true);
        Some(target_ms)
    }

    /// Computes `(earliest_ms, verified_combos)` for the currently selected Song Objects in object
    /// time order. Returns an empty `combos` vec whenever the mode does not support combo numbers,
    /// selection includes a spinner or exceeds [`MAX_OSU_EDIT_SELECTION_COMBOS`], or `osu!stable`'s
    /// greedy forward combo scan would highlight different objects than selected in `dawsu!`.
    pub(crate) fn selection_outbound_uri_parts(&self) -> Option<(f64, Vec<u32>)> {
        let doc = self.document.as_ref()?;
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

        if matched == picked {
            Some((earliest_ms, target_combos))
        } else {
            Some((earliest_ms, Vec::new()))
        }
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
                && let Some(start_ms) = self.document.as_ref().and_then(|d| d.file.hit_objects().get(idx).map(|o| o.time()))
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
        self.live_sync.last_observed_seek_rev = self.playhead_seek_revision;
        if !self.preferences.live_sync_enabled
            || self.live_sync.status != LiveSyncStatus::Synced
            || self.preferences.live_sync_direction != SyncDirection::Bidirectional
            || self.document.is_none()
            || self.is_isolated_live_sync_root()
        {
            self.live_sync.pending_outbound_uri = None;
            return;
        }
        if !immediate || self.live_sync.outbound_job.is_some() {
            self.live_sync.pending_outbound_uri = Some(PendingOutboundUri {
                ms,
                combos,
                queued_at: Instant::now(),
                delay: if immediate { Duration::ZERO } else { OUTBOUND_COALESCE_DELAY },
            });
            return;
        }
        self.live_sync.pending_outbound_uri = None;
        let now_ns = dawsu_audio::monotonic_now_ns();
        self.live_sync.clock_lock.await_outbound_seek(now_ns, ms, OUTBOUND_ECHO_SUPPRESS_NS, false);
        let osu_exe = self.live_sync.latest_snapshot.as_ref().and_then(|s| s.resolved_osu_exe.clone());
        let (tx, rx) = mpsc::channel();
        self.live_sync.outbound_job = Some(rx);
        self.live_sync.outbound_job_is_reload = false;
        std::thread::spawn(move || {
            let _ = tx.send(crate::osu_link::send_osu_edit_seek(ms, &combos, osu_exe.as_deref()));
        });
    }

    /// Watches `playhead_seek_revision` for user wheel/keyboard seeks and flushes any matured
    /// `pending_outbound_uri` once no outbound worker is in flight.
    pub(crate) fn flush_pending_outbound_uri(&mut self, now_ns: i64) {
        if self.playhead_seek_revision != self.live_sync.last_observed_seek_rev {
            self.live_sync.last_observed_seek_rev = self.playhead_seek_revision;
            if self.preferences.live_sync_direction == SyncDirection::Bidirectional
                && !self.is_stroke_open()
                && !self.live_sync.clock_lock.is_suppressed(now_ns)
            {
                self.live_sync.pending_outbound_uri = Some(PendingOutboundUri {
                    ms: self.position_ms(),
                    combos: Vec::new(),
                    queued_at: Instant::now(),
                    delay: OUTBOUND_COALESCE_DELAY,
                });
            }
        }
        let ready = self
            .live_sync
            .pending_outbound_uri
            .as_ref()
            .is_some_and(|p| p.queued_at.elapsed() >= p.delay)
            && self.live_sync.outbound_job.is_none();
        if ready && let Some(pending) = self.live_sync.pending_outbound_uri.take() {
            self.dispatch_outbound_uri(pending.ms, pending.combos, true);
        }
    }

    /// Forwards a `dawsu!` Play/Pause toggle (`Space`) to `osu!stable` when the leader's reported
    /// transport state differs from `now_playing`.
    pub fn notify_outbound_play_toggle(&mut self, now_playing: bool) {
        self.live_sync.last_observed_seek_rev = self.playhead_seek_revision;
        self.live_sync.pending_outbound_uri = None;
        self.live_sync.pending_play_toggle = None;
        if !self.preferences.live_sync_enabled
            || self.live_sync.status != LiveSyncStatus::Synced
            || self.preferences.live_sync_direction != SyncDirection::Bidirectional
            || !self.preferences.live_sync_control_osu_play
        {
            return;
        }
        if self.live_sync.outbound_job.is_some() {
            self.live_sync.pending_play_toggle = Some(now_playing);
            return;
        }
        let leader_playing = self.live_sync.clock_lock.transport() == TransportState::Playing;
        if leader_playing == now_playing || self.is_isolated_live_sync_root() {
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
        let seek_ms = if now_playing {
            let dawsu_pos = self.position_ms();
            let leader_pos =
                self.live_sync.clock_lock.leader_song_ms(now_ns).or_else(|| self.live_sync.latest_snapshot.as_ref().and_then(|s| s.live_time_ms));
            leader_pos.is_none_or(|t| (dawsu_pos - t).abs() > 40.0).then_some(dawsu_pos)
        } else {
            None
        };
        let osu_exe = self.live_sync.latest_snapshot.as_ref().and_then(|s| s.resolved_osu_exe.clone());
        let (tx, rx) = mpsc::channel();
        self.live_sync.outbound_job = Some(rx);
        self.live_sync.outbound_job_is_reload = false;
        std::thread::spawn(move || {
            let _ = tx.send(crate::osu_link::send_osu_play_pause_at(&expected_title, seek_ms, osu_exe.as_deref()));
        });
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
        self.live_sync.pending_beat_divisor = None;
        self.live_sync.beat_divisor_push_due = None;
        if let Some(doc) = self.document.as_mut()
            && doc.composer.spacing != desired
        {
            doc.composer.spacing = desired;
            self.bump_view_revision();
        }
    }

    /// Records a `dawsu!` beat-snap divisor change for outbound `[Editor] BeatDivisor` sync while
    /// Live Sync is `Synced` + `Bidirectional`. Does nothing when Sync is off.
    pub(crate) fn on_live_sync_snap_changed(&mut self, beats: u32, divisions: u32) {
        if !self.preferences.live_sync_enabled
            || self.live_sync.status != LiveSyncStatus::Synced
            || self.preferences.live_sync_direction != SyncDirection::Bidirectional
            || beats != 1
            || !OSU_BEAT_DIVISORS.contains(&divisions)
        {
            return;
        }
        let Some(doc) = self.document.as_ref() else {
            return;
        };
        let file_div = doc.file.value("Editor", "BeatDivisor").as_deref().and_then(parse_osu_beat_divisor);
        let live_matches = self.live_sync.last_snapshot_beat_divisor.is_none_or(|d| d == divisions);
        if file_div == Some(divisions) && live_matches {
            self.live_sync.pending_beat_divisor = None;
            self.live_sync.beat_divisor_push_due = None;
            return;
        }
        self.live_sync.pending_beat_divisor = Some(divisions);
        if self.preferences.live_sync_auto_push_edits && !crate::practice::is_practice_mapset_path(&doc.path) {
            self.live_sync.beat_divisor_push_due = Some((divisions, Instant::now()));
        }
    }

    /// Test helper: places Live Sync in `Synced` state without spawning sockets or memory readers.
    #[doc(hidden)]
    pub fn set_live_sync_synced_for_tests(&mut self, enabled: bool, playing: bool) {
        self.preferences.live_sync_enabled = enabled;
        if enabled {
            self.live_sync.set_test_synced_inner(playing);
        } else {
            self.live_sync.status = LiveSyncStatus::Off;
            self.live_sync.clock_lock.reset();
            self.live_sync.bump_coarse_revision();
        }
        self.sync_live_sync_audio_cycle();
        self.bump_view_revision();
    }

    pub fn set_live_sync_direction(&mut self, dir: SyncDirection) {
        if self.preferences.live_sync_direction == dir {
            return;
        }
        self.preferences.live_sync_direction = dir;
        self.live_sync.pending_play_toggle = None;
        if dir == SyncDirection::EditsOnly {
            self.live_sync.clock_lock.reset();
            self.live_sync.last_drift_ms = 0.0;
            self.live_sync.pending_outbound_uri = None;
            self.reset_live_sync_rate_ratio();
            self.refresh_live_sync_audio_gains(true);
        }
        self.sync_live_sync_audio_cycle();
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
            self.live_sync.beat_divisor_push_due = None;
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_editor::tempo::SnapMode;
    use dawsu_live_sync::format_osu_edit_selection_uri;
    use dawsu_test_support::Scratch;
    use std::time::{Duration, Instant};

    const COMBO_AND_DIVISOR_MAP: &str = "\
osu file format v14

[General]
Mode: 0
SampleSet: Normal

[Editor]
BeatDivisor: 1

[Metadata]
Title: SyncOpsTest
Artist: Tester
Creator: Mapper
Version: Hard

[Difficulty]
SliderMultiplier: 1.4
SliderTickRate: 1

[TimingPoints]
0,500,4,1,0,100,1,0

[HitObjects]
100,100,1000,5,0,0:0:0:0:
150,100,1250,1,0,0:0:0:0:
200,100,1500,1,0,0:0:0:0:
250,100,1750,1,0,0:0:0:0:
300,100,2000,5,0,0:0:0:0:
350,100,2250,1,0,0:0:0:0:
400,100,2500,5,0,0:0:0:0:
256,192,3000,12,0,4000,0:0:0:0:
";

    fn wait_idle(app: &mut Application) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.busy {
            app.poll();
            assert!(Instant::now() < deadline, "timed out waiting for app job");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn open_map(scratch: &Scratch, name: &str, text: &str) -> (Application, std::path::PathBuf) {
        let map = scratch.path(name);
        std::fs::write(&map, text).unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.request_open(map.clone());
        wait_idle(&mut app);
        assert!(app.error().is_none(), "{:?}", app.error());
        (app, map)
    }

    #[test]
    fn cycle_rearms_after_a_real_landing_before_the_next_short_loop() {
        let scratch = Scratch::new("live-sync-short-loop");
        let (mut app, _) = open_map(&scratch, "Loop.osu", COMBO_AND_DIVISOR_MAP);
        app.set_locators(1_000.0, 1_050.0, true);
        app.preferences.live_sync_direction = SyncDirection::Bidirectional;
        app.set_live_sync_synced_for_tests(true, true);
        assert_eq!(app.prepare_cycle_seek(40_000_000), Some(1_000.0));
        for ms in (0..=40).step_by(8) {
            let now = (48 + ms) * 1_000_000;
            app.ingest_live_sync_sample(now, 1_000.0 + ms as f64, 0.0);
            assert_eq!(app.prepare_cycle_seek(now), (ms == 40).then_some(1_000.0));
        }
    }

    #[test]
    fn failed_cycle_does_not_repeat_until_the_leader_returns() {
        let scratch = Scratch::new("live-sync-failed-loop");
        let (mut app, _) = open_map(&scratch, "Loop.osu", COMBO_AND_DIVISOR_MAP);
        app.set_locators(1_000.0, 1_050.0, true);
        app.preferences.live_sync_direction = SyncDirection::Bidirectional;
        app.set_live_sync_synced_for_tests(true, true);
        assert_eq!(app.prepare_cycle_seek(40_000_000), Some(1_000.0));
        for ms in (48..=640).step_by(8) {
            app.ingest_live_sync_sample(ms * 1_000_000, 1_000.0 + ms as f64, 0.0);
            assert_eq!(app.prepare_cycle_seek(ms * 1_000_000), None);
        }
        assert_eq!(app.live_sync.clock_lock.transport(), TransportState::Playing);
        app.ingest_live_sync_sample(648_000_000, 1_000.0, 0.0);
        assert_eq!(app.prepare_cycle_seek(648_000_000), None);
        app.ingest_live_sync_sample(688_000_000, 1_040.0, 0.0);
        assert_eq!(app.prepare_cycle_seek(688_000_000), Some(1_000.0));
    }

    #[test]
    fn play_during_seek_queues_only_the_last_request_without_extending_suppression() {
        let scratch = Scratch::new("live-sync-play-during-seek");
        let (mut app, _) = open_map(&scratch, "Play.osu", COMBO_AND_DIVISOR_MAP);
        app.set_live_sync_synced_for_tests(true, false);
        app.preferences.live_sync_direction = SyncDirection::Bidirectional;
        app.preferences.live_sync_control_osu_play = true;
        let (tx, rx) = mpsc::channel();
        app.live_sync.outbound_job = Some(rx);
        app.notify_outbound_play_toggle(true);
        assert_eq!(app.live_sync.pending_play_toggle, Some(true));
        assert!(!app.live_sync.clock_lock.is_suppressed(dawsu_audio::monotonic_now_ns()));
        app.notify_outbound_play_toggle(false);
        assert_eq!(app.live_sync.pending_play_toggle, Some(false));
        tx.send(Ok(())).unwrap();
        app.poll_live_sync_outbound();
        assert!(app.live_sync.outbound_job.is_none());
        app.set_live_sync_direction(SyncDirection::EditsOnly);
        assert!(app.live_sync.pending_play_toggle.is_none(), "must not replay a queued command after changing modes");
    }

    #[test]
    fn cycle_target_handles_normal_loop_skip_range_and_narrow_guard() {
        // Loop (L < R): wrap once leader reaches R - 15 ms.
        assert_eq!(live_sync_cycle_target(2_980.0, 1_000.0, 3_000.0), None);
        assert_eq!(live_sync_cycle_target(2_986.0, 1_000.0, 3_000.0), Some(1_000.0));

        // Skip (L > R): jump R -> L inside [R - 15, L - 15), do not loop outside.
        assert_eq!(live_sync_cycle_target(950.0, 3_000.0, 1_000.0), None);
        assert_eq!(live_sync_cycle_target(990.0, 3_000.0, 1_000.0), Some(3_000.0));
        assert_eq!(live_sync_cycle_target(2_990.0, 3_000.0, 1_000.0), None);

        // Narrow span (< 40 ms) never triggers.
        assert_eq!(live_sync_cycle_target(1_020.0, 1_000.0, 1_030.0), None);
    }

    #[test]
    fn effective_audio_cycle_suppresses_while_synced_and_restores_when_off() {
        let scratch = Scratch::new("live-sync-cycle-restore");
        let (mut app, _) = open_map(&scratch, "Cycle.osu", COMBO_AND_DIVISOR_MAP);
        app.set_locators(1_000.0, 3_000.0, true);
        assert_eq!(app.effective_audio_cycle(), Some((1_000.0, 3_000.0)));

        // Synced + Bidirectional -> dawsu-audio cycle suppressed (lockstep cycle owns it).
        app.set_live_sync_synced_for_tests(true, true);
        assert_eq!(app.effective_audio_cycle(), None);

        // EditsOnly -> independent transport restored.
        app.set_live_sync_direction(SyncDirection::EditsOnly);
        assert_eq!(app.effective_audio_cycle(), Some((1_000.0, 3_000.0)));

        // Back to Bidirectional -> suppressed again; turning Sync OFF restores immediately.
        app.set_live_sync_direction(SyncDirection::Bidirectional);
        assert_eq!(app.effective_audio_cycle(), None);
        app.set_live_sync_synced_for_tests(false, false);
        assert_eq!(app.effective_audio_cycle(), Some((1_000.0, 3_000.0)));
    }

    #[test]
    fn selection_uri_preserves_time_order_and_guards_ambiguous_or_spinner_selections() {
        let scratch = Scratch::new("live-sync-selection-uri");
        let (mut app, _) = open_map(&scratch, "Combos.osu", COMBO_AND_DIVISOR_MAP);
        // Objects:
        // 0: 1000ms combo 1, 1: 1250ms combo 2, 2: 1500ms combo 3, 3: 1750ms combo 4,
        // 4: 2000ms NC combo 1, 5: 2250ms combo 2, 6: 2500ms NC combo 1, 7: 3000ms spinner.

        // Single object -> combo (1)
        app.select_song_object(0, false);
        let (ms, combos) = app.selection_outbound_uri_parts().unwrap();
        assert_eq!(format_osu_edit_selection_uri(ms, &combos), "osu://edit/00:01:000%20(1)");

        // Cross-New-Combo selection (indices 3 and 4 -> combos (4,1), NOT sorted (1,4)!).
        app.select_song_object(3, false);
        app.select_song_object(4, true);
        let (ms, combos) = app.selection_outbound_uri_parts().unwrap();
        assert_eq!(format_osu_edit_selection_uri(ms, &combos), "osu://edit/00:01:750%20(4,1)");

        // Ambiguous non-contiguous selection: indices 0 (combo 1) + 6 (second NC combo 1), skipping index 4 (combo 1).
        // Greedy scan from 1000ms would pick indices [0, 4], NOT [0, 6] -> must fall back to plain timestamp!
        app.select_song_object(0, false);
        app.select_song_object(6, true);
        let (ms, combos) = app.selection_outbound_uri_parts().unwrap();
        assert!(combos.is_empty(), "ambiguous selection must fall back to plain timestamp, got {combos:?}");
        assert_eq!(format_osu_edit_selection_uri(ms, &combos), "osu://edit/00:01:000");

        // Spinner included -> plain timestamp fallback.
        app.select_song_object(7, false);
        let (ms, combos) = app.selection_outbound_uri_parts().unwrap();
        assert!(combos.is_empty());
        assert_eq!(format_osu_edit_selection_uri(ms, &combos), "osu://edit/00:03:000");
    }

    #[test]
    fn beat_divisor_syncs_from_disk_merge_preserving_objects_mode_and_saves_outbound() {
        let scratch = Scratch::new("live-sync-beat-divisor");
        let (mut app, map) = open_map(&scratch, "Divisor.osu", COMBO_AND_DIVISOR_MAP);

        // Put user in SnapMode::Objects, then simulate an osu! save changing BeatDivisor: 1 -> 6.
        app.set_snap_options(true, 1, 4, SnapMode::Objects);
        let prev = app.document().unwrap().file.clone();
        let mut updated = prev.clone();
        updated.set_value("Editor", "BeatDivisor", "6").unwrap();
        let div = changed_osu_file_beat_divisor(&prev, &updated).expect("BeatDivisor change must be detected");
        app.apply_live_beat_divisor(div);
        assert_eq!(app.document().unwrap().composer.spacing.divisions(), 6);
        assert_eq!(app.document().unwrap().composer.snap_mode, SnapMode::Objects, "must preserve SnapMode::Objects");

        // Outbound: changing snap 1/6 -> 1/8 while Synced+Bidirectional writes BeatDivisor: 8 on save.
        app.set_live_sync_synced_for_tests(true, false);
        app.set_snap_options(true, 1, 8, SnapMode::Grid);
        assert_eq!(app.live_sync.pending_beat_divisor, Some(8));
        app.save();
        wait_idle(&mut app);
        assert!(app.error().is_none(), "{:?}", app.error());
        let saved = OsuFile::read(std::fs::read(&map).unwrap()).file;
        assert_eq!(saved.value("Editor", "BeatDivisor").as_deref(), Some("8"));

        // Toggling snap off or switching to Objects mode must NOT queue a BeatDivisor save.
        app.set_snap_options(false, 1, 8, SnapMode::Grid);
        assert_eq!(app.live_sync.pending_beat_divisor, None);
        app.set_snap_options(true, 1, 4, SnapMode::Objects);
        assert_eq!(app.live_sync.pending_beat_divisor, None);

        // Crash recovery must reproduce the saved BeatDivisor: 8 file cleanly AND a follow-up save
        // after turning Sync OFF must keep BeatDivisor: 8 without reverting to 1.
        app.set_live_sync_synced_for_tests(false, false);
        let clap = dawsu_foundation::SampleIdentity::Standard {
            set: dawsu_foundation::SampleSet::Normal,
            sound: dawsu_foundation::Sound::Hit(dawsu_foundation::Hitsound::Clap),
            index: dawsu_foundation::CustomIndex::new(0),
        };
        app.document.as_mut().unwrap().composer.add(1_000.0, clap, 100, 1.0);
        app.save();
        wait_idle(&mut app);
        assert!(app.error().is_none(), "{:?}", app.error());
        let saved2 = OsuFile::read(std::fs::read(&map).unwrap()).file;
        assert_eq!(saved2.value("Editor", "BeatDivisor").as_deref(), Some("8"), "follow-up save after Sync OFF must preserve BeatDivisor: 8");

        // Make an unsaved edit after the BeatDivisor: 8 save, write a crash recovery copy, and
        // verify full end-to-end `restore_recovery` reproduces BeatDivisor: 8 + the unsaved hit!
        let whistle = dawsu_foundation::SampleIdentity::Standard {
            set: dawsu_foundation::SampleSet::Normal,
            sound: dawsu_foundation::Sound::Hit(dawsu_foundation::Hitsound::Whistle),
            index: dawsu_foundation::CustomIndex::new(0),
        };
        app.document.as_mut().unwrap().composer.add(1_250.0, whistle.clone(), 100, 1.0);
        let mut checkpoint = app.checkpoint.clone().expect("checkpoint after save");
        checkpoint.refresh(app.document().unwrap());
        let offer = checkpoint.write(&scratch.path("data")).expect("write recovery copy");

        let mut reopened_app = Application::headless_with_projects(scratch.path("data"));
        reopened_app.restore_recovery(&offer.id).expect("start crash recovery restore");
        wait_idle(&mut reopened_app);
        assert!(reopened_app.error().is_none(), "recovery must reproduce BeatDivisor: 8 cleanly, got {:?}", reopened_app.error());
        let restored_doc = reopened_app.document().expect("restored document");
        assert_eq!(restored_doc.file.value("Editor", "BeatDivisor").as_deref(), Some("8"));
        assert!(
            restored_doc.composer.hitsounds().moments().iter().any(|m| (m.time().ms() - 1_250.0).abs() < 1.0 && m.has_hit(&whistle)),
            "unsaved Whistle edit must be restored cleanly after BeatDivisor save"
        );
    }
}

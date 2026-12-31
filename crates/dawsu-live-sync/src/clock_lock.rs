//! Pure-Rust 2nd-order critically damped leader PLL and follower drift controller.
//!
//! Operates strictly on caller-supplied monotonic timestamps (`now_ns: i64`, sharing
//! `dawsu_audio::dll::monotonic_rel_ns` in `dawsu-application`) so `dawsu-live-sync` has
//! zero dependency on `dawsu-audio` and remains 100% deterministic under unit tests.

mod confirmation;
use std::collections::VecDeque;
use std::f64::consts::{PI, SQRT_2};

/// Standard `osu!stable` editor playback rates.
pub const STANDARD_OSU_RATES: [f64; 4] = [0.25, 0.50, 0.75, 1.00];

/// Relative tolerance (`±1.5%`) for snapping an inferred rate to a standard `osu!stable` rate.
pub const RATE_SNAP_TOLERANCE: f64 = 0.015;

/// Stationary duration before inferring that `osu!stable` paused (`60 ms`).
pub const PAUSE_HYSTERESIS_NS: i64 = 60_000_000;

/// Maximum silence duration with no new telemetry frames while `Playing` before inferring that
/// `osu!stable` paused (`420 ms`), tightened dynamically to `2 * tick + 60 ms` (`>= 90 ms`) when
/// receiving fast 120 Hz direct-reader or low-latency `tosu` ticks.
pub const STALE_PAUSE_NS: i64 = 420_000_000;
const MIN_STALE_PAUSE_NS: i64 = 90_000_000;

/// Inbound leader prediction error above which a seek/jump is declared (`60 ms`).
pub const JUMP_THRESHOLD_MS: f64 = 60.0;

/// Follower drift deadband (`< 2.0 ms` holds `SyncRateRatio = 1.0` to avoid hunting).
pub const DEADBAND_MS: f64 = 2.0;

/// Follower drift threshold above which a hard seek replaces micro-rate trim (`40 ms`).
pub const HARD_SEEK_MS: f64 = 40.0;

/// Minimum follower micro-rate trim ratio (`-2%`).
pub const RATE_RATIO_MIN: f64 = 0.98;

/// Maximum follower micro-rate trim ratio (`+2%`).
pub const RATE_RATIO_MAX: f64 = 1.02;

/// Proportional drift gain (`0.004 / ms` -> pulls a `10 ms` drift to zero over ~`250 ms`).
const PROPORTIONAL_GAIN_PER_MS: f64 = 0.004;

/// Default critically damped leader PLL loop bandwidth (Hz).
const DEFAULT_PLL_BW_HZ: f64 = 0.25;

/// Maximum window retained for smoothed rate estimation (`800 ms`).
const RATE_WINDOW_NS: i64 = 800_000_000;

/// Inferred transport state of the `osu!stable` editor.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TransportState {
    #[default]
    Paused,
    Playing,
}

/// Control action emitted by [`ClockLock`] for `dawsu-application` to apply to `AudioEngine`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SyncAction {
    None,
    StartPlayback { target_ms: f64, rate: f64 },
    PausePlayback { target_ms: f64 },
    SetRate(f64),
    SetRateRatio(f64),
    HardSeek { target_ms: f64 },
}

/// Result of feeding one timestamped `tosu` sample into [`ClockLock::ingest_sample`].
#[derive(Debug, Clone, PartialEq)]
pub struct LeaderStep {
    pub transport: TransportState,
    pub rate: f64,
    pub leader_ms: f64,
    pub actions: Vec<SyncAction>,
}

/// Snaps `raw_rate` to `{0.25, 0.50, 0.75, 1.00}` when within `±1.5%`, otherwise clamps to `0.1..=2.0`.
pub fn snap_osu_rate(raw_rate: f64) -> f64 {
    if !raw_rate.is_finite() || raw_rate <= 0.0 {
        return 1.0;
    }
    for std_rate in STANDARD_OSU_RATES {
        if (raw_rate - std_rate).abs() / std_rate <= RATE_SNAP_TOLERANCE {
            return std_rate;
        }
    }
    raw_rate.clamp(0.1, 2.0)
}

fn closest_standard_rate(raw_rate: f64) -> f64 {
    if !raw_rate.is_finite() || raw_rate <= 0.0 {
        return 1.0;
    }
    STANDARD_OSU_RATES.into_iter().min_by(|a, b| (raw_rate - a).abs().total_cmp(&(raw_rate - b).abs())).unwrap_or(1.0)
}

fn is_near_standard_rate(raw_rate: f64) -> bool {
    raw_rate.is_finite() && STANDARD_OSU_RATES.iter().any(|&r| (raw_rate - r).abs() / r <= 0.06)
}

const HARD_SEEK_COOLDOWN_NS: i64 = 80_000_000;

#[derive(PartialEq, Eq)]
enum SeekLanding {
    Pending,
    Jump,
    Continuous,
}

/// 2nd-order critically damped leader PLL + Play/Pause/Rate detector + follower drift controller.
#[derive(Debug, Clone)]
pub struct ClockLock {
    observation: confirmation::Observation,
    bw_hz: f64,
    transport: TransportState,
    rate: f64,
    pll_initialized: bool,
    anchor_wall_s: f64,
    anchor_song_ms: f64,
    filtered_rate_ms_per_s: f64,
    last_raw_ns: Option<i64>,
    last_raw_live_ms: Option<f64>,
    advance_streak: u8,
    stationary_since_ns: Option<i64>,
    rate_window: VecDeque<(i64, f64)>,
    suppress_until_ns: Option<i64>,
    awaiting_seek_target_ms: Option<f64>,
    // Consecutive clicks can overlap the ±80 ms landing window. Remember the
    // replaced request across intermediate scrub samples and the queue timer.
    superseded_seek_ms: Option<f64>,
    seek_sent_ns: i64,
    parked_for_cycle: bool,
    /// State expected by user commands while telemetry is suppressed or reacquiring after a wrap.
    expected_play: Option<(bool, i64)>,
    /// True only while waiting for `osu!stable` to acknowledge an outbound `expect_playback` toggle.
    awaiting_play_ack: bool,
    last_hard_seek_ns: Option<i64>,
    observed_tick_ns: Option<i64>,
    last_drift_ms: f64,
}

impl Default for ClockLock {
    fn default() -> Self {
        Self::new()
    }
}

impl ClockLock {
    pub fn new() -> Self {
        Self {
            observation: confirmation::Observation::default(),
            bw_hz: DEFAULT_PLL_BW_HZ,
            transport: TransportState::Paused,
            rate: 1.0,
            pll_initialized: false,
            anchor_wall_s: 0.0,
            anchor_song_ms: 0.0,
            filtered_rate_ms_per_s: 1000.0,
            last_raw_ns: None,
            last_raw_live_ms: None,
            advance_streak: 0,
            stationary_since_ns: None,
            rate_window: VecDeque::with_capacity(64),
            suppress_until_ns: None,
            awaiting_seek_target_ms: None,
            superseded_seek_ms: None,
            seek_sent_ns: 0,
            parked_for_cycle: false,
            expected_play: None,
            awaiting_play_ack: false,
            last_hard_seek_ns: None,
            observed_tick_ns: None,
            last_drift_ms: 0.0,
        }
    }

    /// Resets PLL and transport state (for example on disconnect, map switch, or Live Sync toggle).
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Suppresses inbound transport actions until `now_ns + duration_ns` (prevents outbound seek echo).
    pub fn suppress_inbound(&mut self, now_ns: i64, duration_ns: i64) {
        self.observation.invalidate(now_ns);
        if !self.is_suppressed(now_ns) || self.parked_for_cycle {
            self.superseded_seek_ms = None;
        } else if let Some(target) = self.awaiting_seek_target_ms {
            self.superseded_seek_ms = Some(target);
        }
        let until = now_ns.saturating_add(duration_ns.max(0));
        self.suppress_until_ns = Some(self.suppress_until_ns.map_or(until, |prev| prev.max(until)));
        self.awaiting_seek_target_ms = None;
        self.parked_for_cycle = false;
        self.awaiting_play_ack = false;
        self.pll_initialized = false;
        self.advance_streak = 0;
        self.stationary_since_ns = None;
        self.rate_window.clear();
    }

    /// Suppresses stale pre-seek ticks until `osu!stable` jumps onto `target_ms` (within `±80 ms`)
    /// or `duration_ns` expires, releasing suppression immediately upon confirmed landing.
    pub fn await_outbound_seek(&mut self, now_ns: i64, target_ms: f64, duration_ns: i64, rearm_from_paused: bool) {
        self.suppress_inbound(now_ns, duration_ns);
        let safe_target = target_ms.is_finite().then(|| target_ms.max(0.0));
        self.awaiting_seek_target_ms = safe_target;
        self.seek_sent_ns = now_ns;
        self.parked_for_cycle = rearm_from_paused;
        // Park only the follower for a seek overtaking an unconfirmed Stop.
        if rearm_from_paused || self.expected_play.is_some_and(|(play, until)| !play && now_ns < until) {
            self.transport = TransportState::Paused;
            self.anchor_song_ms = safe_target.unwrap_or(0.0);
        }
    }

    /// True while inbound transport events are suppressed following an outbound command.
    pub fn is_suppressed(&self, now_ns: i64) -> bool {
        self.suppress_until_ns.is_some_and(|until| now_ns < until)
    }

    pub fn transport(&self) -> TransportState {
        self.transport
    }

    /// The follower can be parked or waiting for the leader to acknowledge a toggle.
    pub fn leader_playing(&self, now_ns: i64) -> bool {
        if let Some((playing, until)) = self.expected_play
            && now_ns < until
        {
            return playing;
        }
        (self.parked_for_cycle && self.is_suppressed(now_ns)) || self.transport == TransportState::Playing
    }

    /// Remember the requested state without making the drift detector assume playback has started.
    pub fn expect_playback(&mut self, now_ns: i64, duration_ns: i64, playing: bool) {
        self.suppress_inbound(now_ns, duration_ns);
        self.expected_play = Some((playing, now_ns.saturating_add(duration_ns)));
        self.awaiting_play_ack = true;
    }

    pub fn clear_play_expectation(&mut self) {
        self.expected_play = None;
        self.awaiting_play_ack = false;
    }

    pub fn last_drift_ms(&self) -> f64 {
        self.last_drift_ms
    }

    /// Smoothed observed `tosu` inter-packet interval while playing, in milliseconds.
    pub fn observed_tick_ms(&self) -> Option<f64> {
        self.observed_tick_ns.map(|ns| ns as f64 * 1e-6)
    }

    fn effective_stale_pause_ns(&self) -> i64 {
        match self.observed_tick_ns {
            Some(tick) => tick.saturating_mul(2).saturating_add(60_000_000).clamp(MIN_STALE_PAUSE_NS, STALE_PAUSE_NS),
            None => STALE_PAUSE_NS,
        }
    }

    /// Returns the continuous smoothed leader song time (ms) evaluated at `now_ns`.
    pub fn leader_song_ms(&self, now_ns: i64) -> Option<f64> {
        self.last_raw_ns?;
        if self.transport == TransportState::Paused || !self.pll_initialized {
            return Some(self.anchor_song_ms.max(0.0));
        }
        let dt_s = (now_ns as f64 * 1e-9 - self.anchor_wall_s).clamp(-0.5, 2.0);
        let song_ms = self.anchor_song_ms + dt_s * self.filtered_rate_ms_per_s;
        Some(if song_ms.is_finite() { song_ms.max(0.0) } else { self.anchor_song_ms.max(0.0) })
    }

    fn seek_landing(&self, arrival_ns: i64, live_ms: f64) -> SeekLanding {
        let Some(target) = self.awaiting_seek_target_ms else {
            return SeekLanding::Pending;
        };
        let error = (live_ms - target).abs();
        if arrival_ns < self.seek_sent_ns || live_ms < 0.0 || error > 80.0 {
            return SeekLanding::Pending;
        }
        if !self.parked_for_cycle && error > DEADBAND_MS && self.superseded_seek_ms.is_some_and(|old| (live_ms - old).abs() < error) {
            return SeekLanding::Pending;
        }
        let (Some(prev_ns), Some(prev_live)) = (self.last_raw_ns, self.last_raw_live_ms) else {
            return SeekLanding::Jump;
        };
        let dt_ms = arrival_ns.saturating_sub(prev_ns).max(0) as f64 * 1e-6;
        let movement = live_ms - prev_live;
        // Cycle may still be playing through the landing window. Require a real discontinuity.
        let slack_ms = if self.parked_for_cycle { 15.0 } else { 35.0 };
        if movement < -5.0 || movement > dt_ms * 1.5 + slack_ms {
            return SeekLanding::Jump;
        }
        if self.parked_for_cycle || movement.abs() <= 0.5 {
            return SeekLanding::Pending;
        }
        if self.transport == TransportState::Paused {
            return if (prev_live - target).abs() > 80.0 || error <= 5.0 { SeekLanding::Jump } else { SeekLanding::Pending };
        }

        // A short seek may first appear one tick past the target. Distinguish
        // motion at the usual cadence from a jump even if delivery is jittery.
        let tick_ms = self.observed_tick_ms().unwrap_or(dt_ms) * self.rate;
        let near_target = (live_ms - target) >= -DEADBAND_MS && error <= tick_ms + DEADBAND_MS;
        let continuous = (movement - dt_ms * self.rate).abs() <= DEADBAND_MS || (movement - tick_ms).abs() <= DEADBAND_MS;
        if near_target && !continuous {
            return SeekLanding::Jump;
        }
        // If the first tick already tracks a one-tick seek, resume drift control
        // without forcing a discontinuity. A later pass through the target is stale.
        if prev_ns <= self.seek_sent_ns && error <= DEADBAND_MS && movement > 0.5 {
            return SeekLanding::Continuous;
        }
        SeekLanding::Pending
    }

    /// Feeds one `tosu` playhead sample `(arrival_ns, live_ms)` into the leader detector and PLL.
    pub fn ingest_sample(&mut self, arrival_ns: i64, live_ms: f64) -> LeaderStep {
        self.observation.update(arrival_ns, live_ms);
        let mut actions = Vec::new();
        if !live_ms.is_finite() {
            return LeaderStep { transport: self.transport, rate: self.rate, leader_ms: self.anchor_song_ms.max(0.0), actions };
        }

        if self.is_suppressed(arrival_ns) {
            let landing = self.seek_landing(arrival_ns, live_ms);
            if landing == SeekLanding::Pending {
                if self.awaiting_play_ack
                    && self.awaiting_seek_target_ms.is_none()
                    && live_ms >= 0.0
                    && let Some((want_playing, _)) = self.expected_play
                    && let (Some(prev_ns), Some(prev_live_ms)) = (self.last_raw_ns, self.last_raw_live_ms)
                    && self.observation.starts_after_command(prev_ns)
                    && arrival_ns > prev_ns
                {
                    let dt_wall_ms = (arrival_ns - prev_ns) as f64 * 1e-6;
                    let dt_song_ms = live_ms - prev_live_ms;
                    if want_playing {
                        let implied_rate = if dt_wall_ms >= 5.0 { dt_song_ms / dt_wall_ms } else { 0.0 };
                        let within_rate = if dt_wall_ms < 25.0 { dt_song_ms <= dt_wall_ms * 1.5 + 35.0 } else { (0.18..=1.35).contains(&implied_rate) };
                        let advancing = prev_live_ms >= 0.0 && dt_song_ms > 0.5 && (0.0..=600.0).contains(&dt_wall_ms) && dt_song_ms <= 650.0 && within_rate;
                        if advancing {
                            if self.rate_window.is_empty() {
                                self.rate_window.push_back((prev_ns, prev_live_ms));
                            }
                            self.rate_window.push_back((arrival_ns, live_ms));
                            self.advance_streak = self.advance_streak.saturating_add(1);
                            let span_ok = self.rate_window.front().zip(self.rate_window.back()).is_some_and(|(&(t0, m0), &(t1, m1))| {
                                let span_wall_ms = (t1 - t0) as f64 * 1e-6;
                                span_wall_ms >= 5.0 && (0.18..=1.5).contains(&((m1 - m0) / span_wall_ms))
                            });
                            // A lone sparse jump may be the previous seek. Acknowledge
                            // Play only after two advancing intervals after the request.
                            if self.advance_streak >= 2 && span_ok {
                                let initial_rate = self.estimate_startup_rate();
                                self.rate = initial_rate;
                                self.transport = TransportState::Playing;
                                self.suppress_until_ns = None;
                                self.expected_play = None;
                                self.awaiting_play_ack = false;
                                self.stationary_since_ns = None;
                                self.last_hard_seek_ns = Some(arrival_ns);
                                self.init_pll(arrival_ns as f64 * 1e-9, live_ms, initial_rate);
                                self.last_raw_ns = Some(arrival_ns);
                                self.last_raw_live_ms = Some(live_ms);
                                actions.push(SyncAction::StartPlayback { target_ms: live_ms, rate: initial_rate });
                                return LeaderStep { transport: self.transport, rate: self.rate, leader_ms: live_ms, actions };
                            }
                        } else {
                            self.advance_streak = 0;
                            self.rate_window.clear();
                        }
                    } else if self.observation.stationary(arrival_ns) {
                        let paused_ms = live_ms.max(0.0);
                        self.transport = TransportState::Paused;
                        self.suppress_until_ns = None;
                        self.expected_play = None;
                        self.awaiting_play_ack = false;
                        self.pll_initialized = false;
                        self.advance_streak = 0;
                        self.stationary_since_ns = None;
                        self.rate_window.clear();
                        self.anchor_wall_s = arrival_ns as f64 * 1e-9;
                        self.anchor_song_ms = paused_ms;
                        self.last_raw_ns = Some(arrival_ns);
                        self.last_raw_live_ms = Some(live_ms);
                        actions.push(SyncAction::PausePlayback { target_ms: paused_ms });
                        return LeaderStep { transport: self.transport, rate: self.rate, leader_ms: paused_ms, actions };
                    }
                }
                self.last_raw_ns = Some(arrival_ns);
                self.last_raw_live_ms = Some(live_ms);
                if self.awaiting_seek_target_ms.is_none() || self.transport == TransportState::Playing {
                    self.anchor_song_ms = live_ms.max(0.0);
                }
                return LeaderStep { transport: self.transport, rate: self.rate, leader_ms: self.anchor_song_ms, actions };
            }
            // Landing confirms position before the next advancing ticks confirm playback.
            if self.parked_for_cycle {
                self.expected_play = Some((true, arrival_ns.saturating_add(self.effective_stale_pause_ns())));
            }
            // Outbound seek/cycle wrap landed early: lift suppression immediately and re-seed cleanly.
            self.suppress_until_ns = None;
            self.awaiting_seek_target_ms = None;
            self.superseded_seek_ms = None;
            self.parked_for_cycle = false;
            self.awaiting_play_ack = false;
            if self.transport == TransportState::Playing {
                let landed_ms = live_ms.max(0.0);
                self.init_pll(arrival_ns as f64 * 1e-9, landed_ms, self.rate);
                self.last_raw_ns = Some(arrival_ns);
                self.last_raw_live_ms = Some(live_ms);
                if landing == SeekLanding::Jump {
                    self.last_hard_seek_ns = Some(arrival_ns);
                    actions.push(SyncAction::HardSeek { target_ms: landed_ms });
                }
                return LeaderStep { transport: self.transport, rate: self.rate, leader_ms: landed_ms, actions };
            }
            self.last_raw_ns = None;
            self.last_raw_live_ms = None;
        }
        if self.suppress_until_ns.is_some() {
            // A missing seek must not leave the follower parked at the requested position
            // when the leader is stationary and will never emit another position change.
            let missed_seek = self.parked_for_cycle
                || (self.transport == TransportState::Paused
                    && self.awaiting_seek_target_ms.is_some_and(|target| live_ms >= 0.0 && (live_ms - target).abs() > 2.0));
            if missed_seek {
                actions.push(SyncAction::HardSeek { target_ms: live_ms.max(0.0) });
                self.parked_for_cycle = false;
            }
            // Suppression window just ended; discard pre-suppression raw anchor so first frame re-seeds cleanly.
            self.suppress_until_ns = None;
            self.awaiting_seek_target_ms = None;
            self.awaiting_play_ack = false;
            self.last_raw_ns = None;
            self.last_raw_live_ms = None;
        }

        // Negative lead-in (`live_ms < 0.0`): park cleanly at 0.0 ms and never start playback.
        if live_ms < 0.0 {
            self.expected_play = None;
            let was_playing = self.transport == TransportState::Playing;
            self.transport = TransportState::Paused;
            self.pll_initialized = false;
            self.anchor_song_ms = 0.0;
            self.advance_streak = 0;
            self.stationary_since_ns = None;
            self.rate_window.clear();
            self.last_raw_ns = Some(arrival_ns);
            self.last_raw_live_ms = Some(live_ms);
            if was_playing {
                actions.push(SyncAction::PausePlayback { target_ms: 0.0 });
            }
            return LeaderStep { transport: self.transport, rate: self.rate, leader_ms: 0.0, actions };
        }

        let arrival_s = arrival_ns as f64 * 1e-9;
        let (Some(prev_ns), Some(prev_live_ms)) = (self.last_raw_ns, self.last_raw_live_ms) else {
            self.last_raw_ns = Some(arrival_ns);
            self.last_raw_live_ms = Some(live_ms);
            self.anchor_wall_s = arrival_s;
            self.anchor_song_ms = live_ms;
            self.rate_window.push_back((arrival_ns, live_ms));
            return LeaderStep { transport: self.transport, rate: self.rate, leader_ms: live_ms, actions };
        };

        let dt_wall_ms = (arrival_ns - prev_ns) as f64 * 1e-6;
        let dt_song_ms = live_ms - prev_live_ms;

        match self.transport {
            TransportState::Paused => {
                let implied_rate = if dt_wall_ms >= 5.0 { dt_song_ms / dt_wall_ms } else { 0.0 };
                let within_rate = if dt_wall_ms < 25.0 { dt_song_ms <= dt_wall_ms * 1.5 + 35.0 } else { (0.18..=1.35).contains(&implied_rate) };
                let advancing = prev_live_ms >= 0.0 && dt_song_ms > 0.5 && (0.0..=600.0).contains(&dt_wall_ms) && dt_song_ms <= 650.0 && within_rate;
                if advancing {
                    if self.rate_window.is_empty() {
                        self.rate_window.push_back((prev_ns, prev_live_ms));
                    }
                    self.rate_window.push_back((arrival_ns, live_ms));
                    self.advance_streak = self.advance_streak.saturating_add(1);
                    let span_ok = self.rate_window.front().zip(self.rate_window.back()).is_some_and(|(&(t0, m0), &(t1, m1))| {
                        let span_wall_ms = (t1 - t0) as f64 * 1e-6;
                        if span_wall_ms < 5.0 {
                            return false;
                        }
                        let span_rate = (m1 - m0) / span_wall_ms;
                        (0.18..=1.5).contains(&span_rate)
                    });
                    // On slower poll rates (e.g. `tosu` default `POLL_RATE = 150 ms`), a single
                    // clean advancing tick (>= 80 ms wall time within ±6% of a standard osu! rate)
                    // starts playback immediately without false-triggering on paused beat scrolls.
                    let ready_to_start =
                        (self.advance_streak >= 2 && span_ok) || (dt_song_ms >= 25.0 && dt_wall_ms >= 80.0 && is_near_standard_rate(implied_rate));
                    if ready_to_start {
                        let initial_rate = self.estimate_startup_rate();
                        self.rate = initial_rate;
                        self.transport = TransportState::Playing;
                        self.expected_play = None;
                        self.stationary_since_ns = None;
                        self.last_hard_seek_ns = Some(arrival_ns);
                        self.init_pll(arrival_s, live_ms, initial_rate);
                        actions.push(SyncAction::StartPlayback { target_ms: live_ms, rate: initial_rate });
                    } else {
                        self.anchor_wall_s = arrival_s;
                        self.anchor_song_ms = live_ms;
                    }
                } else {
                    self.advance_streak = 0;
                    self.rate_window.clear();
                    self.rate_window.push_back((arrival_ns, live_ms));
                    self.anchor_wall_s = arrival_s;
                    self.anchor_song_ms = live_ms;
                    if dt_song_ms.abs() > 0.5 {
                        actions.push(SyncAction::HardSeek { target_ms: live_ms });
                    }
                }
            }
            TransportState::Playing => {
                if dt_song_ms.abs() <= 0.25 {
                    let since = *self.stationary_since_ns.get_or_insert(prev_ns);
                    if arrival_ns.saturating_sub(since) > PAUSE_HYSTERESIS_NS {
                        self.transport = TransportState::Paused;
                        self.pll_initialized = false;
                        self.advance_streak = 0;
                        self.stationary_since_ns = None;
                        self.rate_window.clear();
                        self.anchor_wall_s = arrival_s;
                        self.anchor_song_ms = live_ms;
                        actions.push(SyncAction::PausePlayback { target_ms: live_ms });
                    }
                } else {
                    self.stationary_since_ns = None;
                    let dt_ns = arrival_ns.saturating_sub(prev_ns);
                    if (4_000_000..=250_000_000).contains(&dt_ns) {
                        self.observed_tick_ns = Some(match self.observed_tick_ns {
                            Some(prev_ewma) => (prev_ewma * 3 + dt_ns) / 4,
                            None => dt_ns,
                        });
                    }
                    let predicted_ms = self.predict_ms(arrival_s);
                    let err_ms = live_ms - predicted_ms;
                    let backward_jump = live_ms < prev_live_ms - 5.0;

                    if !self.pll_initialized {
                        // Re-anchoring right after an outbound suppression window (e.g. Cycle wrap):
                        // initialize the PLL quietly so `evaluate_drift` trims smoothly without a click.
                        self.init_pll(arrival_s, live_ms, self.rate);
                        self.rate_window.clear();
                        self.rate_window.push_back((arrival_ns, live_ms));
                    } else if (arrival_s - self.anchor_wall_s) > 0.80 || err_ms.abs() > JUMP_THRESHOLD_MS || backward_jump {
                        self.init_pll(arrival_s, live_ms, self.rate);
                        self.rate_window.clear();
                        self.rate_window.push_back((arrival_ns, live_ms));
                        actions.push(SyncAction::HardSeek { target_ms: live_ms });
                    } else {
                        self.step_pll(arrival_s, live_ms, dt_song_ms);
                        self.push_rate_sample(arrival_ns, live_ms);
                        if let Some(new_rate) = self.maybe_update_rate() {
                            self.rate = new_rate;
                            self.filtered_rate_ms_per_s = 1000.0 * new_rate;
                            actions.push(SyncAction::SetRate(new_rate));
                        }
                    }
                }
            }
        }

        self.last_raw_ns = Some(arrival_ns);
        self.last_raw_live_ms = Some(live_ms);
        let leader_ms = self.leader_song_ms(arrival_ns).unwrap_or(live_ms);
        LeaderStep { transport: self.transport, rate: self.rate, leader_ms, actions }
    }

    /// Detects a paused `osu!stable` session when `tosu` stops emitting frames (deduplicated
    /// unchanged payloads) for longer than [`STALE_PAUSE_NS`]. Returns the anchored pause time
    /// when transitioning from `Playing` to `Paused`.
    pub fn check_stale_pause(&mut self, now_ns: i64) -> Option<f64> {
        if self.transport != TransportState::Playing {
            return None;
        }
        let last_ns = self.last_raw_ns?;
        if now_ns.saturating_sub(last_ns) <= self.effective_stale_pause_ns() {
            return None;
        }
        let anchor_ms = self.last_raw_live_ms.unwrap_or(self.anchor_song_ms).max(0.0);
        self.transport = TransportState::Paused;
        self.pll_initialized = false;
        self.advance_streak = 0;
        self.stationary_since_ns = None;
        self.rate_window.clear();
        self.anchor_wall_s = now_ns as f64 * 1e-9;
        self.anchor_song_ms = anchor_ms;
        self.last_drift_ms = 0.0;
        Some(anchor_ms)
    }

    /// Evaluates follower drift against `audible_dawsu_ms` and returns the next control action:
    /// deadband (`< 2 ms` -> `1.0`), smooth micro-rate trim (`2..=40 ms` -> `0.98..=1.02`), or
    /// hard seek (`> 40 ms`).
    pub fn evaluate_drift(&mut self, now_ns: i64, audible_dawsu_ms: f64, offset_ms: f64, dawsu_playing: bool) -> SyncAction {
        if self.is_suppressed(now_ns) {
            return SyncAction::None;
        }
        let offset = if offset_ms.is_finite() { offset_ms } else { 0.0 };
        if let Some(pause_ms) = self.check_stale_pause(now_ns) {
            let target_ms = (pause_ms + offset).max(0.0);
            return if dawsu_playing { SyncAction::PausePlayback { target_ms } } else { SyncAction::None };
        }
        let Some(leader_ms) = self.leader_song_ms(now_ns) else {
            return SyncAction::None;
        };
        let target_ms = (leader_ms + offset).max(0.0);

        match self.transport {
            TransportState::Paused => {
                self.last_drift_ms = 0.0;
                if dawsu_playing { SyncAction::PausePlayback { target_ms } } else { SyncAction::None }
            }
            TransportState::Playing => {
                if !dawsu_playing {
                    self.last_drift_ms = 0.0;
                    return SyncAction::StartPlayback { target_ms, rate: self.rate };
                }
                if !audible_dawsu_ms.is_finite() {
                    return SyncAction::None;
                }
                let err_ms = target_ms - audible_dawsu_ms;
                self.last_drift_ms = err_ms;

                if err_ms.abs() > HARD_SEEK_MS {
                    if self.last_hard_seek_ns.is_some_and(|t| now_ns.saturating_sub(t) < HARD_SEEK_COOLDOWN_NS) {
                        return SyncAction::None;
                    }
                    self.last_hard_seek_ns = Some(now_ns);
                    let now_s = now_ns as f64 * 1e-9;
                    self.init_pll(now_s, leader_ms, self.rate);
                    SyncAction::HardSeek { target_ms }
                } else if err_ms.abs() < DEADBAND_MS {
                    SyncAction::SetRateRatio(1.0)
                } else {
                    let ratio = (1.0 + err_ms * PROPORTIONAL_GAIN_PER_MS).clamp(RATE_RATIO_MIN, RATE_RATIO_MAX);
                    SyncAction::SetRateRatio(ratio)
                }
            }
        }
    }

    fn init_pll(&mut self, arrival_s: f64, live_ms: f64, rate: f64) {
        self.pll_initialized = true;
        self.anchor_wall_s = arrival_s;
        self.anchor_song_ms = live_ms.max(0.0);
        self.filtered_rate_ms_per_s = 1000.0 * rate;
    }

    fn predict_ms(&self, arrival_s: f64) -> f64 {
        let dt_s = (arrival_s - self.anchor_wall_s).clamp(-0.05, 0.80);
        self.anchor_song_ms + dt_s * self.filtered_rate_ms_per_s
    }

    /// 2nd-order critically damped PLL step (ζ = √2/2).
    /// Loop gains use the clean song-time delta (`dt_song_ms / nom_rate`) rather than noisy
    /// packet-arrival delta so zero-mean scheduling jitter never creates a DC phase bias.
    fn step_pll(&mut self, arrival_s: f64, live_ms: f64, dt_song_ms: f64) {
        let dt_s = (arrival_s - self.anchor_wall_s).clamp(-0.05, 0.80);
        let predicted_ms = self.anchor_song_ms + dt_s * self.filtered_rate_ms_per_s;
        let err_ms = live_ms - predicted_ms;

        let nom_rate = (1000.0 * self.rate).max(1.0);
        let dt_gain_s = (dt_song_ms.abs() / nom_rate).clamp(0.005, 0.25);
        let omega_n = 2.0 * PI * self.bw_hz;
        let b = (SQRT_2 * omega_n * dt_gain_s).min(0.5);
        let k_freq = (omega_n * omega_n * dt_gain_s).min(0.25 / dt_gain_s);

        self.anchor_wall_s = arrival_s;
        self.anchor_song_ms = (predicted_ms + b * err_ms).max(0.0);
        self.filtered_rate_ms_per_s = (self.filtered_rate_ms_per_s + k_freq * err_ms).clamp(nom_rate * 0.95, nom_rate * 1.05);
    }

    fn push_rate_sample(&mut self, arrival_ns: i64, live_ms: f64) {
        self.rate_window.push_back((arrival_ns, live_ms));
        while self.rate_window.len() > 2 {
            let oldest_ns = self.rate_window.front().map_or(arrival_ns, |(t, _)| *t);
            if arrival_ns.saturating_sub(oldest_ns) > RATE_WINDOW_NS {
                self.rate_window.pop_front();
            } else {
                break;
            }
        }
    }

    fn estimate_startup_rate(&self) -> f64 {
        let Some(&(t1, m1)) = self.rate_window.back() else {
            return 1.0;
        };
        // When >= 3 samples exist, `rate_window[0]` was the last paused timestamp before the user
        // pressed Play at an unknown moment between `t0` and `t1`. Prefer `rate_window[1]..back`
        // when its span is >= 4 ms so pre-play latency never skews startup rate to 0.5x.
        let &(t0, m0) = if self.rate_window.len() >= 3 && t1.saturating_sub(self.rate_window[1].0) >= 4_000_000 {
            &self.rate_window[1]
        } else if let Some(first) = self.rate_window.front() {
            first
        } else {
            return 1.0;
        };
        let dt_ms = (t1 - t0) as f64 * 1e-6;
        // An individual high-frequency tick can report only a fraction of a
        // buffer. Keep the last speed until several advances corroborate it.
        if dt_ms < 20.0 {
            return self.rate;
        }
        let raw = (m1 - m0) / dt_ms;
        if dt_ms < 80.0 && !self.rate_is_consistent(closest_standard_rate(raw)) {
            return self.rate;
        }
        let snapped = snap_osu_rate(raw);
        if STANDARD_OSU_RATES.iter().any(|&r| (snapped - r).abs() < 1e-6) {
            snapped
        } else if dt_ms < 80.0 {
            closest_standard_rate(raw)
        } else {
            snapped
        }
    }

    // A buffered tick or delayed poll can look exactly like a slower editor speed.
    // Require the two halves of a short observation to agree before changing speed.
    fn rate_is_consistent(&self, rate: f64) -> bool {
        let n = self.rate_window.len();
        if n < 3 {
            return false;
        }
        let (tm, mm) = self.rate_window[n / 2];
        [self.rate_window[0], self.rate_window[n - 1]].into_iter().all(|(t, m)| {
            let dt = (t - tm) as f64 * 1e-6;
            dt.abs() >= 4. && ((m - mm) / dt - rate).abs() < 0.1
        })
    }

    fn maybe_update_rate(&self) -> Option<f64> {
        let (Some(&(t0, m0)), Some(&(t1, m1))) = (self.rate_window.front(), self.rate_window.back()) else {
            return None;
        };
        let dt_ms = (t1 - t0) as f64 * 1e-6;
        // A 1x / 0.25x mismatch exceeds the 60 ms jump threshold in 80 ms.
        // Confirm the speed before that jump would reset the sample window.
        if dt_ms < 48.0 {
            return None;
        }
        let raw = (m1 - m0) / dt_ms;
        let snapped = snap_osu_rate(raw);
        let is_standard = STANDARD_OSU_RATES.iter().any(|&r| (snapped - r).abs() < 1e-6);
        // A buffered restart can still average 75% after 200 ms at full speed.
        // Require agreement across both halves whenever there is a midpoint.
        let sparse = self.rate_window.len() == 2 && dt_ms >= 200.;
        if is_standard && (snapped - self.rate).abs() > 0.01 && (sparse || self.rate_is_consistent(snapped)) { Some(snapped) } else { None }
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-live-sync/unit/clock_lock.rs"]
mod tests;

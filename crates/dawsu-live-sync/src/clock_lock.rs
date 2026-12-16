//! Pure-Rust 2nd-order critically damped leader PLL and follower drift controller.
//!
//! Operates strictly on caller-supplied monotonic timestamps (`now_ns: i64`, sharing
//! `dawsu_audio::dll::monotonic_rel_ns` in `dawsu-application`) so `dawsu-live-sync` has
//! zero dependency on `dawsu-audio` and remains 100% deterministic under unit tests.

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

/// 2nd-order critically damped leader PLL + Play/Pause/Rate detector + follower drift controller.
#[derive(Debug, Clone)]
pub struct ClockLock {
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
    parked_for_cycle: bool,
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
            parked_for_cycle: false,
            last_hard_seek_ns: None,
            observed_tick_ns: None,
            last_drift_ms: 0.0,
        }
    }

    /// Resets PLL and transport state (for example on disconnect, map switch, or Live Sync toggle).
    pub fn reset(&mut self) {
        self.transport = TransportState::Paused;
        self.rate = 1.0;
        self.pll_initialized = false;
        self.anchor_wall_s = 0.0;
        self.anchor_song_ms = 0.0;
        self.filtered_rate_ms_per_s = 1000.0;
        self.last_raw_ns = None;
        self.last_raw_live_ms = None;
        self.advance_streak = 0;
        self.stationary_since_ns = None;
        self.rate_window.clear();
        self.suppress_until_ns = None;
        self.awaiting_seek_target_ms = None;
        self.parked_for_cycle = false;
        self.last_hard_seek_ns = None;
        self.observed_tick_ns = None;
        self.last_drift_ms = 0.0;
    }

    /// Suppresses inbound transport actions until `now_ns + duration_ns` (prevents outbound seek echo).
    pub fn suppress_inbound(&mut self, now_ns: i64, duration_ns: i64) {
        let until = now_ns.saturating_add(duration_ns.max(0));
        self.suppress_until_ns = Some(self.suppress_until_ns.map_or(until, |prev| prev.max(until)));
        self.awaiting_seek_target_ms = None;
        self.parked_for_cycle = false;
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
        self.parked_for_cycle = rearm_from_paused;
        if rearm_from_paused {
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

    pub fn rate(&self) -> f64 {
        self.rate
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

    /// Feeds one `tosu` playhead sample `(arrival_ns, live_ms)` into the leader detector and PLL.
    pub fn ingest_sample(&mut self, arrival_ns: i64, live_ms: f64) -> LeaderStep {
        let mut actions = Vec::new();
        if !live_ms.is_finite() {
            return LeaderStep { transport: self.transport, rate: self.rate, leader_ms: self.anchor_song_ms.max(0.0), actions };
        }

        if self.is_suppressed(arrival_ns) {
            // Confirm a genuine jump onto `target` (never trigger on continuous pre-seek ticks
            // during short seeks or narrow Cycles, and never bypass negative lead-in parking).
            let landed = self.awaiting_seek_target_ms.is_some_and(|target| {
                if live_ms < 0.0 || (live_ms - target).abs() > 80.0 {
                    return false;
                }
                match (self.last_raw_ns, self.last_raw_live_ms) {
                    (Some(prev_ns), Some(prev_live)) => {
                        let dt_wall_ms = (arrival_ns - prev_ns).max(0) as f64 * 1e-6;
                        let jumped_back = live_ms < prev_live - 5.0;
                        // Cycle parks the follower, but the leader may still be playing through
                        // the edge of the landing window. Require a discontinuity in that case.
                        let slack_ms = if self.parked_for_cycle { 15.0 } else { 35.0 };
                        let jumped_fwd = (live_ms - prev_live) > (dt_wall_ms * 1.5 + slack_ms);
                        let paused_jumped = !self.parked_for_cycle && self.transport == TransportState::Paused && (prev_live - target).abs() > 80.0;
                        jumped_back || jumped_fwd || paused_jumped
                    }
                    _ => true,
                }
            });
            if !landed {
                self.last_raw_ns = Some(arrival_ns);
                self.last_raw_live_ms = Some(live_ms);
                if self.awaiting_seek_target_ms.is_none() || self.transport == TransportState::Playing {
                    self.anchor_song_ms = live_ms.max(0.0);
                }
                return LeaderStep { transport: self.transport, rate: self.rate, leader_ms: self.anchor_song_ms, actions };
            }
            // Outbound seek/cycle wrap landed early: lift suppression immediately and re-seed cleanly.
            self.suppress_until_ns = None;
            self.awaiting_seek_target_ms = None;
            self.parked_for_cycle = false;
            if self.transport == TransportState::Playing {
                let landed_ms = live_ms.max(0.0);
                self.init_pll(arrival_ns as f64 * 1e-9, landed_ms, self.rate);
                self.last_raw_ns = Some(arrival_ns);
                self.last_raw_live_ms = Some(live_ms);
                self.last_hard_seek_ns = Some(arrival_ns);
                actions.push(SyncAction::HardSeek { target_ms: landed_ms });
                return LeaderStep { transport: self.transport, rate: self.rate, leader_ms: landed_ms, actions };
            }
            self.last_raw_ns = None;
            self.last_raw_live_ms = None;
        }
        if self.suppress_until_ns.is_some() {
            // A missing seek must not leave the follower parked at the requested position
            // when the leader is stationary and will never emit another position change.
            if self.parked_for_cycle {
                actions.push(SyncAction::HardSeek { target_ms: live_ms.max(0.0) });
                self.parked_for_cycle = false;
            }
            // Suppression window just ended; discard pre-suppression raw anchor so first frame re-seeds cleanly.
            self.suppress_until_ns = None;
            self.awaiting_seek_target_ms = None;
            self.last_raw_ns = None;
            self.last_raw_live_ms = None;
        }

        // Negative lead-in (`live_ms < 0.0`): park cleanly at 0.0 ms and never start playback.
        if live_ms < 0.0 {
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
        if dt_ms < 4.0 {
            return 1.0;
        }
        let raw = (m1 - m0) / dt_ms;
        // If raw hits a standard rate within ±1.5%, use it; for very short jittery windows, snap to closest standard rate.
        let snapped = snap_osu_rate(raw);
        if STANDARD_OSU_RATES.iter().any(|&r| (snapped - r).abs() < 1e-6) {
            snapped
        } else if dt_ms < 80.0 {
            closest_standard_rate(raw)
        } else {
            snapped
        }
    }

    fn maybe_update_rate(&self) -> Option<f64> {
        let (Some(&(t0, m0)), Some(&(t1, m1))) = (self.rate_window.front(), self.rate_window.back()) else {
            return None;
        };
        let dt_ms = (t1 - t0) as f64 * 1e-6;
        if dt_ms < 200.0 {
            return None;
        }
        let raw = (m1 - m0) / dt_ms;
        let snapped = snap_osu_rate(raw);
        let is_standard = STANDARD_OSU_RATES.iter().any(|&r| (snapped - r).abs() < 1e-6);
        if is_standard && (snapped - self.rate).abs() > 0.01 { Some(snapped) } else { None }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pll_locks_within_2ms_under_10ms_jitter() {
        let mut lock = ClockLock::new();
        // Zero-mean +-10 ms scheduling jitter pattern at 50 Hz (20 ms nominal step).
        let jitter_ms: [f64; 8] = [0.0, 9.5, -9.8, 6.2, -10.0, 4.1, -5.5, 5.5];
        let mut max_settled_err_ms = 0.0_f64;

        for k in 0..320usize {
            let true_wall_ns = (k as i64) * 20_000_000;
            let true_song_ms = 10_000.0 + (k as f64) * 20.0;
            let jitter_ns = if k == 0 { 0 } else { (jitter_ms[k % jitter_ms.len()] * 1e6).round() as i64 };
            let arrival_ns = true_wall_ns + jitter_ns;
            let step = lock.ingest_sample(arrival_ns, true_song_ms);
            if k >= 200 {
                assert_eq!(step.transport, TransportState::Playing);
                assert_eq!(step.rate, 1.0);
                let est = lock.leader_song_ms(true_wall_ns).unwrap();
                max_settled_err_ms = max_settled_err_ms.max((est - true_song_ms).abs());
            }
        }
        assert!(max_settled_err_ms < 2.0, "expected leader PLL settled error < 2.0 ms under +-10 ms jitter, got {max_settled_err_ms:.3} ms");
    }

    #[test]
    fn rate_snaps_to_standard_osu_rates_within_1_5_percent() {
        assert_eq!(snap_osu_rate(0.253), 0.25);
        assert_eq!(snap_osu_rate(0.506), 0.50);
        assert_eq!(snap_osu_rate(0.742), 0.75);
        assert_eq!(snap_osu_rate(1.012), 1.00);
        assert!((snap_osu_rate(1.05) - 1.05).abs() < 1e-9);

        for target_rate in STANDARD_OSU_RATES {
            let mut lock = ClockLock::new();
            let mut started_rate = None;
            for k in 0..10usize {
                let ns = (k as i64) * 20_000_000;
                let live_ms = 5_000.0 + (k as f64) * 20.0 * target_rate;
                let step = lock.ingest_sample(ns, live_ms);
                for action in step.actions {
                    if let SyncAction::StartPlayback { rate, .. } = action {
                        started_rate = Some(rate);
                    }
                }
            }
            assert_eq!(started_rate, Some(target_rate), "failed to lock standard rate {target_rate}");
        }
    }

    #[test]
    fn detects_hard_seek_pause_hysteresis_and_drift_bands() {
        let mut lock = ClockLock::new();
        // Start playing at 1.0x.
        for k in 0..6usize {
            lock.ingest_sample((k as i64) * 20_000_000, 1_000.0 + (k as f64) * 20.0);
        }
        assert_eq!(lock.transport(), TransportState::Playing);

        // Follower drift bands: deadband (<2 ms), soft trim (2..=40 ms), hard seek (>40 ms after cooldown).
        let now_ns = 140_000_000;
        let leader = lock.leader_song_ms(now_ns).unwrap();
        assert_eq!(lock.evaluate_drift(now_ns, leader - 1.5, 0.0, true), SyncAction::SetRateRatio(1.0));
        match lock.evaluate_drift(now_ns, leader - 10.0, 0.0, true) {
            SyncAction::SetRateRatio(r) => assert!((r - 1.02).abs() < 1e-6, "expected 1.02 trim, got {r}"),
            other => panic!("expected SetRateRatio, got {other:?}"),
        }
        match lock.evaluate_drift(now_ns, leader - 55.0, 0.0, true) {
            SyncAction::HardSeek { target_ms } => assert!((target_ms - leader).abs() < 0.1),
            other => panic!("expected HardSeek, got {other:?}"),
        }
        // Immediate back-to-back HardSeek inside the 80 ms cooldown is suppressed.
        assert_eq!(lock.evaluate_drift(now_ns + 16_000_000, leader - 55.0, 0.0, true), SyncAction::None);

        // Inbound jump (>60 ms) triggers HardSeek.
        let jump_step = lock.ingest_sample(160_000_000, 5_000.0);
        assert!(jump_step.actions.iter().any(|a| matches!(a, SyncAction::HardSeek { target_ms } if (*target_ms - 5_000.0).abs() < 0.1)));

        // Stationary <= 60 ms stays Playing; > 60 ms transitions to Paused.
        let hold_short = lock.ingest_sample(200_000_000, 5_000.0);
        assert_eq!(hold_short.transport, TransportState::Playing);
        let hold_long = lock.ingest_sample(225_000_000, 5_000.0);
        assert_eq!(hold_long.transport, TransportState::Paused);
        assert!(hold_long.actions.iter().any(|a| matches!(a, SyncAction::PausePlayback { target_ms } if (*target_ms - 5_000.0).abs() < 0.1)));
    }

    #[test]
    fn negative_lead_in_parks_at_zero_and_echo_suppression_blocks_bounce() {
        let mut lock = ClockLock::new();
        // Advancing negative lead-in MUST stay Paused and parked at 0.0 ms.
        for k in 0..8usize {
            let step = lock.ingest_sample((k as i64) * 20_000_000, -1_000.0 + (k as f64) * 20.0);
            assert_eq!(step.transport, TransportState::Paused);
            assert_eq!(step.leader_ms, 0.0);
            assert!(step.actions.is_empty());
        }

        // Echo suppression blocks inbound seeks for 250 ms after an outbound command.
        lock.suppress_inbound(1_000_000_000, 250_000_000);
        assert!(lock.is_suppressed(1_100_000_000));
        let suppressed = lock.ingest_sample(1_100_000_000, 25_000.0);
        assert!(suppressed.actions.is_empty());
        assert_eq!(lock.evaluate_drift(1_100_000_000, 10_000.0, 0.0, true), SyncAction::None);

        // After suppression expires, inbound events resume normally.
        assert!(!lock.is_suppressed(1_250_000_000));
        let resumed = lock.ingest_sample(1_260_000_000, 25_000.0);
        assert_eq!(resumed.leader_ms, 25_000.0);
    }

    #[test]
    fn stale_stream_without_stationary_frames_auto_pauses() {
        let mut lock = ClockLock::new();
        for k in 0..4i64 {
            lock.ingest_sample(k * 20_000_000, 2_000.0 + (k as f64) * 20.0);
        }
        assert_eq!(lock.transport(), TransportState::Playing);
        // No new frames arrive after t = 60 ms (2060 ms song time); 100 ms later stays Playing.
        assert_ne!(lock.evaluate_drift(160_000_000, 2_160.0, 0.0, true), SyncAction::PausePlayback { target_ms: 2_060.0 });
        assert_eq!(lock.transport(), TransportState::Playing);
        // Past STALE_PAUSE_NS (550 ms) after last frame -> transitions to Paused at last raw time + offset.
        let action = lock.evaluate_drift(650_000_000, 2_200.0, 15.0, true);
        assert_eq!(lock.transport(), TransportState::Paused);
        assert_eq!(action, SyncAction::PausePlayback { target_ms: 2_075.0 });
    }

    #[test]
    fn default_tosu_150ms_poll_rate_starts_and_tracks_smoothly() {
        let mut lock = ClockLock::new();
        // Seed paused at 8388 ms, then press Play in osu!stable with 150 ms POLL_RATE.
        lock.ingest_sample(0, 8_388.0);
        let step1 = lock.ingest_sample(150_000_000, 8_538.0);
        assert_eq!(step1.transport, TransportState::Playing, "150 ms poll should start playback on first advancing frame");
        assert!(step1.actions.iter().any(|a| matches!(a, SyncAction::StartPlayback { rate, .. } if (*rate - 1.0).abs() < 1e-6)));
        // Subsequent 150 ms frames stay locked without false stale-pause or hard-seek.
        for k in 2..10i64 {
            let ns = k * 150_000_000;
            let live = 8_388.0 + (k as f64) * 150.0;
            let step = lock.ingest_sample(ns, live);
            assert_eq!(step.transport, TransportState::Playing);
            assert!(step.actions.is_empty(), "steady 150 ms ticks must not hard-seek: {:?}", step.actions);
            let drift = lock.evaluate_drift(ns, live, 0.0, true);
            assert_eq!(drift, SyncAction::SetRateRatio(1.0));
        }
    }

    #[test]
    fn fast_120hz_direct_ticks_track_smoothly_and_do_not_false_play_on_rapid_scroll() {
        let mut lock = ClockLock::new();
        // Rapid paused wheel scroll (+125 ms jumps 12 ms apart) MUST NOT false-trigger Playing.
        lock.ingest_sample(0, 1_000.0);
        let s1 = lock.ingest_sample(12_000_000, 1_125.0);
        let s2 = lock.ingest_sample(24_000_000, 1_250.0);
        assert_eq!(s1.transport, TransportState::Paused);
        assert_eq!(s2.transport, TransportState::Paused);

        // Steady 120 Hz (~8 ms) BASS-like ticks lock cleanly and learn ~8 ms tick cadence.
        lock.reset();
        for k in 0..20i64 {
            lock.ingest_sample(k * 8_000_000, 5_000.0 + (k as f64) * 8.0);
        }
        assert_eq!(lock.transport(), TransportState::Playing);
        let tick = lock.observed_tick_ms().expect("8 ms ticks must update observed_tick_ms");
        assert!((tick - 8.0).abs() < 1.0, "expected ~8 ms tick, got {tick}");
        // Dynamic stale-pause triggers right past 90 ms (not 420 ms!).
        let last_ns = 19 * 8_000_000;
        assert_eq!(lock.check_stale_pause(last_ns + 50_000_000), None);
        assert!(lock.check_stale_pause(last_ns + 95_000_000).is_some());
    }

    #[test]
    fn cycle_skip_requires_a_jump_even_when_continuous_ticks_enter_the_landing_window() {
        let mut clock = ClockLock::new();
        for ms in (0..=96).step_by(8) {
            clock.ingest_sample(ms * 1_000_000, 900.0 + ms as f64);
        }
        clock.await_outbound_seek(96_000_000, 1_100.0, 500_000_000, true);
        for ms in (104..=144).step_by(8) {
            let step = clock.ingest_sample(ms * 1_000_000, 900.0 + ms as f64);
            assert!(step.actions.is_empty());
            assert!(clock.is_suppressed(ms * 1_000_000), "false landing at {} ms", 900 + ms);
        }
        clock.ingest_sample(152_000_000, 1_100.0);
        assert!(!clock.is_suppressed(152_000_000));
    }

    #[test]
    fn cycle_timeout_recovers_the_actual_position_even_if_osu_stays_paused() {
        let mut clock = ClockLock::new();
        clock.ingest_sample(0, 2_995.0);
        clock.await_outbound_seek(0, 1_000.0, 500_000_000, true);
        clock.ingest_sample(100_000_000, 3_010.0);
        let expired = clock.ingest_sample(500_000_000, 3_010.0);
        assert_eq!(expired.actions, [SyncAction::HardSeek { target_ms: 3_010.0 }]);
        assert!(clock.ingest_sample(508_000_000, 3_010.0).actions.is_empty());
    }

    #[test]
    fn outbound_seek_confirmation_lifts_suppression_immediately_on_landing_and_cycle_wraps_without_overshoot() {
        let mut clock = ClockLock::new();
        // Prime 120 Hz playback up to 2992 ms (simulating Lockstep Cycle right locator = 3000 ms).
        let mut t_ns: i64 = 0;
        let mut song_ms = 2_800.0;
        for step in 0..25 {
            let jitter = if step % 2 == 0 { 2.0 } else { -2.0 };
            let _ = clock.ingest_sample(t_ns, song_ms + jitter);
            t_ns += 8_000_000;
            song_ms += 8.0;
        }
        assert_eq!(clock.transport(), TransportState::Playing);
        assert_eq!(clock.rate(), 1.0);

        // Trigger Lockstep Cycle wrap (3000 -> 1000 ms) via await_outbound_seek(rearm_from_paused=true).
        clock.await_outbound_seek(t_ns, 1_000.0, 500_000_000, true);
        assert!(clock.is_suppressed(t_ns));
        assert_eq!(clock.transport(), TransportState::Paused);

        // Stale pre-wrap ticks for 100 ms while osu!.exe IPC is in flight -> zero spurious actions.
        for _ in 0..12 {
            t_ns += 8_000_000;
            song_ms += 8.0;
            let step = clock.ingest_sample(t_ns, song_ms);
            assert!(step.actions.is_empty(), "stale pre-wrap ticks must not trigger actions");
            assert!(clock.is_suppressed(t_ns));
        }

        // At t = +104 ms (well before 500 ms timeout), osu!stable lands at 1000 ms!
        t_ns += 8_000_000;
        let land = clock.ingest_sample(t_ns, 1_000.0);
        assert!(!clock.is_suppressed(t_ns), "suppression must lift immediately upon landing near target_ms");
        assert!(land.actions.is_empty(), "landing alone waits for 2 advancing ticks before starting audio");

        // Two 120 Hz advancing ticks (16 ms) start playback in exact lockstep with < 2 ms error.
        t_ns += 8_000_000;
        let _ = clock.ingest_sample(t_ns, 1_008.0);
        t_ns += 8_000_000;
        let start = clock.ingest_sample(t_ns, 1_016.0);
        assert!(
            matches!(start.actions.as_slice(), [SyncAction::StartPlayback { target_ms, rate }] if (*target_ms - 1_016.0).abs() < 1.0 && (*rate - 1.0).abs() < 1e-6),
            "expected immediate StartPlayback at 1016 ms, got {:?}",
            start.actions
        );

        // Verify paused landing: wrap to 500 ms, osu! lands and stays stationary -> zero StartPlayback!
        clock.await_outbound_seek(t_ns, 500.0, 500_000_000, true);
        t_ns += 32_000_000;
        assert!(clock.ingest_sample(t_ns, 500.0).actions.is_empty());
        assert!(!clock.is_suppressed(t_ns));
        for _ in 0..10 {
            t_ns += 8_000_000;
            let s = clock.ingest_sample(t_ns, 500.0);
            assert!(s.actions.is_empty(), "paused landing must never emit StartPlayback");
            assert_eq!(clock.transport(), TransportState::Paused);
        }

        // Narrow Cycle (50 ms span: 1000..1050 ms): continuous stale ticks past 1035..1051 ms must
        // NOT prematurely lift suppression until a real backward jump to 1000 ms occurs!
        clock.reset();
        let mut nt: i64 = 0;
        for k in 0..10 {
            clock.ingest_sample(nt, 960.0 + (k as f64) * 8.0);
            nt += 8_000_000;
        }
        // At 1032 ms, wrap back to 1000 ms (within 80 ms of 1032 ms!).
        clock.await_outbound_seek(nt, 1_000.0, 500_000_000, true);
        nt += 8_000_000;
        assert!(clock.ingest_sample(nt, 1_040.0).actions.is_empty());
        assert!(clock.is_suppressed(nt), "continuous stale pre-wrap tick must keep suppression active");
        // Now real backward jump arrives -> lifts suppression immediately!
        nt += 8_000_000;
        assert!(clock.ingest_sample(nt, 1_000.0).actions.is_empty());
        assert!(!clock.is_suppressed(nt), "backward jump onto target must lift suppression");

        // Non-finite target must never poison anchor_song_ms, and negative lead-in must never bypass park.
        clock.await_outbound_seek(nt, f64::INFINITY, 500_000_000, true);
        assert!(clock.leader_song_ms(nt).unwrap().is_finite());
        clock.await_outbound_seek(nt, 0.0, 500_000_000, false);
        nt += 8_000_000;
        assert!(clock.ingest_sample(nt, -20.0).actions.is_empty());
        assert!(clock.is_suppressed(nt), "negative lead-in must not trigger early Playing landing");
    }
}

//! Independent evidence for destructive-action gates. A parked follower, command
//! expectation or deduplicated telemetry stream cannot prove that stable paused.
use super::{ClockLock, PAUSE_HYSTERESIS_NS, STALE_PAUSE_NS, TransportState};

#[derive(Debug, Clone, Default)]
pub(super) struct Observation {
    after_ns: Option<i64>,
    last: Option<(i64, f64)>,
    since_ns: i64,
}

impl Observation {
    pub(super) fn invalidate(&mut self, now: i64) {
        self.after_ns = Some(now);
        self.last = None;
    }

    pub(super) fn update(&mut self, time: i64, pos: f64) {
        if self.after_ns.is_some_and(|sent| time <= sent) || !pos.is_finite() || pos < 0. {
            self.last = None;
            return;
        }
        if self.last.is_none_or(|(prev, ms)| time <= prev || time.saturating_sub(prev) > STALE_PAUSE_NS || pos != ms) {
            self.since_ns = time;
        }
        self.last = Some((time, pos));
    }

    pub(super) fn starts_after_command(&self, time: i64) -> bool {
        self.after_ns.is_none_or(|sent| time >= sent)
    }

    pub(super) fn stationary(&self, now: i64) -> bool {
        self.last.is_some_and(|(t, _)| (0..=STALE_PAUSE_NS).contains(&now.saturating_sub(t)) && t.saturating_sub(self.since_ns) > PAUSE_HYSTERESIS_NS)
    }
}

impl ClockLock {
    /// Fresh matching readings after the latest outbound intent, independent of the predicted UI state.
    pub fn confirmed_pause(&self, now_ns: i64) -> bool {
        self.transport == TransportState::Paused && !self.is_suppressed(now_ns) && !self.leader_playing(now_ns) && self.observation.stationary(now_ns)
    }
}

#[cfg(test)]
#[path = "../../../../tests/crates/dawsu-live-sync/unit/clock_lock/confirmation.rs"]
mod tests;

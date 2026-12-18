//! A seek issued while playing may pause osu!stable. Wait for a matching
//! landing and a second stationary sample before considering a single Space.
//! Never infer that a toggle is safe from missing telemetry.
use super::{Application, OUTBOUND_SEEK_AWAIT_NS, TransportState};
use dawsu_live_sync::clock_lock::PAUSE_HYSTERESIS_NS;

pub(crate) struct SeekLanding {
    pub(super) sent_ns: i64,
    target_ms: f64,
    state: State,
}

enum State {
    Paused { confirmed: bool },
    Playing,
    Landed { at_ns: i64, position: f64 },
    Stationary { at_ns: i64, position: f64 },
}

// The clock may recover at 500 ms before a slow URI actually reaches the editor.
const REPLY_LIMIT_NS: i64 = 900_000_000;

impl SeekLanding {
    pub(super) fn awaiting_reply(&self, now_ns: i64) -> bool {
        matches!(self.state, State::Playing | State::Paused { confirmed: false }) && now_ns.saturating_sub(self.sent_ns) < REPLY_LIMIT_NS
    }

    pub(super) fn new(sent_ns: i64, target_ms: f64, playing: bool, confirmed: bool) -> Self {
        Self { sent_ns, target_ms, state: if playing { State::Playing } else { State::Paused { confirmed } } }
    }

    pub(super) fn confirmed(&self) -> bool {
        matches!(self.state, State::Paused { confirmed: true })
    }

    pub(super) fn pending_target(&self, now: i64) -> Option<f64> {
        self.awaiting_reply(now).then_some(self.target_ms)
    }

    // Let the clock recover at 500 ms even if the URI never lands. The
    // old stream may still be advancing beyond a backward target at that point.
    // Once landed, allow time for a stationary tick without reviving stale
    // confirmations if a worker stalls.
    pub(super) fn expired(&self, now_ns: i64) -> bool {
        let elapsed = now_ns.saturating_sub(self.sent_ns);
        match self.state {
            State::Paused { .. } | State::Playing => elapsed >= REPLY_LIMIT_NS,
            State::Landed { at_ns, .. } | State::Stationary { at_ns, .. } => elapsed >= OUTBOUND_SEEK_AWAIT_NS && now_ns.saturating_sub(at_ns) >= 200_000_000,
        }
    }

    fn started_while_playing(&self) -> bool {
        !matches!(self.state, State::Paused { .. })
    }
}

impl Application {
    pub(crate) fn poll_visual_follow(&mut self, now_ns: i64, offset_ms: f64) {
        self.plugins.live_sync.last_drift_ms = 0.0;
        if self.is_playing() {
            self.pause_for_live_sync(self.position_ms());
        }
        // While scrubbing or waiting for the latest seek, the last leader tick is obsolete.
        if self.plugins.live_sync.pending_outbound_uri.is_some() || self.plugins.live_sync.clock_lock.is_suppressed(now_ns) {
            return;
        }
        if let Some(pause_ms) = self.plugins.live_sync.clock_lock.check_stale_pause(now_ns) {
            self.set_playback_position((pause_ms + offset_ms).max(0.0));
            self.plugins.live_sync.last_observed_seek_rev = self.playback.playhead_seek_revision;
        } else if self.plugins.live_sync.clock_lock.transport() == TransportState::Playing
            && let Some(leader_ms) = self.plugins.live_sync.clock_lock.leader_song_ms(now_ns)
        {
            self.set_playback_position((leader_ms + offset_ms).max(0.0));
            self.plugins.live_sync.last_observed_seek_rev = self.playback.playhead_seek_revision;
        }
    }

    // Keep visual feedback and successive wheel steps on the requested position.
    // The audio clock and drift detector continue to use actual playback time.
    pub(crate) fn sync_preview_ms(&self) -> Option<f64> {
        if !self.plugins.live_sync.is_transport_synced(&self.shell.preferences)
            || self.shell.preferences.live_sync_direction != dawsu_live_sync::SyncDirection::Bidirectional
        {
            return None;
        }
        if let Some(pending) = &self.plugins.live_sync.pending_outbound_uri {
            return pending.combos.is_empty().then_some(pending.ms);
        }
        self.plugins.live_sync.seek_landing.as_ref()?.pending_target(dawsu_audio::monotonic_now_ns())
    }

    pub(crate) fn seek_from_grid(&mut self, ms: f64) {
        if !self.plugins.live_sync.is_transport_synced(&self.shell.preferences)
            || self.shell.preferences.live_sync_direction != dawsu_live_sync::SyncDirection::Bidirectional
            || self.is_stroke_open()
        {
            self.seek(ms);
            return;
        }
        let target = ms.clamp(0., self.duration_ms());
        let now = dawsu_audio::monotonic_now_ns();
        let in_flight = self.plugins.live_sync.seek_landing.as_ref().and_then(|s| s.pending_target(now));
        if self.is_playing() && self.shell.preferences.live_sync_audio_routing != dawsu_live_sync::SyncAudioRouting::AllInDawsu {
            self.pause_for_live_sync(target);
        } else {
            self.set_playback_position(target);
            self.playback.playhead_seek_revision = self.playback.playhead_seek_revision.wrapping_add(1);
        }
        self.plugins.live_sync.last_observed_seek_rev = self.playback.playhead_seek_revision;
        // A reversal can return to the exact URI already on its way. Cancel only
        // a superseded plain wheel target, never a selection or queued Play.
        if in_flight.is_some_and(|sent| (sent - target).abs() < 0.5)
            && self.plugins.live_sync.pending_play_toggle.is_none()
            && self.plugins.live_sync.pending_outbound_uri.as_ref().is_none_or(|p| p.combos.is_empty())
        {
            self.plugins.live_sync.pending_outbound_uri = None;
            return;
        }
        self.notify_outbound_seek(target);
    }

    // Direct reports paused positions every 250 ms. tosu may deduplicate them.
    pub(crate) fn discard_if_silent(&mut self, now_ns: i64) -> bool {
        if self.plugins.live_sync.active_source != dawsu_live_sync::TelemetrySource::Direct
            || self.plugins.live_sync.last_transport_sample_ns.is_none_or(|t| now_ns.saturating_sub(t) < 1_000_000_000)
        {
            return false;
        }
        self.plugins.live_sync.clock_lock.clear_play_expectation();
        self.plugins.live_sync.pending_outbound_uri = None;
        self.plugins.live_sync.pending_play_toggle = None;
        self.plugins.live_sync.seek_landing = None;
        self.plugins.live_sync.last_observed_seek_rev = self.playback.playhead_seek_revision;
        true
    }

    // A drag cancels the old resume, but cannot recall a URI already sent.
    pub(crate) fn cancel_seek_resume(&mut self, now_ns: i64) {
        if let Some(sent) = &mut self.plugins.live_sync.seek_landing {
            if sent.awaiting_reply(now_ns) {
                sent.state = State::Paused { confirmed: false };
            } else {
                self.plugins.live_sync.seek_landing = None;
            }
        }
        if self.plugins.live_sync.pending_play_toggle == Some(true) {
            self.plugins.live_sync.pending_play_toggle = None;
        }
    }

    pub(super) fn cancel_stationary_resume(&mut self) -> bool {
        if self.plugins.live_sync.seek_landing.as_ref().is_some_and(|s| matches!(s.state, State::Stationary { .. })) {
            self.plugins.live_sync.clock_lock.clear_play_expectation();
            self.plugins.live_sync.seek_landing = None;
            return true;
        }
        false
    }

    pub(crate) fn playing_seek(&self) -> bool {
        self.plugins.live_sync.seek_landing.as_ref().is_some_and(SeekLanding::started_while_playing)
    }

    pub(crate) fn holding_seek_position(&self) -> bool {
        self.plugins.live_sync.seek_landing.as_ref().is_some_and(|s| matches!(s.state, State::Landed { .. } | State::Stationary { .. }))
    }

    pub(super) fn observe_seek(&mut self, now_ns: i64, ms: f64, offset: f64) {
        let Some(sent) = &mut self.plugins.live_sync.seek_landing else { return };
        if now_ns < sent.sent_ns || !ms.is_finite() {
            return;
        }
        let expired = sent.expired(now_ns);
        let exact = (ms - sent.target_ms).abs() <= 2.;
        // A superseded landing only releases the next request. It must
        // never toggle playback or pull the cursor back to the old target.
        if self.plugins.live_sync.pending_outbound_uri.is_some() {
            if expired {
                self.plugins.live_sync.seek_landing = None;
            } else if exact || (sent.started_while_playing() && (0.0..=40.).contains(&(ms - sent.target_ms))) {
                if sent.started_while_playing() {
                    sent.state = State::Landed { at_ns: now_ns, position: ms };
                } else {
                    self.plugins.live_sync.seek_landing = None;
                }
            }
            return;
        }
        if let State::Paused { confirmed } = &mut sent.state {
            *confirmed = exact && !expired;
            if expired && self.plugins.live_sync.pending_play_toggle == Some(true) {
                self.seek_play_timeout();
            } else if expired && !exact {
                self.plugins.live_sync.seek_landing = None;
                self.plugins.live_sync.last_error = Some("osu!stable did not confirm the jump. Following its reported position.".into());
                self.plugins.live_sync.bump_coarse_revision();
                self.bump_view_revision();
            } else if expired
                || (self.plugins.live_sync.pending_play_toggle.is_none()
                    && (exact || !self.plugins.live_sync.clock_lock.is_suppressed(now_ns) && (ms - sent.target_ms).abs() <= 80.))
            {
                self.plugins.live_sync.seek_landing = None;
            }
            return;
        }
        let clock = &self.plugins.live_sync.clock_lock;
        if expired {
            self.plugins.live_sync.seek_landing = None;
            return;
        }
        if clock.is_suppressed(now_ns) {
            return;
        }
        match sent.state {
            // Slow seeks can report the old stream or a transient position near zero
            // after suppression ends. Only an exact landing can arm a restart.
            State::Playing if now_ns.saturating_sub(sent.sent_ns) >= OUTBOUND_SEEK_AWAIT_NS && (ms - sent.target_ms).abs() > 80. => {}
            State::Playing if exact => {
                sent.state = State::Landed { at_ns: now_ns, position: ms };
                // Cycle is already parked. Hold wheel audio too so the first
                // beats are not heard twice while waiting for the next tick.
                if self.is_playing() {
                    self.pause_for_live_sync((ms + offset).max(0.));
                }
            }
            State::Landed { at_ns, position } if ms == position => {
                if now_ns.saturating_sub(at_ns) > PAUSE_HYSTERESIS_NS && clock.transport() == TransportState::Paused {
                    sent.state = State::Stationary { at_ns, position };
                }
            }
            State::Stationary { position, .. } if ms == position => {}
            // Any movement rules out a seek-induced stop, even if a real
            // pause follows later in this same batch of telemetry.
            _ => self.plugins.live_sync.seek_landing = None,
        }
    }

    // Decide after the entire frame of samples and after the seek worker exits.
    pub(crate) fn poll_pending_play(&mut self, now_ns: i64) {
        if self.discard_if_silent(now_ns) {
            return;
        }
        if self.plugins.live_sync.pending_outbound_uri.is_some()
            && let Some(sent) = &self.plugins.live_sync.seek_landing
        {
            if sent.expired(now_ns) {
                self.plugins.live_sync.seek_landing = None;
            }
            return;
        }
        if let Some(sent) = &mut self.plugins.live_sync.seek_landing
            && sent.started_while_playing()
        {
            if sent.expired(now_ns) {
                self.plugins.live_sync.seek_landing = None;
            } else if matches!(sent.state, State::Stationary { .. }) && self.plugins.live_sync.outbound_job.is_none() {
                // A parked cycle still predicts Playing until its short grace
                // period ends. The actual stationary reply supersedes that guess.
                self.plugins.live_sync.clock_lock.clear_play_expectation();
                if self.plugins.live_sync.pending_play_toggle.take() == Some(false) {
                    self.plugins.live_sync.seek_landing = None;
                    return;
                }
                #[cfg(feature = "sync-diagnostics")]
                self.plugins.live_sync.trace.record("auto_resume_confirmed".into());
                sent.state = State::Paused { confirmed: true };
                self.notify_outbound_play_toggle(true);
                return;
            } else {
                return;
            }
        }
        if self.plugins.live_sync.outbound_job.is_none()
            && let Some(playing) = self.plugins.live_sync.pending_play_toggle.take()
        {
            self.notify_outbound_play_toggle(playing);
        }
    }
}

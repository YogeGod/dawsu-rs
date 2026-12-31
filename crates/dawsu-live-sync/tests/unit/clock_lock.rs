use super::*;

#[test]
fn buffered_cycle_restart_does_not_change_full_speed_to_75_percent() {
    // Direct reader, 100% in stable. First ticks lag until the audio buffer fills.
    let mut clock = ClockLock::new();
    clock.ingest_sample(0, 301787.);
    clock.expect_playback(0, 600_000_000, true);
    for (elapsed, advance) in [
        (23, 8),
        (31, 10),
        (39, 11),
        (48, 12),
        (56, 17),
        (64, 22),
        (72, 29),
        (81, 38),
        (89, 44),
        (98, 47),
        (106, 55),
        (140, 96),
        (174, 124),
        (209, 157),
        (240, 190),
        (280, 224),
        (304, 257),
        (338, 290),
        (371, 324),
        (404, 357),
    ] {
        let step = clock.ingest_sample(elapsed * 1_000_000, 301787. + f64::from(advance));
        assert_eq!(step.rate, 1., "at {elapsed} ms");
    }
    assert_eq!(clock.transport, TransportState::Playing);
}

#[test]
fn short_restart_ticks_do_not_lock_full_speed_playback_at_quarter_speed() {
    for outbound in [true, false] {
        let mut clock = ClockLock::new();
        clock.ingest_sample(0, 191_548.);
        if outbound {
            clock.expect_playback(0, 600_000_000, true);
        }
        clock.ingest_sample(8_000_000, 191_554.);
        let start = clock.ingest_sample(16_000_000, 191_556.);
        assert_eq!(start.transport, TransportState::Playing);
        for k in 3..250 {
            let step = clock.ingest_sample(k * 8_000_000, 191_540. + (k * 8) as f64);
            assert_eq!(step.rate, 1.0, "tick {k}");
            assert!(!step.actions.iter().any(|a| matches!(a, SyncAction::HardSeek { .. })));
        }
        assert_eq!(start.rate, 1.0);
    }
}

#[test]
fn one_delayed_poll_cannot_change_the_playback_speed() {
    for delay_ms in [8, 12, 16, 24] {
        let mut clock = ClockLock::new();
        for k in 0..=50 {
            let t = k * 8;
            // The second advancing packet was read before its timestamp was recorded.
            let arrival = if k == 2 {
                t + delay_ms
            } else if k > 2 {
                t + delay_ms + 1
            } else {
                t
            };
            let song = if k > 2 { arrival } else { t };
            let sample = clock.ingest_sample(arrival * 1_000_000, 191_548. + song as f64);
            assert_eq!(sample.rate, 1., "delay {delay_ms}, tick {k}");
        }
    }
    let mut clock = ClockLock::new();
    for k in 0..=50 {
        let t = k * 8;
        let arrival = if k == 6 {
            t + 16
        } else if k > 6 {
            t + 17
        } else {
            t
        };
        let song = if k > 6 { arrival } else { t };
        let sample = clock.ingest_sample(arrival * 1_000_000, 191_548. + song as f64);
        assert_eq!(sample.rate, 1., "tick {k}");
    }
}

#[test]
fn short_ticks_still_identify_sustained_slow_playback() {
    for rate in STANDARD_OSU_RATES {
        let mut clock = ClockLock::new();
        for k in 0..=10 {
            clock.ingest_sample(k * 8_000_000, 191_548. + (k * 8) as f64 * rate);
        }
        assert_eq!(clock.rate, rate);
    }
}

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

fn seeking_clock(playing: bool) -> ClockLock {
    let mut clock = ClockLock::new();
    for ms in (-48..=0).step_by(8) {
        clock.ingest_sample(ms * 1_000_000, if playing { 1_000.0 + ms as f64 } else { 1_000.0 });
    }
    assert_eq!(clock.leader_playing(0), playing);
    clock
}

#[test]
fn seek_discards_superseded_landing_even_when_close_to_latest_target() {
    for playing in [true, false] {
        for gap in [40., 4., 20., 64., 80., 120., -4., -40.] {
            let mut clock = seeking_clock(playing);
            clock.await_outbound_seek(0, 2_000., 500_000_000, false);
            clock.suppress_inbound(10_000_000, 305_000_000);
            clock.ingest_sample(60_000_000, if playing { 1_060. } else { 1_000. });
            let target = 2_000. + gap;
            clock.await_outbound_seek(66_000_000, target, 500_000_000, false);
            let old = clock.ingest_sample(72_000_000, 2_000.);
            assert!(old.actions.is_empty() && clock.is_suppressed(72_000_000), "stale jump accepted for gap {gap}, playing={playing}");
            let landed = clock.ingest_sample(88_000_000, target);
            assert!(!clock.is_suppressed(88_000_000), "new jump missed for gap {gap}, playing={playing}");
            assert_eq!(landed.leader_ms, target);
            if playing {
                assert_eq!(landed.actions, [SyncAction::HardSeek { target_ms: target }]);
            } else {
                assert!(landed.actions.is_empty());
            }
        }
    }
}

#[test]
fn seek_small_playing_jump_resumes_drift_promptly() {
    for gap in [4., 8., 16., 24., 32., 40., -4.] {
        let mut clock = seeking_clock(true);
        let target = 1_000. + gap;
        clock.await_outbound_seek(0, target, 500_000_000, false);
        let mut resumed = false;
        for ms in (8..=96).step_by(8) {
            let t = ms * 1_000_000;
            let live = target + (ms - 8) as f64;
            let step = clock.ingest_sample(t, live);
            if gap == 8. {
                assert!(step.actions.is_empty(), "ordinary progression must never force a jump");
            }
            if !clock.is_suppressed(t) {
                assert_eq!(clock.evaluate_drift(t, live, 0., true), SyncAction::SetRateRatio(1.));
                resumed = true;
                break;
            }
        }
        assert!(resumed, "still holding after a {gap} ms move");
    }
}

#[test]
fn seek_delayed_by_one_sample_still_relocks_after_old_reply() {
    let mut clock = seeking_clock(true);
    clock.await_outbound_seek(0, 2_000., 500_000_000, false);
    clock.await_outbound_seek(66_000_000, 2_040., 500_000_000, false);
    for (t, pos) in [(72, 2_000.), (80, 2_008.)] {
        assert!(clock.ingest_sample(t * 1_000_000, pos).actions.is_empty());
        assert!(clock.is_suppressed(t * 1_000_000));
    }
    let landed = clock.ingest_sample(88_000_000, 2_048.);
    assert_eq!(landed.actions, [SyncAction::HardSeek { target_ms: 2_048. }]);
    assert!(!clock.is_suppressed(88_000_000));
}

#[test]
fn seek_does_not_confuse_arrival_jitter_with_a_jump() {
    let mut clock = seeking_clock(true);
    clock.await_outbound_seek(0, 1_040., 500_000_000, false);
    for (t, pos) in [(8, 1_008.), (16, 1_016.), (24, 1_024.), (35, 1_032.), (40, 1_040.)] {
        assert!(clock.ingest_sample(t * 1_000_000, pos).actions.is_empty());
        assert!(clock.is_suppressed(t * 1_000_000));
    }
}

#[test]
fn seek_continuous_playback_crossing_target_is_not_a_jump() {
    let mut clock = seeking_clock(true);
    clock.await_outbound_seek(0, 1_040., 500_000_000, false);
    for ms in (8..=80).step_by(8) {
        let t = ms * 1_000_000;
        assert!(clock.ingest_sample(t, 1_000. + ms as f64).actions.is_empty());
        assert!(clock.is_suppressed(t), "continuous playback falsely confirmed a 40 ms seek");
    }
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
fn pause_then_seek_does_not_restart_the_follower_on_landing() {
    let mut clock = ClockLock::new();
    for ms in [0, 20, 40] {
        clock.ingest_sample(ms * 1_000_000, 1000.0 + ms as f64);
    }
    assert_eq!(clock.transport(), TransportState::Playing);
    clock.expect_playback(50_000_000, 600_000_000, false);
    clock.await_outbound_seek(150_000_000, 0.0, 500_000_000, false);
    clock.ingest_sample(160_000_000, 0.0);
    assert!(!clock.is_suppressed(160_000_000));
    assert_eq!(clock.evaluate_drift(160_000_000, 0.0, 0.0, false), SyncAction::None);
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
    assert_eq!(clock.rate, 1.0);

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

#[test]
fn short_paused_forward_seek_lifts_suppression_immediately_on_landing() {
    let mut clock = ClockLock::new();
    clock.ingest_sample(0, 1_000.0);
    clock.await_outbound_seek(10_000_000, 1_030.0, 500_000_000, false);
    // Stale pre-seek tick still at 1000 ms must keep suppression active.
    assert!(clock.ingest_sample(18_000_000, 1_000.0).actions.is_empty());
    assert!(clock.is_suppressed(18_000_000));
    // Actual landing at 1030 ms (30 ms forward while paused) must lift suppression immediately.
    assert!(clock.ingest_sample(26_000_000, 1_030.0).actions.is_empty());
    assert!(!clock.is_suppressed(26_000_000), "short paused forward seek landing must lift suppression immediately");
    assert_eq!(clock.leader_song_ms(26_000_000), Some(1_030.0));
}

#[test]
fn timed_out_paused_outbound_seek_recovers_accurate_follower_position() {
    let mut clock = ClockLock::new();
    clock.ingest_sample(0, 1_000.0);
    clock.await_outbound_seek(0, 5_000.0, 500_000_000, false);
    assert!(clock.ingest_sample(100_000_000, 1_000.0).actions.is_empty());
    let expired = clock.ingest_sample(500_000_000, 1_000.0);
    assert_eq!(expired.actions, [SyncAction::HardSeek { target_ms: 1_000.0 }]);
    assert!(clock.ingest_sample(508_000_000, 1_000.0).actions.is_empty());
}

#[test]
fn missed_pause_does_not_replace_advancing_stable_with_requested_state() {
    let mut clock = ClockLock::new();
    for ms in [150_345, 150_378, 150_411] {
        clock.ingest_sample(ms * 1_000_000, (ms + 127_003) as f64);
    }
    assert_eq!(clock.transport(), TransportState::Playing);
    clock.expect_playback(150_412_000_000, 600_000_000, false);
    assert!(!clock.leader_playing(150_420_000_000), "second Stop sees pause intent");
    for (ms, song) in [(150483, 277491), (150513, 277524), (150579, 277590), (150612, 277622), (150711, 277721), (150936, 277921), (151113, 278124)] {
        let step = clock.ingest_sample(ms * 1_000_000, song as f64);
        assert_eq!(step.transport, TransportState::Playing, "missed Stop at {ms} ms");
    }
    assert!(clock.leader_playing(151_113_000_000));
    assert!(!clock.confirmed_pause(151_113_000_000));
}

#[test]
fn expect_playback_acknowledges_early_on_play_and_pause_without_600ms_blind_window() {
    let mut clock = ClockLock::new();
    clock.ingest_sample(0, 2_000.0);
    clock.expect_playback(0, 600_000_000, true);
    // Stationary pre-play ticks keep suppression active.
    assert!(clock.ingest_sample(8_000_000, 2_000.0).actions.is_empty());
    assert!(clock.is_suppressed(8_000_000));
    assert!(clock.ingest_sample(16_000_000, 2_000.0).actions.is_empty());
    assert!(clock.is_suppressed(16_000_000));
    // Two advancing 120 Hz ticks confirm osu! acknowledged Play and lift suppression immediately.
    assert!(clock.ingest_sample(24_000_000, 2_008.0).actions.is_empty());
    let started = clock.ingest_sample(32_000_000, 2_016.0);
    assert!(!clock.is_suppressed(32_000_000), "Play acknowledgement must lift 600 ms suppression early");
    assert_eq!(started.transport, TransportState::Playing);
    assert!(
        matches!(started.actions.as_slice(), [SyncAction::StartPlayback { target_ms, rate }] if (*target_ms - 2_016.0).abs() < 1.0 && (*rate - 1.0).abs() < 1e-6),
        "expected early StartPlayback at 2016 ms, got {:?}",
        started.actions
    );

    // Now press Space to Pause while playing: stale advancing ticks stay suppressed.
    clock.expect_playback(40_000_000, 600_000_000, false);
    assert!(clock.ingest_sample(48_000_000, 2_024.0).actions.is_empty());
    assert!(clock.is_suppressed(48_000_000));
    assert!(clock.ingest_sample(56_000_000, 2_032.0).actions.is_empty());
    assert!(clock.is_suppressed(56_000_000));
    // Stationary ticks for > PAUSE_HYSTERESIS_NS (60 ms) confirm osu! paused and lift suppression early.
    let mut paused_step = None;
    for step_ms in (64..=128).step_by(8) {
        let s = clock.ingest_sample(step_ms * 1_000_000, 2_032.0);
        if !clock.is_suppressed(step_ms * 1_000_000) {
            paused_step = Some((step_ms, s));
            break;
        }
    }
    let (ack_ms, step) = paused_step.expect("Pause acknowledgement must lift 600 ms suppression early");
    assert!(ack_ms < 200, "expected early Pause ack well before 600 ms, got {ack_ms} ms");
    assert_eq!(step.transport, TransportState::Paused);
    assert_eq!(step.actions, [SyncAction::PausePlayback { target_ms: 2_032.0 }]);
}

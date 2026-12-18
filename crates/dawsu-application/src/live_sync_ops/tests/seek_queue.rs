use super::*;

fn synced(scratch: &Scratch, playing: bool) -> Application {
    let (mut app, _) = open_map(scratch, "Queue.osu", COMBO_AND_DIVISOR_MAP);
    app.shell.preferences.live_sync_direction = SyncDirection::Bidirectional;
    app.shell.preferences.live_sync_control_osu_play = true;
    app.shell.preferences.return_on_stop = false;
    app.playback.simulated_playing = Some(playing);
    app.set_live_sync_synced_for_tests(true, playing);
    if !playing {
        app.ingest_live_sync_sample(dawsu_audio::monotonic_now_ns(), 1000., 0.);
    }
    app.set_playback_position(1000.);
    app.plugins.live_sync.last_observed_seek_rev = app.playback.playhead_seek_revision;
    app
}

fn drain(app: &mut Application) {
    app.poll_live_sync_outbound();
    app.poll_pending_play(dawsu_audio::monotonic_now_ns());
    app.flush_pending_outbound_uri(dawsu_audio::monotonic_now_ns());
}

#[test]
fn pause_before_wheel_timeout_keeps_the_seek() {
    let scratch = Scratch::new("sync-pause-wheel");
    let mut app = synced(&scratch, true);
    app.seek(2500.);
    app.capture_pending_user_seek(dawsu_audio::monotonic_now_ns());
    app.command("play");
    drain(&mut app);
    assert!(!app.transport_playing());
    assert_eq!(app.plugins.live_sync.dispatched_outbound_uris_for_tests, [(2500., vec![])]);
}

#[test]
fn busy_play_preserves_small_seek_even_when_local_cursor_has_advanced() {
    let scratch = Scratch::new("sync-play-wheel");
    let mut app = synced(&scratch, false);
    let (tx, rx) = mpsc::channel();
    app.plugins.live_sync.outbound_job = Some(rx);
    app.seek(1020.);
    app.capture_pending_user_seek(dawsu_audio::monotonic_now_ns());
    app.command("play");
    assert_eq!(app.plugins.live_sync.pending_play_toggle, Some(true));
    assert_eq!(app.plugins.live_sync.pending_outbound_uri.as_ref().map(|p| p.ms), Some(1020.));
    app.set_playback_position(1034.);
    tx.send(Ok(())).unwrap();
    drain(&mut app);
    assert!(app.transport_playing());
    assert_eq!(app.plugins.live_sync.dispatched_outbound_uris_for_tests, [(1020., vec![])]);
    assert!(app.plugins.live_sync.pending_outbound_uri.is_none());
}

#[test]
fn selection_queued_after_busy_toggle_keeps_latest_target_and_combo_order() {
    for playing in [true, false] {
        let scratch = Scratch::new("sync-combo-toggle");
        let mut app = synced(&scratch, playing);
        let (tx, rx) = mpsc::channel();
        app.plugins.live_sync.outbound_job = Some(rx);
        app.command("play");
        app.select_song_object(3, false);
        app.queue_outbound_selection();
        app.select_song_object(4, true);
        app.queue_outbound_selection();
        tx.send(Ok(())).unwrap();
        drain(&mut app);
        assert_eq!(app.transport_playing(), !playing);
        assert_eq!(app.plugins.live_sync.dispatched_outbound_uris_for_tests, [(1750., vec![4, 1])]);
        assert!(app.plugins.live_sync.pending_outbound_uri.is_none());
    }
}

#[test]
fn follow_only_cancels_unsent_actions_even_if_bidirectional_resumes_before_poll() {
    let scratch = Scratch::new("sync-toggle-follow");
    let mut app = synced(&scratch, false);
    let (tx, rx) = mpsc::channel();
    app.plugins.live_sync.outbound_job = Some(rx);
    app.command("play");
    app.notify_outbound_seek(1200.);
    app.set_live_sync_direction(SyncDirection::FollowOsu);
    app.seek(1400.);
    app.set_live_sync_direction(SyncDirection::Bidirectional);
    tx.send(Ok(())).unwrap();
    drain(&mut app);
    assert!(app.plugins.live_sync.pending_outbound_uri.is_none());
    assert!(app.plugins.live_sync.dispatched_outbound_uris_for_tests.is_empty());
    assert!(!app.transport_playing());
}

#[test]
fn wheel_and_pause_in_one_frame_send_only_the_latest_position() {
    let scratch = Scratch::new("sync-toggle-same-frame");
    let mut app = synced(&scratch, true);
    app.seek(1100.);
    app.capture_pending_user_seek(dawsu_audio::monotonic_now_ns());
    app.seek(1600.);
    app.command("play");
    drain(&mut app);
    assert_eq!(app.plugins.live_sync.dispatched_outbound_uris_for_tests, [(1600., vec![])]);
}

#[test]
fn disabling_play_control_cancels_the_toggle_but_keeps_wheel_navigation() {
    let scratch = Scratch::new("sync-toggle-control");
    let mut app = synced(&scratch, false);
    let (tx, rx) = mpsc::channel();
    app.plugins.live_sync.outbound_job = Some(rx);
    app.command("play");
    app.notify_outbound_seek(1200.);
    app.set_live_sync_control_osu_play(false);
    assert!(app.plugins.live_sync.pending_play_toggle.is_none());
    app.set_live_sync_control_osu_play(true);
    tx.send(Ok(())).unwrap();
    drain(&mut app);
    assert_eq!(app.plugins.live_sync.dispatched_outbound_uris_for_tests, [(1200., vec![])]);
    assert!(!app.transport_playing());
}

#[test]
fn cycle_does_not_replace_an_explicit_seek_after_a_stalled_worker() {
    let scratch = Scratch::new("sync-toggle-stall");
    let mut app = synced(&scratch, true);
    app.set_locators(1000., 1050., true);
    app.seek(2500.);
    app.capture_pending_user_seek(40_000_000);
    assert_eq!(app.prepare_cycle_seek(800_000_000), None);
    assert_eq!(app.plugins.live_sync.pending_outbound_uri.as_ref().map(|p| p.ms), Some(2500.));
}

#[test]
fn backward_wheel_then_play_waits_for_the_matching_position_before_toggling() {
    for routing in [SyncAudioRouting::SongInOsu, SyncAudioRouting::AllInDawsu, SyncAudioRouting::VisualOnly] {
        let scratch = Scratch::new("sync-wheel-play-confirm");
        let mut app = synced(&scratch, false);
        app.shell.preferences.live_sync_audio_routing = routing;
        app.command("seekBack");
        let target = app.position_ms();
        assert!(target < 1000.);
        app.command("play");
        assert_eq!(app.plugins.live_sync.dispatched_outbound_uris_for_tests, [(target, vec![])]);
        assert_eq!(app.plugins.live_sync.pending_play_toggle, Some(true), "Space must wait for osu!'s reply");
        assert!(!app.is_playing(), "local audio must not run ahead of the seek");
        let now = dawsu_audio::monotonic_now_ns();
        app.ingest_live_sync_sample(now + 80_000_000, 1000., 0.);
        drain(&mut app);
        assert_eq!(app.plugins.live_sync.pending_play_toggle, Some(true));
        app.ingest_live_sync_sample(now + 96_000_000, target, 0.);
        drain(&mut app);
        assert_eq!(app.plugins.live_sync.pending_play_toggle, None);
        assert_eq!(app.plugins.live_sync.dispatched_outbound_uris_for_tests.len(), 1);
        assert!(app.transport_playing());
        for ms in [104, 112, 120] {
            app.ingest_live_sync_sample(now + ms * 1_000_000, target + (ms - 96) as f64, 0.);
        }
        assert_eq!(app.is_playing(), routing != SyncAudioRouting::VisualOnly);
    }
}

#[test]
fn play_after_dispatched_seek_does_not_send_it_twice_or_start_after_cancel() {
    let scratch = Scratch::new("sync-no-duplicate");
    let mut app = synced(&scratch, false);
    app.seek_timeline(500.);
    app.notify_outbound_seek(500.);
    app.command("play");
    assert_eq!(app.plugins.live_sync.dispatched_outbound_uris_for_tests, [(500., vec![])]);
    assert_eq!(app.plugins.live_sync.pending_play_toggle, Some(true));
    app.command("play");
    app.ingest_live_sync_sample(dawsu_audio::monotonic_now_ns() + 80_000_000, 500., 0.);
    drain(&mut app);
    assert!(!app.transport_playing() && !app.is_playing());
    assert_eq!(app.plugins.live_sync.pending_play_toggle, None);
}

#[test]
fn one_frame_seek_does_not_sample_the_advancing_audio_cursor() {
    let scratch = Scratch::new("sync-exact-wheel-target");
    let mut app = synced(&scratch, true);
    app.command("seekBack");
    let requested = app.position_ms();
    app.set_playback_position(requested + 17.);
    app.capture_pending_user_seek(dawsu_audio::monotonic_now_ns());
    assert_eq!(app.plugins.live_sync.dispatched_outbound_uris_for_tests, [(requested, vec![])]);
    assert!(app.plugins.live_sync.pending_outbound_uri.is_none());
}

#[test]
fn failing_seek_worker_cancels_waiting_play() {
    let scratch = Scratch::new("sync-seek-failed");
    let mut app = synced(&scratch, false);
    app.seek_timeline(500.);
    app.notify_outbound_seek(500.);
    let (tx, rx) = mpsc::channel();
    app.plugins.live_sync.outbound_job = Some(rx);
    app.command("play");
    tx.send(Err("seek failed".into())).unwrap();
    drain(&mut app);
    assert!(!app.transport_playing() && !app.is_playing());
    assert_eq!(app.plugins.live_sync.dispatched_outbound_uris_for_tests.len(), 1);
}

#[test]
fn continuous_wheel_sends_first_and_latest_without_waiting_for_scrolling_to_stop() {
    let scratch = Scratch::new("sync-wheel-stream");
    let mut app = synced(&scratch, false);
    app.command("seekBack");
    let first = app.position_ms();
    assert_eq!(app.plugins.live_sync.dispatched_outbound_uris_for_tests, [(first, vec![])]);
    app.command("seekForward");
    app.command("seekForward");
    assert_eq!(app.plugins.live_sync.dispatched_outbound_uris_for_tests.len(), 1);
    // A responsive editor acknowledges the first seek while the wheel keeps moving.
    app.ingest_live_sync_sample(dawsu_audio::monotonic_now_ns(), first, 0.);
    app.plugins.live_sync.last_outbound_uri_at = Some(Instant::now() - OUTBOUND_COALESCE_DELAY);
    app.command("seekForward");
    assert_eq!(app.plugins.live_sync.dispatched_outbound_uris_for_tests, [(first, vec![]), (app.position_ms(), vec![])]);
    assert!(app.plugins.live_sync.pending_outbound_uri.is_none());
}

#[test]
fn play_after_an_unanswered_seek_times_out_without_toggling() {
    let scratch = Scratch::new("sync-wheel-timeout");
    let mut app = synced(&scratch, false);
    app.command("seekBack");
    app.command("play");
    app.plugins.live_sync.seek_landing.as_mut().unwrap().sent_ns -= OUTBOUND_SEEK_AWAIT_NS;
    drain(&mut app);
    assert_eq!(app.plugins.live_sync.pending_play_toggle, Some(true));
    assert!(app.plugins.live_sync.sent_play_toggles_for_tests.is_empty());
    app.plugins.live_sync.seek_landing.as_mut().unwrap().sent_ns -= 400_000_000;
    drain(&mut app);
    assert!(!app.transport_playing() && !app.is_playing());
    assert!(app.plugins.live_sync.last_error.as_ref().unwrap().contains("did not confirm"));
    app.ingest_live_sync_sample(dawsu_audio::monotonic_now_ns(), 875., 0.);
    drain(&mut app);
    assert!(!app.transport_playing());
}

#[test]
fn locator_play_waits_for_the_range_start_before_local_audio() {
    let scratch = Scratch::new("sync-locator-wait");
    let mut app = synced(&scratch, false);
    app.doc_session.document.as_mut().unwrap().composer.range = Some(dawsu_editor::tools::TimeRange {
        from: dawsu_foundation::SongTime::from_ms(1500.),
        to: dawsu_foundation::SongTime::from_ms(1750.),
        from_row: 0,
        to_row: 1,
    });
    app.command("playLocatorRange");
    assert_eq!(app.plugins.live_sync.dispatched_outbound_uris_for_tests, [(1500., vec![])]);
    assert!(app.transport_playing() && !app.is_playing());
}

#[test]
fn play_from_a_diverged_position_does_not_run_ahead_of_osu() {
    let scratch = Scratch::new("sync-diverged");
    let mut app = synced(&scratch, false);
    app.set_playback_position(500.);
    app.command("play");
    assert_eq!(app.plugins.live_sync.dispatched_outbound_uris_for_tests, [(500., vec![])]);
    assert!(app.transport_playing() && !app.is_playing());
}

fn seek_while_playing(app: &mut Application, cycle: bool) -> (i64, f64) {
    if cycle {
        app.set_locators(1000., 1050., true);
        return (park_cycle_now(app), 1000.);
    }
    app.command("seekBack");
    let target = app.position_ms();
    assert_eq!(app.plugins.live_sync.dispatched_outbound_uris_for_tests, [(target, vec![])]);
    (app.plugins.live_sync.seek_landing.as_ref().unwrap().sent_ns, target)
}

#[test]
fn slow_playing_seek_waits_for_the_actual_stable_confirmation() {
    // Measured with stable under load: still advancing at 497 ms, landing at
    // 538 ms and one stationary confirmation at 621 ms.
    for (cycle, last_tick) in [(false, 497), (true, 497), (false, 510), (true, 510)] {
        let scratch = Scratch::new("slow-playing-seek");
        let mut app = synced(&scratch, true);
        let (sent, target) = seek_while_playing(&mut app, cycle);
        for (elapsed, ms) in [(last_tick, target + 3684.), (538, target), (621, target)] {
            let at = sent + elapsed * 1_000_000;
            app.ingest_live_sync_sample(at, ms, 0.);
            app.poll_pending_play(at);
            assert_eq!(
                app.plugins.live_sync.sent_play_toggles_for_tests.len(),
                usize::from(elapsed == 621),
                "cycle={cycle} last_tick={last_tick} elapsed={elapsed}"
            );
        }
        assert_eq!(app.plugins.live_sync.sent_play_toggles_for_tests, [true]);
    }
}

#[test]
fn late_resume_needs_a_fresh_exact_landing_and_no_user_stop() {
    for case in ["expired", "miss", "stop", "stale_confirmation"] {
        let scratch = Scratch::new("slow-seek-cancel");
        let mut app = synced(&scratch, true);
        let (sent, target) = seek_while_playing(&mut app, true);
        let landed = sent + if case == "expired" { 950_000_000 } else { 538_000_000 };
        let position = if case == "miss" { target + 40. } else { target };
        app.ingest_live_sync_sample(landed, position, 0.);
        app.poll_pending_play(landed);
        if case == "stop" {
            app.command("stop");
        }
        let confirm = landed + if case == "stale_confirmation" { 250_000_000 } else { 83_000_000 };
        app.ingest_live_sync_sample(confirm, position, 0.);
        app.poll_pending_play(confirm);
        assert!(app.plugins.live_sync.sent_play_toggles_for_tests.is_empty(), "{case}");
    }
}

#[test]
fn restart_latency_first_eligible_direct_tick_resumes_once() {
    for cycle in [false, true] {
        let scratch = Scratch::new("first-direct-confirmation");
        let mut app = synced(&scratch, true);
        let (sent, target) = seek_while_playing(&mut app, cycle);
        let landed = sent + 140_000_000;
        for dt in [0, 64, 80] {
            let at = landed + dt * 1_000_000;
            app.ingest_live_sync_sample(at, target, 0.);
            app.poll_pending_play(at);
            assert_eq!(app.plugins.live_sync.sent_play_toggles_for_tests.len(), usize::from(dt >= 64));
        }
    }
}

fn check_stationary_arrival(cycle: bool) {
    for routing in [SyncAudioRouting::SongInOsu, SyncAudioRouting::AllInDawsu, SyncAudioRouting::VisualOnly] {
        let scratch = Scratch::new("sync-stationary-seek");
        let mut app = synced(&scratch, true);
        app.shell.preferences.live_sync_audio_routing = routing;
        app.playback.simulated_playing = Some(routing != SyncAudioRouting::VisualOnly);
        let (sent, target) = seek_while_playing(&mut app, cycle);
        let landed = sent + 120_000_000;
        app.ingest_live_sync_sample(landed, target, 0.);
        app.poll_pending_play(landed);
        assert!(!app.is_playing(), "do not play the first beats twice while waiting for osu!");
        assert!(!app.plugins.live_sync.clock_lock.is_suppressed(landed), "a landing alone cannot justify Space");
        // The direct reader sends one more tick after the play time stops changing.
        app.ingest_live_sync_sample(landed + 76_000_000, target, 0.);
        app.poll_pending_play(landed + 76_000_000);
        assert!(app.plugins.live_sync.clock_lock.is_suppressed(landed + 76_000_000), "no resume after stationary landing");
        assert!(app.transport_playing());
        assert!(!app.is_playing(), "wait for advancing samples before starting the audio engine");
        for dt in [84, 92, 100] {
            app.ingest_live_sync_sample(landed + dt * 1_000_000, target + (dt - 76) as f64, 0.);
            app.poll_pending_play(landed + dt * 1_000_000);
        }
        assert_eq!(app.plugins.live_sync.clock_lock.transport(), TransportState::Playing);
        assert_eq!(app.is_playing(), routing != SyncAudioRouting::VisualOnly);
        assert_eq!(app.plugins.live_sync.sent_play_toggles_for_tests, [true]);
        assert_eq!(app.plugins.live_sync.dispatched_outbound_uris_for_tests.len(), usize::from(!cycle));
        assert!(app.plugins.live_sync.pending_play_toggle.is_none());
    }
}

#[test]
fn wheel_during_playback_resumes_after_a_stationary_landing() {
    check_stationary_arrival(false);
}

#[test]
fn cycle_wrap_resumes_after_a_stationary_landing() {
    check_stationary_arrival(true);
}

#[test]
fn intentional_pause_during_a_seek_must_not_toggle_an_already_paused_editor() {
    for cycle in [false, true] {
        for before in [false, true] {
            let scratch = Scratch::new("sync-user-pause");
            let mut app = synced(&scratch, true);
            let (sent, target) = seek_while_playing(&mut app, cycle);
            if before {
                app.command("play");
            }
            app.ingest_live_sync_sample(sent + 120_000_000, target, 0.);
            if !before {
                app.command("stop");
            }
            app.ingest_live_sync_sample(sent + 196_000_000, target, 0.);
            app.poll_pending_play(sent + 196_000_000);
            assert!(app.plugins.live_sync.sent_play_toggles_for_tests.is_empty(), "Space would start the paused editor");
            assert!(!app.plugins.live_sync.clock_lock.is_suppressed(sent + 196_000_000), "unexpected Space, cycle={cycle}, before={before}");
            assert!(!app.transport_playing() && !app.is_playing());
            assert!(app.plugins.live_sync.pending_play_toggle.is_none());
        }
    }
}

#[test]
fn later_pause_after_advancing_is_not_a_seek_pause() {
    for cycle in [false, true] {
        let scratch = Scratch::new("sync-natural-pause");
        let mut app = synced(&scratch, true);
        let (sent, target) = seek_while_playing(&mut app, cycle);
        for (dt, ms) in [(100, 0.), (108, 8.), (116, 16.), (192, 16.)] {
            app.ingest_live_sync_sample(sent + dt * 1_000_000, target + ms, 0.);
            app.poll_pending_play(sent + dt * 1_000_000);
        }
        assert!(!app.is_playing() && !app.transport_playing());
        assert!(!app.plugins.live_sync.clock_lock.is_suppressed(sent + 192_000_000));
    }
}

#[test]
fn no_resume_on_timeout_miss_or_later_user_input() {
    for case in ["timeout", "miss", "advanced", "disabled", "follow_only", "new_target", "new_drag", "worker_error"] {
        let scratch = Scratch::new("sync-resume-cancel");
        let mut app = synced(&scratch, true);
        let (sent, target) = seek_while_playing(&mut app, false);
        let (tx, rx) = mpsc::channel();
        app.plugins.live_sync.outbound_job = Some(rx);
        let landed = sent + 120_000_000;
        let pos = if case == "miss" { target + 32. } else { target };
        app.ingest_live_sync_sample(landed, pos, 0.);
        app.ingest_live_sync_sample(landed + 76_000_000, pos, 0.);
        app.poll_pending_play(landed + 76_000_000);
        assert!(app.plugins.live_sync.sent_play_toggles_for_tests.is_empty());
        match case {
            "advanced" => app.ingest_live_sync_sample(landed + 84_000_000, target + 8., 0.),
            "disabled" => app.set_live_sync_control_osu_play(false),
            "follow_only" => app.set_live_sync_direction(SyncDirection::FollowOsu),
            "new_target" => app.notify_outbound_seek(1200.),
            "new_drag" => app.seek_timeline(1300.),
            _ => {}
        }
        tx.send(if case == "worker_error" { Err("seek failed".into()) } else { Ok(()) }).unwrap();
        app.poll_live_sync_outbound();
        let now = if case == "timeout" { sent + OUTBOUND_SEEK_AWAIT_NS } else { landed + 96_000_000 };
        app.poll_pending_play(now);
        assert!(app.plugins.live_sync.sent_play_toggles_for_tests.is_empty(), "{case}");
    }
}

#[test]
fn cycle_can_resume_three_consecutive_stationary_wraps() {
    let scratch = Scratch::new("sync-three-wraps");
    let mut app = synced(&scratch, true);
    let (mut sent, target) = seek_while_playing(&mut app, true);
    for lap in 1..=3 {
        let landed = sent + 116_000_000;
        app.ingest_live_sync_sample(landed, target, 0.);
        app.ingest_live_sync_sample(landed + 76_000_000, target, 0.);
        app.poll_pending_play(landed + 76_000_000);
        assert_eq!(app.plugins.live_sync.sent_play_toggles_for_tests, vec![true; lap]);
        for dt in [8, 16, 24, 32, 40] {
            let at = landed + (76 + dt) * 1_000_000;
            app.ingest_live_sync_sample(at, target + dt as f64, 0.);
            app.poll_pending_play(at);
        }
        assert!(app.is_playing());
        sent = landed + 116_000_000;
        if lap < 3 {
            assert_eq!(app.prepare_cycle_seek(sent), Some(target));
        }
    }
}

#[test]
fn crash_trace_waits_for_the_slow_first_seek_before_sending_the_latest() {
    // Speculation: the next wheel step came at +686 ms, the first landing at +798 ms.
    let scratch = Scratch::new("sync-slow-overlap");
    let mut app = synced(&scratch, false);
    app.notify_outbound_seek(247000.);
    let start = dawsu_audio::monotonic_now_ns() - 686_000_000;
    app.plugins.live_sync.seek_landing.as_mut().unwrap().sent_ns = start;
    app.plugins.live_sync.last_outbound_uri_at = Some(Instant::now() - Duration::from_millis(686));
    for elapsed in [323, 390] {
        app.ingest_live_sync_sample(start + elapsed * 1_000_000, 15., 0.);
    }
    app.notify_outbound_seek(247287.);
    assert_eq!(app.plugins.live_sync.dispatched_outbound_uris_for_tests.len(), 1);
    let at = start + 798_000_000;
    app.ingest_live_sync_sample(at, 247000., 0.);
    app.poll_pending_play(at);
    app.flush_pending_outbound_uri(at);
    assert_eq!(app.plugins.live_sync.dispatched_outbound_uris_for_tests, [(247000., vec![]), (247287., vec![])]);
    assert!(app.plugins.live_sync.sent_play_toggles_for_tests.is_empty());
}

#[test]
fn crash_trace_scroll_after_stationary_cycle_landing_preserves_play_unless_stopped() {
    for stop in [false, true] {
        let scratch = Scratch::new("sync-scroll-replaces-cycle");
        let mut app = synced(&scratch, true);
        let (sent, target) = seek_while_playing(&mut app, true);
        for dt in [120, 186] {
            app.ingest_live_sync_sample(sent + dt * 1_000_000, target, 0.);
        }
        // The temporary Cycle prediction can expire while the foreground worker is busy.
        app.plugins.live_sync.clock_lock.clear_play_expectation();
        if stop {
            app.command("stop");
        }
        app.notify_outbound_seek(720.);
        for dt in [320, 386] {
            let at = sent + dt * 1_000_000;
            app.ingest_live_sync_sample(at, 720., 0.);
            app.poll_pending_play(at);
        }
        assert_eq!(app.plugins.live_sync.sent_play_toggles_for_tests, if stop { vec![] } else { vec![true] });
    }
}

#[test]
fn crash_trace_silent_editor_must_not_receive_more_commands() {
    let scratch = Scratch::new("sync-stalled-editor");
    let mut app = synced(&scratch, false);
    let now = dawsu_audio::monotonic_now_ns();
    app.plugins.live_sync.active_source = dawsu_live_sync::TelemetrySource::Direct;
    app.ingest_live_sync_sample(now - 45_000_000_000, 247287., 0.);
    app.notify_outbound_seek(1200.);
    app.notify_outbound_play_toggle(true);
    drain(&mut app);
    assert!(app.plugins.live_sync.dispatched_outbound_uris_for_tests.is_empty());
    assert!(app.plugins.live_sync.pending_outbound_uri.is_none());
    assert!(app.plugins.live_sync.sent_play_toggles_for_tests.is_empty());
    app.ingest_live_sync_sample(now, 247287., 0.);
    drain(&mut app);
    assert!(app.plugins.live_sync.dispatched_outbound_uris_for_tests.is_empty());
    app.notify_outbound_seek(1400.);
    assert_eq!(app.plugins.live_sync.dispatched_outbound_uris_for_tests, [(1400., vec![])]);
}

#[test]
fn crash_trace_play_waits_for_late_ack_but_rejects_expired_or_cancelled_ack() {
    for case in ["late", "expired", "cancelled"] {
        let scratch = Scratch::new("sync-late-reply");
        let mut app = synced(&scratch, false);
        app.notify_outbound_seek(247000.);
        app.command("play");
        let start = dawsu_audio::monotonic_now_ns() - 686_000_000;
        app.plugins.live_sync.seek_landing.as_mut().unwrap().sent_ns = start;
        if case == "cancelled" {
            app.command("stop");
        }
        if case != "expired" {
            drain(&mut app);
        }
        let landed = start + if case == "expired" { 901_000_000 } else { 798_000_000 };
        app.ingest_live_sync_sample(landed, 247000., 0.);
        app.poll_pending_play(landed);
        assert_eq!(app.plugins.live_sync.sent_play_toggles_for_tests, if case == "late" { vec![true] } else { vec![] }, "{case}");
    }
}

#[test]
fn crash_trace_tosu_may_omit_unchanged_paused_ticks() {
    let scratch = Scratch::new("sync-tosu-silent");
    let mut app = synced(&scratch, false);
    app.plugins.live_sync.active_source = dawsu_live_sync::TelemetrySource::Tosu;
    app.ingest_live_sync_sample(dawsu_audio::monotonic_now_ns() - 5_000_000_000, 1000., 0.);
    app.notify_outbound_seek(1200.);
    assert_eq!(app.plugins.live_sync.dispatched_outbound_uris_for_tests, [(1200., vec![])]);
}

#[test]
fn crash_trace_transient_low_timestamp_before_slow_landing() {
    for cycle in [false, true] {
        let scratch = Scratch::new("sync-transient-low");
        let mut app = synced(&scratch, true);
        let (sent, target) = seek_while_playing(&mut app, cycle);
        for (elapsed, ms) in [(510, 15.), (798, target), (864, target)] {
            let at = sent + elapsed * 1_000_000;
            app.ingest_live_sync_sample(at, ms, 0.);
            app.poll_pending_play(at);
        }
        assert_eq!(app.plugins.live_sync.sent_play_toggles_for_tests, [true], "cycle={cycle}");
    }
}

#[test]
fn cycle_must_not_overtake_a_slow_wheel_seek_after_suppression_expires() {
    let scratch = Scratch::new("sync-cycle-overlap");
    let mut app = synced(&scratch, true);
    app.set_locators(1000., 1050., true);
    let (sent, _) = seek_while_playing(&mut app, false);
    let now = sent + 510_000_000;
    app.ingest_live_sync_sample(now, 1540., 0.);
    app.poll_pending_play(now);
    assert_eq!(app.prepare_cycle_seek(now), None);
    assert_eq!(app.plugins.live_sync.seek_landing.as_ref().unwrap().sent_ns, sent);
}

#[test]
fn ruler_preserves_the_old_request_until_the_editor_replies() {
    let scratch = Scratch::new("sync-ruler-overlap");
    let mut app = synced(&scratch, false);
    app.notify_outbound_seek(1200.);
    app.plugins.live_sync.last_outbound_uri_at = Some(Instant::now() - Duration::from_millis(686));
    app.seek_timeline(1600.);
    app.notify_outbound_seek(1600.);
    assert_eq!(app.plugins.live_sync.dispatched_outbound_uris_for_tests.len(), 1);
    let at = dawsu_audio::monotonic_now_ns();
    app.ingest_live_sync_sample(at, 1200., 0.);
    app.flush_pending_outbound_uri(at);
    assert_eq!(app.plugins.live_sync.dispatched_outbound_uris_for_tests, [(1200., vec![]), (1600., vec![])]);
}

#[test]
fn expired_or_stopped_seek_cannot_arm_a_later_scroll() {
    for expired in [true, false] {
        let scratch = Scratch::new("sync-stop-overlap");
        let mut app = synced(&scratch, true);
        let (sent, target) = seek_while_playing(&mut app, true);
        if expired {
            app.notify_outbound_seek(720.);
            app.plugins.live_sync.seek_landing.as_mut().unwrap().sent_ns -= 950_000_000;
            app.ingest_live_sync_sample(sent + 950_000_000, target + 40., 0.);
            app.poll_pending_play(sent + 950_000_000);
            app.flush_pending_outbound_uri(sent + 950_000_000);
        } else {
            for dt in [120, 186] {
                app.ingest_live_sync_sample(sent + dt * 1_000_000, target, 0.);
            }
            app.command("stop");
            app.notify_outbound_seek(720.);
        }
        assert_eq!(app.plugins.live_sync.dispatched_outbound_uris_for_tests, [(720., vec![])]);
        assert!(!app.playing_seek(), "expired={expired}");
        assert!(!app.transport_playing());
    }
}

#[test]
fn expired_reply_reports_failure_even_if_a_tick_arrives_before_poll() {
    let scratch = Scratch::new("sync-expired-ack");
    let mut app = synced(&scratch, false);
    app.notify_outbound_seek(1200.);
    app.command("play");
    app.plugins.live_sync.seek_landing.as_mut().unwrap().sent_ns -= 950_000_000;
    app.ingest_live_sync_sample(dawsu_audio::monotonic_now_ns(), 1200., 0.);
    drain(&mut app);
    assert!(app.plugins.live_sync.sent_play_toggles_for_tests.is_empty());
    assert!(app.plugins.live_sync.last_error.as_ref().is_some_and(|e| e.contains("did not confirm")));
}

#[test]
fn silent_navigation_is_discarded_before_recovery_and_resets_on_mode_change() {
    let scratch = Scratch::new("sync-quiet-navigation");
    let mut app = synced(&scratch, false);
    app.plugins.live_sync.active_source = dawsu_live_sync::TelemetrySource::Direct;
    let now = dawsu_audio::monotonic_now_ns();
    app.ingest_live_sync_sample(now - 2_000_000_000, 1000., 0.);
    app.seek(1250.);
    app.capture_pending_user_seek(now);
    assert!(app.plugins.live_sync.pending_outbound_uri.is_none());
    app.set_live_sync_direction(SyncDirection::EditsOnly);
    app.set_live_sync_direction(SyncDirection::Bidirectional);
    app.notify_outbound_seek(1500.);
    assert_eq!(app.plugins.live_sync.dispatched_outbound_uris_for_tests, [(1500., vec![])]);
}

#[test]
fn phase2_scroll_accumulates_from_requested_target_while_audio_moves() {
    let scratch = Scratch::new("phase2-wheel");
    let mut app = synced(&scratch, true);
    app.shell.preferences.live_sync_audio_routing = SyncAudioRouting::AllInDawsu;
    app.command("seekForward");
    let first = app.position_ms();
    app.advance_simulated_playback_for_tests(36.);
    app.command("seekForward");
    let expected = 1000. + 2. * (first - 1000.);
    assert_eq!(app.position_ms(), expected);
    app.advance_simulated_playback_for_tests(18.);
    assert_eq!(app.visual_position_ms(), expected);
    assert_eq!(app.plugins.live_sync.dispatched_outbound_uris_for_tests.len(), 1);
    assert!(app.is_playing());
}

#[test]
fn phase2_split_audio_waits_for_the_song_after_wheel() {
    let scratch = Scratch::new("phase2-split");
    let mut app = synced(&scratch, true);
    app.shell.preferences.live_sync_audio_routing = SyncAudioRouting::SongInOsu;
    app.command("seekForward");
    assert!(!app.is_playing(), "do not play future hits over stable's old song position");
    assert!(app.transport_playing());
}

#[test]
fn phase2_reversing_wheel_to_inflight_target_skips_redundant_jump() {
    let scratch = Scratch::new("phase2-wheel-return");
    let mut app = synced(&scratch, false);
    app.command("seekForward");
    let first = app.position_ms();
    app.command("seekForward");
    app.command("seekBack");
    assert_eq!(app.position_ms(), first);
    assert!(app.plugins.live_sync.pending_outbound_uri.is_none());
    assert_eq!(app.plugins.live_sync.dispatched_outbound_uris_for_tests, [(first, vec![])]);
    app.dispatch_outbound_uri(first, vec![4], true);
    assert_eq!(app.plugins.live_sync.pending_outbound_uri.as_ref().unwrap().combos, vec![4]);
}

#[test]
fn phase2_lost_paused_seek_recovers_fresh_clock_without_play() {
    let scratch = Scratch::new("phase2-expiry");
    let mut app = synced(&scratch, false);
    app.command("seekForward");
    let sent = app.plugins.live_sync.seek_landing.as_ref().unwrap().sent_ns;
    app.ingest_live_sync_sample(sent + 950_000_000, 1000., 0.);
    assert_eq!(app.visual_position_ms(), 1000.);
    assert!(app.plugins.live_sync.last_error.as_ref().is_some_and(|e| e.contains("did not confirm")));
    assert!(app.plugins.live_sync.sent_play_toggles_for_tests.is_empty());
}

#[test]
fn phase2_offline_bursts_preserve_last_intent() {
    // Reference path from 8.6.1: local seek and immediate notify on each notch.
    assert_eq!(burst_replay(false), 40);
    assert_eq!(burst_replay(true), 30);
}

fn burst_replay(optimized: bool) -> usize {
    let scratch = Scratch::new("phase2-bursts");
    let mut app = synced(&scratch, false);
    for i in 0..50 {
        let target = if i % 2 == 0 { 1500. } else { 1000. };
        app.notify_outbound_seek(target);
        app.ingest_live_sync_sample(dawsu_audio::monotonic_now_ns(), target, 0.);
        app.plugins.live_sync.last_outbound_uri_at = None;
    }
    assert_eq!(app.plugins.live_sync.dispatched_outbound_uris_for_tests.len(), 50);
    let step = |app: &mut Application, forward: bool| {
        if optimized {
            app.command(if forward { "seekForward" } else { "seekBack" });
        } else {
            let at = dawsu_foundation::SongTime::from_ms(app.position_ms());
            let c = &app.document().unwrap().composer;
            let ms = c.tempo.grid_step(at, if forward { 1 } else { -1 }, c.spacing).ms();
            app.seek(ms);
            app.notify_outbound_seek(ms);
        }
    };
    for i in 0..20 {
        step(&mut app, true);
        let first = app.position_ms();
        step(&mut app, true);
        if i % 2 == 0 {
            step(&mut app, false);
        }
        let last = app.position_ms();
        app.ingest_live_sync_sample(dawsu_audio::monotonic_now_ns(), first, 0.);
        app.plugins.live_sync.last_outbound_uri_at = None;
        if let Some(p) = app.plugins.live_sync.pending_outbound_uri.as_mut() {
            p.queued_at -= OUTBOUND_COALESCE_DELAY;
        }
        drain(&mut app);
        assert_eq!(app.plugins.live_sync.dispatched_outbound_uris_for_tests.last().unwrap().0, last);
        app.ingest_live_sync_sample(dawsu_audio::monotonic_now_ns(), last, 0.);
        app.plugins.live_sync.last_outbound_uri_at = None;
        app.set_playback_position(1000.);
    }
    app.plugins.live_sync.dispatched_outbound_uris_for_tests.len() - 50
}

mod seek_queue;

use super::*;
use crate::tests::{open_text as open_map, wait};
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

#[test]
fn reload_completion_keeps_only_the_latest_seek_until_stable_settles() {
    let scratch = Scratch::new("live-sync-reload-scroll");
    let (mut app, _) = open_map(&scratch, "Scroll.osu", COMBO_AND_DIVISOR_MAP);
    app.shell.preferences.live_sync_direction = SyncDirection::Bidirectional;
    app.set_live_sync_synced_for_tests(true, false);
    let (tx, rx) = std::sync::mpsc::channel();
    app.plugins.live_sync.outbound_job = Some(rx);
    app.plugins.live_sync.outbound_job_is_reload = true;
    app.notify_outbound_seek(1200.);
    tx.send(Ok(())).unwrap();
    app.poll_live_sync_outbound();
    let now = dawsu_audio::monotonic_now_ns();
    app.flush_pending_outbound_uri(now);
    app.notify_outbound_seek(1150.);
    assert!(app.plugins.live_sync.dispatched_outbound_uris_for_tests.is_empty());
    app.plugins.live_sync.reload_suppress_until_ns = Some(now + 500_000_000);
    app.flush_pending_outbound_uri(now + 400_000_000);
    assert_eq!(app.plugins.live_sync.dispatched_outbound_uris_for_tests, vec![(1150., vec![])]);
}

#[test]
fn paused_connection_aligns_once_without_play_or_seek_echo() {
    let scratch = Scratch::new("live-sync-paused-attach");
    let map = format!("{COMBO_AND_DIVISOR_MAP}\n100,100,215000,1,0,0:0:0:0:\n");
    let (mut app, _) = open_map(&scratch, "Paused.osu", &map);
    app.shell.preferences.live_sync_direction = SyncDirection::FollowOsu;
    app.set_live_sync_synced_for_tests(true, false);
    app.plugins.live_sync.clock_lock.reset();
    let now = dawsu_audio::monotonic_now_ns();
    app.ingest_live_sync_sample(now - 1, f64::NAN, 0.);
    app.ingest_live_sync_sample(now, 210_067., 0.);
    let aligned = app.playback.playhead_seek_revision;
    app.ingest_live_sync_sample(now + 100_000_000, 210_067., 0.);
    assert_eq!(app.playback.playhead_seek_revision, aligned);
    assert_eq!(app.position_ms(), 210_067.);
    assert!(!app.is_playing());
    app.plugins.live_sync.clock_lock.reset();
    app.shell.preferences.live_sync_direction = SyncDirection::Bidirectional;
    app.ingest_live_sync_sample(now + 250_000_000, 1_500., -27.);
    assert_eq!(app.position_ms(), 1_473.);
    assert_eq!(app.plugins.live_sync.last_observed_seek_rev, app.playback.playhead_seek_revision);
    assert!(app.plugins.live_sync.pending_outbound_uri.is_none());
    assert!(!app.is_playing());
}

#[test]
fn cycle_rearms_after_a_real_landing_before_the_next_short_loop() {
    let scratch = Scratch::new("live-sync-short-loop");
    let (mut app, _) = open_map(&scratch, "Loop.osu", COMBO_AND_DIVISOR_MAP);
    app.set_locators(1_000.0, 1_050.0, true);
    app.shell.preferences.live_sync_direction = SyncDirection::Bidirectional;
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
    app.shell.preferences.live_sync_direction = SyncDirection::Bidirectional;
    app.set_live_sync_synced_for_tests(true, true);
    assert_eq!(app.prepare_cycle_seek(40_000_000), Some(1_000.0));
    for ms in (48..=640).step_by(8) {
        app.ingest_live_sync_sample(ms * 1_000_000, 1_000.0 + ms as f64, 0.0);
        assert_eq!(app.prepare_cycle_seek(ms * 1_000_000), None);
    }
    assert_eq!(app.plugins.live_sync.clock_lock.transport(), TransportState::Playing);
    app.ingest_live_sync_sample(648_000_000, 1_000.0, 0.0);
    assert_eq!(app.prepare_cycle_seek(648_000_000), None);
    app.ingest_live_sync_sample(688_000_000, 1_040.0, 0.0);
    assert_eq!(app.prepare_cycle_seek(688_000_000), Some(1_000.0));
}

fn park_cycle_now(app: &mut Application) -> i64 {
    app.set_live_sync_synced_for_tests(true, false);
    let now = dawsu_audio::monotonic_now_ns();
    for ms in [0, 20, 40] {
        app.plugins.live_sync.clock_lock.ingest_sample(now - (40 - ms) * 1_000_000, 1000.0 + ms as f64);
    }
    assert_eq!(app.prepare_cycle_seek(now), Some(1000.0));
    now
}

#[test]
fn cycle_landing_still_accepts_pause_before_playing_is_reacquired() {
    let scratch = Scratch::new("live-sync-cycle-landing");
    let (mut app, _) = open_map(&scratch, "Loop.osu", COMBO_AND_DIVISOR_MAP);
    app.set_locators(1000.0, 1050.0, true);
    app.shell.preferences.live_sync_direction = SyncDirection::Bidirectional;
    app.shell.preferences.live_sync_control_osu_play = true;
    let now = park_cycle_now(&mut app);
    app.ingest_live_sync_sample(now + 8_000_000, 1000.0, 0.0);
    assert!(!app.plugins.live_sync.clock_lock.is_suppressed(now + 8_000_000));
    assert!(app.transport_playing(), "a pause after landing must still reach the playing leader");
    app.command("stop");
    assert!(!app.transport_playing());
    // If the editor kept moving, send the requested pause exactly once.
    // If it stopped on landing, Space would instead restart it (seek_queue).
    assert!(app.plugins.live_sync.sent_play_toggles_for_tests.is_empty());
    app.ingest_live_sync_sample(now + 16_000_000, 1008., 0.);
    app.poll_pending_play(now + 16_000_000);
    assert_eq!(app.plugins.live_sync.sent_play_toggles_for_tests, [false]);
    assert!(app.plugins.live_sync.clock_lock.is_suppressed(dawsu_audio::monotonic_now_ns()));
    assert!(!app.transport_playing());
}

#[test]
fn queued_cycle_pause_blocks_batched_leader_restart() {
    let scratch = Scratch::new("live-sync-wrap-batch");
    let (mut app, _) = open_map(&scratch, "Loop.osu", COMBO_AND_DIVISOR_MAP);
    app.set_locators(1000.0, 1050.0, true);
    app.shell.preferences.live_sync_direction = SyncDirection::Bidirectional;
    app.shell.preferences.live_sync_control_osu_play = true;
    app.playback.simulated_playing = Some(true);
    let now = park_cycle_now(&mut app);
    let (_tx, rx) = mpsc::channel();
    app.plugins.live_sync.outbound_job = Some(rx);
    app.command("stop");
    for ms in [0, 8, 16, 24] {
        app.ingest_live_sync_sample(now + (ms + 8) * 1_000_000, 1000.0 + ms as f64, 0.0);
    }
    assert_eq!(app.plugins.live_sync.clock_lock.transport(), TransportState::Playing);
    assert!(!app.is_playing(), "a queued pause must win over the landing ticks");
}

#[test]
fn rapid_pause_resume_and_double_stop_ignore_stale_leader_ticks() {
    let scratch = Scratch::new("live-sync-quick-toggle");
    let (mut app, _) = open_map(&scratch, "Play.osu", COMBO_AND_DIVISOR_MAP);
    app.shell.preferences.live_sync_direction = SyncDirection::Bidirectional;
    app.shell.preferences.live_sync_control_osu_play = true;
    app.shell.preferences.return_on_stop = false;
    app.playback.simulated_playing = Some(true);
    app.set_live_sync_synced_for_tests(true, true);
    app.seek(1250.0);
    app.command("play");
    assert!(!app.transport_playing() && !app.is_playing());
    app.command("play");
    assert!(app.transport_playing() && !app.is_playing());
    let now = dawsu_audio::monotonic_now_ns();
    app.ingest_live_sync_sample(now + 20_000_000, 1250., 0.);
    app.notify_outbound_play_toggle(true);
    for ms in [28, 36, 44] {
        app.ingest_live_sync_sample(now + ms * 1_000_000, 1250. + (ms - 20) as f64, 0.);
    }
    assert!(app.transport_playing() && app.is_playing());
    app.command("stop");
    app.command("stop");
    assert_eq!(app.position_ms(), 0.0);
    assert!(!app.transport_playing() && !app.is_playing());
}

#[test]
fn visual_only_locator_range_does_not_start_local_playback() {
    let scratch = Scratch::new("live-sync-visual-range");
    let (mut app, _) = open_map(&scratch, "Visual.osu", COMBO_AND_DIVISOR_MAP);
    app.shell.preferences.live_sync_direction = SyncDirection::Bidirectional;
    app.shell.preferences.live_sync_audio_routing = SyncAudioRouting::VisualOnly;
    app.shell.preferences.live_sync_control_osu_play = true;
    app.playback.simulated_playing = Some(false);
    app.set_live_sync_synced_for_tests(true, false);
    app.doc_session.document.as_mut().unwrap().composer.range = Some(dawsu_editor::tools::TimeRange {
        from: dawsu_foundation::SongTime::from_ms(1000.0),
        to: dawsu_foundation::SongTime::from_ms(1500.0),
        from_row: 0,
        to_row: 1,
    });
    let (_tx, rx) = mpsc::channel();
    app.plugins.live_sync.outbound_job = Some(rx);
    app.command("playLocatorRange");
    assert_eq!(app.plugins.live_sync.pending_play_toggle, Some(true));
    assert_eq!(app.playback.started_play_count, 0);
    assert_eq!(app.position_ms(), 1000.0);
}

#[test]
fn visual_only_idle_play_then_stop_uses_the_requested_leader_state() {
    let scratch = Scratch::new("live-sync-rapid-toggle");
    let (mut app, _) = open_map(&scratch, "Visual.osu", COMBO_AND_DIVISOR_MAP);
    app.shell.preferences.live_sync_direction = SyncDirection::Bidirectional;
    app.shell.preferences.live_sync_audio_routing = SyncAudioRouting::VisualOnly;
    app.shell.preferences.live_sync_control_osu_play = true;
    app.set_live_sync_synced_for_tests(true, false);
    app.command("play");
    assert!(app.transport_playing(), "Play should be effective before the next leader tick");
    app.command("stop");
    assert!(!app.transport_playing());
    assert_eq!(app.playback.started_play_count, 0);
}

#[test]
fn visual_only_play_and_stop_target_osu_without_starting_local_audio() {
    let scratch = Scratch::new("live-sync-visual-transport");
    let (mut app, _) = open_map(&scratch, "Visual.osu", COMBO_AND_DIVISOR_MAP);
    app.shell.preferences.live_sync_direction = SyncDirection::Bidirectional;
    app.shell.preferences.live_sync_audio_routing = SyncAudioRouting::VisualOnly;
    app.shell.preferences.live_sync_control_osu_play = true;
    app.playback.simulated_playing = Some(false);
    app.set_live_sync_synced_for_tests(true, true);
    let (_tx, rx) = mpsc::channel();
    app.plugins.live_sync.outbound_job = Some(rx);
    app.command("play");
    assert_eq!(app.plugins.live_sync.pending_play_toggle, Some(false), "Space pauses the playing leader");
    assert!(!app.is_playing());
    app.command("play");
    assert_eq!(app.plugins.live_sync.pending_play_toggle, Some(true), "a second press cancels the queued pause");
    app.command("stop");
    assert_eq!(app.plugins.live_sync.pending_play_toggle, Some(false));
    app.set_live_sync_synced_for_tests(true, false);
    app.plugins.live_sync.pending_play_toggle = None;
    app.play_pause_from(Some(1500.0));
    assert_eq!(app.plugins.live_sync.pending_play_toggle, Some(true), "toolbar Play must start the paused leader");
    assert_eq!(app.position_ms(), 1500.0);
    assert!(!app.is_playing());
    assert_eq!(app.playback.started_play_count, 0);
}

#[test]
fn cycle_wrap_play_and_stop_pause_the_still_playing_leader() {
    for cmd in ["play", "stop"] {
        let scratch = Scratch::new("live-sync-wrap-transport");
        let (mut app, _) = open_map(&scratch, "Loop.osu", COMBO_AND_DIVISOR_MAP);
        app.set_locators(1000.0, 1050.0, true);
        app.shell.preferences.live_sync_direction = SyncDirection::Bidirectional;
        app.shell.preferences.live_sync_control_osu_play = true;
        app.playback.simulated_playing = Some(true);
        let now = park_cycle_now(&mut app);
        assert!(app.plugins.live_sync.clock_lock.leader_playing(now));
        assert!(app.transport_playing());
        let (_tx, rx) = mpsc::channel();
        app.plugins.live_sync.outbound_job = Some(rx);
        app.command(cmd);
        assert_eq!(app.plugins.live_sync.pending_play_toggle, Some(false), "{cmd} must pause the leader during a wrap");
        assert!(!app.is_playing());
    }
}

#[test]
fn play_during_seek_queues_only_the_last_request_without_extending_suppression() {
    let scratch = Scratch::new("live-sync-play-during-seek");
    let (mut app, _) = open_map(&scratch, "Play.osu", COMBO_AND_DIVISOR_MAP);
    app.set_live_sync_synced_for_tests(true, false);
    app.shell.preferences.live_sync_direction = SyncDirection::Bidirectional;
    app.shell.preferences.live_sync_control_osu_play = true;
    let (tx, rx) = mpsc::channel();
    app.plugins.live_sync.outbound_job = Some(rx);
    app.notify_outbound_play_toggle(true);
    assert_eq!(app.plugins.live_sync.pending_play_toggle, Some(true));
    assert!(!app.plugins.live_sync.clock_lock.is_suppressed(dawsu_audio::monotonic_now_ns()));
    app.notify_outbound_play_toggle(false);
    assert_eq!(app.plugins.live_sync.pending_play_toggle, Some(false));
    tx.send(Ok(())).unwrap();
    app.poll_live_sync_outbound();
    assert!(app.plugins.live_sync.outbound_job.is_none());
    app.set_live_sync_direction(SyncDirection::EditsOnly);
    assert!(app.plugins.live_sync.pending_play_toggle.is_none(), "must not replay a queued command after changing modes");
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
    assert_eq!(app.plugins.live_sync.pending_beat_divisor, Some(8));
    app.save();
    wait(&mut app);
    assert!(app.error().is_none(), "{:?}", app.error());
    let saved = OsuFile::read(std::fs::read(&map).unwrap()).file;
    assert_eq!(saved.value("Editor", "BeatDivisor").as_deref(), Some("8"));

    // Toggling snap off or switching to Objects mode must NOT queue a BeatDivisor save.
    app.set_snap_options(false, 1, 8, SnapMode::Grid);
    assert_eq!(app.plugins.live_sync.pending_beat_divisor, None);
    app.set_snap_options(true, 1, 4, SnapMode::Objects);
    assert_eq!(app.plugins.live_sync.pending_beat_divisor, None);

    // Crash recovery must reproduce the saved BeatDivisor: 8 file cleanly AND a follow-up save
    // after turning Sync OFF must keep BeatDivisor: 8 without reverting to 1.
    app.set_live_sync_synced_for_tests(false, false);
    let clap = dawsu_foundation::SampleIdentity::Standard {
        set: dawsu_foundation::SampleSet::Normal,
        sound: dawsu_foundation::Sound::Hit(dawsu_foundation::Hitsound::Clap),
        index: dawsu_foundation::CustomIndex::new(0),
    };
    app.doc_session.document.as_mut().unwrap().composer.add(1_000.0, clap, 100, 1.0);
    app.save();
    wait(&mut app);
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
    app.doc_session.document.as_mut().unwrap().composer.add(1_250.0, whistle.clone(), 100, 1.0);
    let mut checkpoint = app.recovery.checkpoint.clone().expect("checkpoint after save");
    checkpoint.refresh(app.document().unwrap());
    let offer = checkpoint.write(&scratch.path("data")).expect("write recovery copy");

    let mut reopened_app = Application::headless_with_projects(scratch.path("data"));
    reopened_app.restore_recovery(&offer.id).expect("start crash recovery restore");
    wait(&mut reopened_app);
    assert!(reopened_app.error().is_none(), "recovery must reproduce BeatDivisor: 8 cleanly, got {:?}", reopened_app.error());
    let restored_doc = reopened_app.document().expect("restored document");
    assert_eq!(restored_doc.file.value("Editor", "BeatDivisor").as_deref(), Some("8"));
    assert!(
        restored_doc.composer.hitsounds().moments().iter().any(|m| (m.time().ms() - 1_250.0).abs() < 1.0 && m.has_hit(&whistle)),
        "unsaved Whistle edit must be restored cleanly after BeatDivisor save"
    );
}

#[test]
fn user_seek_before_poll_is_not_erased_or_bounced_by_inbound_drift() {
    let scratch = Scratch::new("live-sync-seek-before-poll");
    let (mut app, _) = open_map(&scratch, "Seek.osu", COMBO_AND_DIVISOR_MAP);
    app.shell.preferences.live_sync_direction = SyncDirection::Bidirectional;
    app.playback.simulated_playing = Some(true);
    app.set_live_sync_synced_for_tests(true, false);
    let now = dawsu_audio::monotonic_now_ns();
    for ms in [0, 8, 16, 24] {
        app.ingest_live_sync_sample(now - (124 - ms) * 1_000_000, 1_000.0 + ms as f64, 0.0);
    }
    assert_eq!(app.plugins.live_sync.clock_lock.transport(), TransportState::Playing);
    app.set_playback_position(1_124.0);
    app.plugins.live_sync.last_observed_seek_rev = app.playback.playhead_seek_revision;

    // User scrolls wheel / presses Home -> bumps playhead_seek_revision before poll_live_sync runs.
    app.seek(2_500.0);
    app.poll_live_sync();

    assert!((app.position_ms() - 2_500.0).abs() < 1.0, "inbound drift must not bounce user seek back, got {}", app.position_ms());
    assert_eq!(
        app.plugins.live_sync.pending_outbound_uri.as_ref().map(|p| p.ms),
        Some(2_500.0),
        "user seek must remain queued for outbound delivery instead of being erased by HardSeek"
    );
}

#[test]
fn ruler_drag_holds_off_stale_ticks_without_sending_intermediate_positions() {
    let scratch = Scratch::new("live-sync-ruler-drag");
    let (mut app, _) = open_map(&scratch, "Ruler.osu", COMBO_AND_DIVISOR_MAP);
    app.shell.preferences.live_sync_direction = SyncDirection::Bidirectional;
    app.set_live_sync_synced_for_tests(true, false);
    let rev = app.playback.playhead_seek_revision;
    app.seek_timeline(1500.);
    app.seek_timeline(2100.);
    let now = dawsu_audio::monotonic_now_ns();
    assert!(app.plugins.live_sync.clock_lock.is_suppressed(now));
    app.ingest_live_sync_sample(now + 2_000_000, 900., 0.);
    assert_eq!(app.position_ms(), 2100.);
    assert_eq!(app.playback.playhead_seek_revision, rev);
    assert!(app.plugins.live_sync.dispatched_outbound_uris_for_tests.is_empty());
    app.notify_outbound_seek(2100.);
    assert_eq!(app.plugins.live_sync.dispatched_outbound_uris_for_tests, [(2100., vec![])]);
}

#[test]
fn rapid_clicks_dispatch_first_immediately_and_coalesce_burst_to_latest_target() {
    let scratch = Scratch::new("live-sync-rapid-clicks");
    let (mut app, _) = open_map(&scratch, "Clicks.osu", COMBO_AND_DIVISOR_MAP);
    app.shell.preferences.live_sync_direction = SyncDirection::Bidirectional;
    app.set_live_sync_synced_for_tests(true, false);

    // First click dispatches immediately (0 ms delay) and arms seek landing suppression.
    app.seek_timeline(1_500.0);
    app.notify_outbound_seek(1_500.0);
    assert_eq!(app.plugins.live_sync.dispatched_outbound_uris_for_tests, vec![(1_500.0, Vec::new())]);
    assert!(app.plugins.live_sync.pending_outbound_uri.is_none());

    // Rapid follow-up clicks while the first seek is still unacknowledged coalesce to the latest target.
    app.seek_timeline(2_000.0);
    app.notify_outbound_seek(2_000.0);
    app.seek_timeline(2_500.0);
    app.notify_outbound_seek(2_500.0);
    assert_eq!(app.plugins.live_sync.dispatched_outbound_uris_for_tests.len(), 1, "burst must not spawn racing intermediate URIs");
    assert_eq!(app.plugins.live_sync.pending_outbound_uri.as_ref().map(|p| p.ms), Some(2_500.0));

    // Acknowledge the first click and mature the burst timer. Only the latest target follows.
    let now_ns = dawsu_audio::monotonic_now_ns();
    app.ingest_live_sync_sample(now_ns, 1500., 0.);
    app.plugins.live_sync.last_outbound_uri_at = Some(Instant::now() - Duration::from_millis(100));
    if let Some(pending) = app.plugins.live_sync.pending_outbound_uri.as_mut() {
        pending.queued_at = Instant::now() - Duration::from_millis(100);
    }
    app.flush_pending_outbound_uri(now_ns);
    assert_eq!(
        app.plugins.live_sync.dispatched_outbound_uris_for_tests,
        vec![(1_500.0, Vec::new()), (2_500.0, Vec::new())],
        "only the initial click and the latest burst target should be dispatched"
    );
    assert!(app.plugins.live_sync.pending_outbound_uri.is_none());
}

#[test]
fn rapid_seeks_during_suppression_keep_latest_target_and_ignore_stale_landing() {
    let scratch = Scratch::new("live-sync-rapid-seeks");
    let (mut app, _) = open_map(&scratch, "Rapid.osu", COMBO_AND_DIVISOR_MAP);
    app.shell.preferences.live_sync_direction = SyncDirection::Bidirectional;
    app.playback.simulated_playing = Some(true);
    app.set_live_sync_synced_for_tests(true, false);
    let now = dawsu_audio::monotonic_now_ns();
    for ms in [0, 8, 16, 24] {
        app.ingest_live_sync_sample(now - (24 - ms) * 1_000_000, 1_000.0 + ms as f64, 0.0);
    }
    app.set_playback_position(1_024.0);
    app.plugins.live_sync.last_observed_seek_rev = app.playback.playhead_seek_revision;

    // Simulate an in-flight outbound seek to 2000 ms (first click already spawned).
    let (_tx, rx) = mpsc::channel();
    app.plugins.live_sync.outbound_job = Some(rx);
    app.plugins.live_sync.clock_lock.await_outbound_seek(now, 2_000.0, 500_000_000, false);

    // User quickly clicks 2500 ms and then scrolls to 3000 ms while suppressed.
    app.seek_timeline(2_500.0);
    app.notify_outbound_seek(2_500.0);
    app.seek(3_000.0);
    app.flush_pending_outbound_uri(now + 5_000_000);

    assert_eq!(
        app.plugins.live_sync.pending_outbound_uri.as_ref().map(|p| p.ms),
        Some(3_000.0),
        "rapid seek during suppression must replace pending target with latest 3000 ms"
    );

    // Stale landing from the first click (2000 ms) must NOT lift suppression or bounce dawsu! back.
    app.ingest_live_sync_sample(now + 12_000_000, 2_000.0, 0.0);
    assert!(
        app.plugins.live_sync.clock_lock.is_suppressed(now + 12_000_000),
        "stale first-click landing must not lift suppression while newer seek is pending"
    );
    assert!(
        (app.position_ms() - 3_000.0).abs() < 1.0,
        "stale first-click landing must not bounce dawsu! from 3000 ms back to 2000 ms, got {}",
        app.position_ms()
    );
}

#[test]
fn queued_play_toggle_is_not_killed_by_inbound_pause_action() {
    let scratch = Scratch::new("live-sync-queued-play");
    let (mut app, _) = open_map(&scratch, "Play.osu", COMBO_AND_DIVISOR_MAP);
    app.shell.preferences.live_sync_direction = SyncDirection::Bidirectional;
    app.shell.preferences.live_sync_control_osu_play = true;
    app.playback.simulated_playing = Some(false);
    app.set_live_sync_synced_for_tests(true, false);
    let (_tx, rx) = mpsc::channel();
    app.plugins.live_sync.outbound_job = Some(rx);

    app.command("play");
    assert_eq!(app.plugins.live_sync.pending_play_toggle, Some(true));
    assert!(app.is_playing());

    app.apply_live_sync_action(dawsu_live_sync::SyncAction::PausePlayback { target_ms: 1_000.0 }, 0.0);
    assert!(app.is_playing(), "queued Play toggle must not be killed by stale inbound PausePlayback");
}

use super::*;

#[test]
fn header_uses_the_source_capability_chosen_at_startup() {
    let mut app = Application::headless();
    assert!(!app.live_sync_view().direct_reader_available);
    let prefs = Preferences { live_sync_enabled: false, ..Default::default() };
    app.plugins.live_sync = LiveSyncHandle::from_preferences(&prefs, true);
    assert_eq!(app.live_sync_view().direct_reader_available, cfg!(windows));
    app.plugins.live_sync.direct_signatures_missing = true;
    assert!(!app.live_sync_view().direct_reader_available);
}

#[test]
fn visual_follow_holds_the_local_drag_through_stale_ticks_and_resumes_on_landing() {
    let mut app = Application::headless();
    app.shell.preferences.live_sync_direction = SyncDirection::Bidirectional;
    app.shell.preferences.live_sync_audio_routing = SyncAudioRouting::VisualOnly;
    app.set_live_sync_synced_for_tests(true, true);
    let now = dawsu_audio::monotonic_now_ns();
    app.seek_timeline(2_500.);
    app.ingest_live_sync_sample(now + 8_000_000, 1_048., 0.);
    app.poll_visual_follow(now + 16_000_000, 0.);
    assert_eq!(app.position_ms(), 2_500., "a stale tick must not overwrite the drag");
    let release = now + 20_000_000;
    app.plugins.live_sync.clock_lock.await_outbound_seek(release, 2_500., 500_000_000, false);
    app.ingest_live_sync_sample(release + 8_000_000, 1_068., 0.);
    app.poll_visual_follow(release + 16_000_000, 0.);
    assert_eq!(app.position_ms(), 2_500., "keep the target until the seek lands");
    app.ingest_live_sync_sample(release + 24_000_000, 2_500., 0.);
    app.poll_visual_follow(release + 32_000_000, 0.);
    assert!((app.position_ms() - 2_508.).abs() < 1.);
    assert!(!app.is_playing());
}

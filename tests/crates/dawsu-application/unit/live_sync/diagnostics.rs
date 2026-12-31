use super::*;
use crate::Application;
use dawsu_live_sync::{Endpoint, TelemetrySource, TosuClientKind, TosuSnapshot};
use dawsu_test_support::Scratch;

#[test]
fn worker_result_tracks_original_dispatch_and_ignores_stale_motion() {
    let (tx, rx) = mpsc::sync_channel(32);
    let mut trace = Trace { tx: Some(tx), ..Trace::default() };
    trace.command("toggle play=true".into());
    let start = trace.observation.as_ref().unwrap().start_ns;
    let worker = trace.worker();
    trace.transport_observed(start - 1, 200., false, true);
    trace.transport_observed(start + 1, 201., false, true);
    trace.transport_observed(start + 2, 202., false, true);
    assert!(trace.observation.is_some());
    trace.transport_observed(start + 3, 203., false, true);
    assert!(trace.observation.is_none());
    trace.command("stop_requested".into());
    trace.record("leader_map_changed".into());
    trace.outbound_result(false, true);
    trace.command("seek target=400 selection_count=0".into());
    let start = trace.observation.as_ref().unwrap().start_ns;
    trace.transport_observed(start + 1, 400., false, false);
    {
        let _span = worker.enter();
        worker_event("child_exit_observed");
    }
    let lines: Vec<_> = rx.try_iter().map(|(_, _, s)| s).collect();
    for marker in [
        "observed state=advancing request=1",
        "outbound_result reload=false ok=true request=1 dispatch_session=0 session=1",
        "observed state=target_seen request=2",
        "worker stage=child_exit_observed session=0 request=1",
    ] {
        assert!(lines.iter().any(|line| line.contains(marker)), "{marker}: {lines:?}");
    }
}

#[test]
fn diagnostic_session_keeps_recording_after_map_mismatch_until_disconnect() {
    let scratch = Scratch::new("live-sync-trace");
    let mut app = Application::headless_with_projects(scratch.path("data"));
    let path = scratch.path("Private map.osu");
    std::fs::write(&path, "osu file format v14\n[Metadata]\nTitle:Private map\nVersion:Hard\n[HitObjects]\n64,64,1000,1,0,0:0:0:0:\n").unwrap();
    app.request_open(path);
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.jobs.busy {
        app.poll();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
    let (trace, worker) = Trace::start(scratch.path("logs")).unwrap();
    app.plugins.live_sync.trace = trace;
    app.shell.preferences.live_sync_enabled = true;
    app.shell.preferences.live_sync_auto_switch_diff = false;
    app.shell.preferences.live_sync_direction = dawsu_live_sync::SyncDirection::Bidirectional;
    let source = TelemetrySource::Direct;
    let snapshot = |path| LiveSyncEvent::V2Snapshot {
        snapshot: Box::new(TosuSnapshot {
            client: TosuClientKind::Stable,
            in_editor: true,
            title: Some("SecretTitle".into()),
            resolved_path: Some(path),
            live_time_ms: Some(1234.),
            ..TosuSnapshot::default()
        }),
        received_at: Instant::now(),
        source,
    };
    let open = app.doc_session.document.as_ref().unwrap().path.clone();
    app.apply_live_sync_events(vec![LiveSyncEvent::Connected { endpoint: Endpoint::V2, source }, snapshot(open.clone())]);
    assert_eq!(app.plugins.live_sync.status, LiveSyncStatus::Synced);
    app.trace_live_sync_frame();
    app.notify_outbound_seek(247000.);
    app.stop_transport();
    app.apply_live_sync_events(vec![snapshot(scratch.path("OtherSecret.osu"))]);
    assert!(matches!(app.plugins.live_sync.status, LiveSyncStatus::MapMismatch { .. }));
    app.apply_live_sync_events(vec![LiveSyncEvent::PreciseTick { current_time_ms: 247287., received_at: Instant::now(), source }]);
    app.apply_live_sync_events(vec![LiveSyncEvent::Disconnected { endpoint: Endpoint::V2, source }]);
    app.apply_live_sync_events(vec![snapshot(open)]);
    drop(app);
    worker.join().unwrap().unwrap();
    let log = std::fs::read_to_string(std::fs::read_dir(scratch.path("logs")).unwrap().next().unwrap().unwrap().path()).unwrap();
    let mut rest = log.as_str();
    for marker in [
        "connected",
        "status=synced",
        "heartbeat status=synced",
        "seek target=247000",
        "stop_requested",
        "status=mismatch",
        "tick ms=247287",
        "disconnected",
        "status=waiting",
        "status=synced",
    ] {
        rest = rest.split_once(marker).unwrap_or_else(|| panic!("missing {marker} in {log}")).1;
    }
    for private in ["Private map", "OtherSecret", "SecretTitle", ".osu", "dawsu-test-"] {
        assert!(!log.contains(private));
    }
}

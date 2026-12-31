use super::*;

fn test_source_with_direct_channel() -> (LiveSyncSource, mpsc::SyncSender<DirectEvent>) {
    let (tx, rx) = mpsc::sync_channel(16);
    // Port 1 is unused loopback so `tosu` will not interfere; `direct` worker is None.
    let src = LiveSyncSource { direct: None, direct_rx: Some(rx), tosu: LiveSyncClient::start_with_wake(1, None), direct_attached: false, port: 1 };
    (src, tx)
}

#[test]
fn direct_priority_handles_attach_detach_lazer_and_signatures_missing() {
    let (mut src, tx) = test_source_with_direct_channel();
    let now = Instant::now();

    tx.send(DirectEvent::LazerDetected).unwrap();
    match src.try_recv() {
        Some(LiveSyncEvent::V2Snapshot { snapshot, source: TelemetrySource::Direct, .. }) => {
            assert_eq!(snapshot.client, TosuClientKind::Lazer);
        }
        other => panic!("expected LazerDetected snapshot, got {other:?}"),
    }

    tx.send(DirectEvent::Detached).unwrap();
    assert!(matches!(src.try_recv(), Some(LiveSyncEvent::Disconnected { endpoint: Endpoint::V2, source: TelemetrySource::Direct })));

    tx.send(DirectEvent::Attached).unwrap();
    assert!(matches!(src.try_recv(), Some(LiveSyncEvent::Connected { endpoint: Endpoint::V2, source: TelemetrySource::Direct })));

    tx.send(DirectEvent::PreciseTick { current_time_ms: 1234.0, received_at: now }).unwrap();
    assert!(
        matches!(src.try_recv(), Some(LiveSyncEvent::PreciseTick { current_time_ms, source: TelemetrySource::Direct, .. }) if (current_time_ms - 1234.0).abs() < 1e-6)
    );

    tx.send(DirectEvent::LiveEditorDiff { diff: Box::default(), received_at: now }).unwrap();
    assert!(matches!(src.try_recv(), Some(LiveSyncEvent::LiveEditorDiff { source: TelemetrySource::Direct, .. })));

    tx.send(DirectEvent::SignaturesMissing).unwrap();
    assert!(matches!(src.try_recv(), Some(LiveSyncEvent::DirectSignaturesMissing)));
}

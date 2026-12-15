//! Unified telemetry source arbitrating priority between the built-in 120 Hz read-only
//! `osu!stable` reader (`TelemetrySource::Direct`) and the loopback `tosu` WebSocket fallback
//! (`TelemetrySource::Tosu`).
//!
//! Guarantees that `Direct` and `Tosu` never double-feed `ClockLock` or clobber each other's
//! connection/snapshot state.

use crate::editor_mem::LiveEditorDiff;
use crate::protocol::{TelemetrySource, TosuClientKind, TosuSnapshot};
use crate::stable_reader::{DirectEvent, DirectOsuReader};
use crate::ws_client::{Endpoint, LiveSyncClient, WakeCallback, WsEvent};
use std::sync::mpsc;
use std::time::Instant;

/// High-level events drained by `Application::poll_live_sync`.
#[derive(Debug, Clone)]
pub enum LiveSyncEvent {
    /// `osu!stable` was detected by the direct reader, but its signatures did not match
    /// (caller may fall back to auto-launching `tosu.exe`).
    DirectSignaturesMissing,
    Connected {
        endpoint: Endpoint,
        source: TelemetrySource,
    },
    Disconnected {
        endpoint: Endpoint,
        source: TelemetrySource,
    },
    V2Snapshot {
        snapshot: Box<TosuSnapshot>,
        received_at: Instant,
        source: TelemetrySource,
    },
    PreciseTick {
        current_time_ms: f64,
        received_at: Instant,
        source: TelemetrySource,
    },
    LiveEditorDiff {
        diff: Box<LiveEditorDiff>,
        received_at: Instant,
        source: TelemetrySource,
    },
}

/// Manages optional built-in direct reader + loopback `tosu` WebSocket fallback cleanly.
pub struct LiveSyncSource {
    direct: Option<DirectOsuReader>,
    direct_rx: Option<mpsc::Receiver<DirectEvent>>,
    tosu: LiveSyncClient,
    direct_attached: bool,
    active_source: TelemetrySource,
    port: u16,
}

impl LiveSyncSource {
    /// Starts telemetry workers. Pass `enable_direct = false` in isolated unit/smoke tests so a
    /// developer's running `osu!.exe` cannot contaminate deterministic tests.
    pub fn start(port: u16, wake: Option<WakeCallback>, enable_direct: bool) -> Self {
        let tosu = LiveSyncClient::start_with_wake(port, wake.clone());
        let (direct, direct_rx) = if enable_direct && cfg!(windows) {
            let (tx, rx) = mpsc::sync_channel(128);
            (Some(DirectOsuReader::start(tx, wake)), Some(rx))
        } else {
            (None, None)
        };
        Self { direct, direct_rx, tosu, direct_attached: false, active_source: if enable_direct && cfg!(windows) { TelemetrySource::Direct } else { TelemetrySource::Tosu }, port }
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn active_source(&self) -> TelemetrySource {
        self.active_source
    }

    pub fn is_direct_enabled(&self) -> bool {
        self.direct.is_some()
    }

    /// Requests the direct `osu!stable` reader to re-prime its Stage 2B live editor baseline
    /// silently (used right after a `Ctrl+L` reload from `dawsu!`).
    pub fn request_live_reprime(&self) {
        if let Some(direct) = &self.direct {
            direct.request_reprime();
        }
    }

    /// Non-blocking drain returning the next arbitrated telemetry event (`<0.1 ms`).
    pub fn try_recv(&mut self) -> Option<LiveSyncEvent> {
        if let Some(rx) = &self.direct_rx
            && let Ok(ev) = rx.try_recv()
        {
            match ev {
                DirectEvent::Attached => {
                    self.direct_attached = true;
                    self.active_source = TelemetrySource::Direct;
                    return Some(LiveSyncEvent::Connected { endpoint: Endpoint::V2, source: TelemetrySource::Direct });
                }
                DirectEvent::Detached => {
                    self.direct_attached = false;
                    return Some(LiveSyncEvent::Disconnected { endpoint: Endpoint::V2, source: TelemetrySource::Direct });
                }
                DirectEvent::SignaturesMissing => {
                    self.direct_attached = false;
                    self.active_source = TelemetrySource::Tosu;
                    return Some(LiveSyncEvent::DirectSignaturesMissing);
                }
                DirectEvent::LazerDetected => {
                    if !self.direct_attached {
                        let snap = TosuSnapshot { client: TosuClientKind::Lazer, ..TosuSnapshot::default() };
                        return Some(LiveSyncEvent::V2Snapshot {
                            snapshot: Box::new(snap),
                            received_at: Instant::now(),
                            source: TelemetrySource::Direct,
                        });
                    }
                }
                DirectEvent::Snapshot { snapshot, received_at } => {
                    self.direct_attached = true;
                    self.active_source = TelemetrySource::Direct;
                    return Some(LiveSyncEvent::V2Snapshot { snapshot, received_at, source: TelemetrySource::Direct });
                }
                DirectEvent::PreciseTick { current_time_ms, received_at } => {
                    self.direct_attached = true;
                    self.active_source = TelemetrySource::Direct;
                    return Some(LiveSyncEvent::PreciseTick { current_time_ms, received_at, source: TelemetrySource::Direct });
                }
                DirectEvent::LiveEditorDiff { diff, received_at } => {
                    self.direct_attached = true;
                    self.active_source = TelemetrySource::Direct;
                    return Some(LiveSyncEvent::LiveEditorDiff { diff, received_at, source: TelemetrySource::Direct });
                }
            }
        }

        // Drain loopback `tosu` events; suppress them whenever `Direct` is actively attached so
        // the two streams never double-feed `ClockLock` or clobber `latest_snapshot`.
        while let Some(ev) = self.tosu.try_recv() {
            if self.direct_attached {
                continue;
            }
            match ev {
                WsEvent::Connected { endpoint } => {
                    self.active_source = TelemetrySource::Tosu;
                    return Some(LiveSyncEvent::Connected { endpoint, source: TelemetrySource::Tosu });
                }
                WsEvent::Disconnected { endpoint } => {
                    return Some(LiveSyncEvent::Disconnected { endpoint, source: TelemetrySource::Tosu });
                }
                WsEvent::V2Snapshot { snapshot, received_at } => {
                    self.active_source = TelemetrySource::Tosu;
                    return Some(LiveSyncEvent::V2Snapshot { snapshot, received_at, source: TelemetrySource::Tosu });
                }
                WsEvent::PreciseTick { current_time_ms, received_at } => {
                    self.active_source = TelemetrySource::Tosu;
                    return Some(LiveSyncEvent::PreciseTick { current_time_ms, received_at, source: TelemetrySource::Tosu });
                }
                WsEvent::ExternalDelta { .. } => {}
            }
        }

        None
    }

    /// Non-blocking shutdown safe on the 60 Hz UI thread.
    pub fn shutdown_async(mut self) {
        if let Some(direct) = &self.direct {
            direct.request_stop();
        }
        self.tosu.request_stop();
        let _ = std::thread::Builder::new().name("dawsu-live-sync-stop".into()).spawn(move || drop(self));
    }
}

impl Drop for LiveSyncSource {
    fn drop(&mut self) {
        if let Some(mut direct) = self.direct.take() {
            direct.shutdown();
        }
        self.tosu.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_source_with_direct_channel() -> (LiveSyncSource, mpsc::SyncSender<DirectEvent>) {
        let (tx, rx) = mpsc::sync_channel(16);
        // Port 1 is unused loopback so `tosu` will not interfere; `direct` worker is None.
        let src = LiveSyncSource {
            direct: None,
            direct_rx: Some(rx),
            tosu: LiveSyncClient::start_with_wake(1, None),
            direct_attached: false,
            active_source: TelemetrySource::Direct,
            port: 1,
        };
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
        assert_eq!(src.active_source(), TelemetrySource::Direct);

        tx.send(DirectEvent::PreciseTick { current_time_ms: 1234.0, received_at: now }).unwrap();
        assert!(matches!(src.try_recv(), Some(LiveSyncEvent::PreciseTick { current_time_ms, source: TelemetrySource::Direct, .. }) if (current_time_ms - 1234.0).abs() < 1e-6));

        tx.send(DirectEvent::LiveEditorDiff { diff: Box::default(), received_at: now }).unwrap();
        assert!(matches!(src.try_recv(), Some(LiveSyncEvent::LiveEditorDiff { source: TelemetrySource::Direct, .. })));

        tx.send(DirectEvent::SignaturesMissing).unwrap();
        assert!(matches!(src.try_recv(), Some(LiveSyncEvent::DirectSignaturesMissing)));
        assert_eq!(src.active_source(), TelemetrySource::Tosu);
    }
}

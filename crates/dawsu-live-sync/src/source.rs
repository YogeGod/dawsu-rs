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
        Self { direct, direct_rx, tosu, direct_attached: false, port }
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// Non-blocking drain returning the next arbitrated telemetry event (`<0.1 ms`).
    pub fn try_recv(&mut self) -> Option<LiveSyncEvent> {
        if let Some(rx) = &self.direct_rx
            && let Ok(ev) = rx.try_recv()
        {
            match ev {
                DirectEvent::Attached => {
                    self.direct_attached = true;
                    return Some(LiveSyncEvent::Connected { endpoint: Endpoint::V2, source: TelemetrySource::Direct });
                }
                DirectEvent::Detached => {
                    self.direct_attached = false;
                    return Some(LiveSyncEvent::Disconnected { endpoint: Endpoint::V2, source: TelemetrySource::Direct });
                }
                DirectEvent::SignaturesMissing => {
                    self.direct_attached = false;
                    return Some(LiveSyncEvent::DirectSignaturesMissing);
                }
                DirectEvent::LazerDetected => {
                    if !self.direct_attached {
                        let snap = TosuSnapshot { client: TosuClientKind::Lazer, ..TosuSnapshot::default() };
                        return Some(LiveSyncEvent::V2Snapshot { snapshot: Box::new(snap), received_at: Instant::now(), source: TelemetrySource::Direct });
                    }
                }
                DirectEvent::Snapshot { snapshot, received_at } => {
                    self.direct_attached = true;
                    return Some(LiveSyncEvent::V2Snapshot { snapshot, received_at, source: TelemetrySource::Direct });
                }
                DirectEvent::PreciseTick { current_time_ms, received_at } => {
                    self.direct_attached = true;
                    return Some(LiveSyncEvent::PreciseTick { current_time_ms, received_at, source: TelemetrySource::Direct });
                }
                DirectEvent::LiveEditorDiff { diff, received_at } => {
                    self.direct_attached = true;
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
                    return Some(LiveSyncEvent::Connected { endpoint, source: TelemetrySource::Tosu });
                }
                WsEvent::Disconnected { endpoint } => {
                    return Some(LiveSyncEvent::Disconnected { endpoint, source: TelemetrySource::Tosu });
                }
                WsEvent::V2Snapshot { snapshot, received_at } => {
                    return Some(LiveSyncEvent::V2Snapshot { snapshot, received_at, source: TelemetrySource::Tosu });
                }
                WsEvent::PreciseTick { current_time_ms, received_at } => {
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
#[path = "../../../tests/crates/dawsu-live-sync/unit/source.rs"]
mod tests;

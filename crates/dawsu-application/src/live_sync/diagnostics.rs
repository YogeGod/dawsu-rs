//! Opt-in test builds only. Observe events before map matching, including disconnects.
//! No names, paths, input keys, raw errors or map contents enter the log.
use super::{LiveSyncEvent, LiveSyncStatus};
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::mpsc::{self, SyncSender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

// Only outbound workers and their short-lived focus watchers install this scope.
// A late child exit keeps its original ID, even after another map opens.
#[derive(Clone, Default)]
pub(crate) struct Worker {
    tx: Option<SyncSender<(Instant, u64, String)>>,
    id: u64,
    session: u64,
}

thread_local! {
    static ACTIVE: std::cell::RefCell<Worker> = std::cell::RefCell::default();
}

pub(crate) struct Span(Worker);

impl Drop for Span {
    fn drop(&mut self) {
        ACTIVE.replace(std::mem::take(&mut self.0));
    }
}

impl Worker {
    pub(crate) fn enter(self) -> Span {
        Span(ACTIVE.replace(self))
    }
}

#[cfg(windows)]
pub(crate) fn current_worker() -> Worker {
    ACTIVE.with_borrow(Clone::clone)
}

pub(crate) fn worker_event(stage: &'static str) {
    ACTIVE.with_borrow(|worker| {
        if let Some(tx) = &worker.tx {
            let at = Instant::now();
            let msg = format!("worker stage={stage} session={} request={} at_ns={}", worker.session, worker.id, dawsu_audio::dll::monotonic_rel_ns(at));
            let _ = tx.try_send((at, 0, msg));
        }
    });
}

struct Observation {
    start_ns: i64,
    intent: Option<bool>,
    target_ms: Option<f64>,
    last_ms: Option<f64>,
    advancing: u8,
}

#[derive(Default)]
pub(crate) struct Trace {
    tx: Option<SyncSender<(Instant, u64, String)>>,
    dropped: u64,
    last_tick: Option<Instant>,
    last_report: Option<Instant>,
    detailed_until: Option<Instant>,
    session: u64,
    request: u64,
    pending_result: Option<(u64, u64)>,
    observation: Option<Observation>,
    source: Option<dawsu_live_sync::TelemetrySource>,
}

impl Trace {
    pub(super) fn for_test_profile() -> Self {
        let Some(profile) = crate::data_folder_override().filter(|p| p.ends_with("dawsu-rs-test/profile")) else {
            return Self::default();
        };
        Self::start(profile.with_file_name("diagnostics")).map(|(trace, _)| trace).unwrap_or_default()
    }

    fn start(dir: PathBuf) -> io::Result<(Self, JoinHandle<io::Result<()>>)> {
        let (tx, rx) = mpsc::sync_channel::<(Instant, u64, String)>(1024);
        let start = Instant::now();
        let epoch = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
        let worker = std::thread::Builder::new().name("live-sync-log".into()).spawn(move || {
            std::fs::create_dir_all(&dir)?;
            let path = dir.join(format!("live-sync-{epoch}-{}.log", std::process::id()));
            let mut file = std::fs::File::create_new(path)?;
            writeln!(file, "live-sync diagnostics v2 start_unix_ms={epoch} elapsed_ms event")?;
            // One direct write per event so a crash does not lose a buffered tail.
            let mut bytes = 0;
            for (at, lost, msg) in rx {
                let elapsed = at.duration_since(start).as_millis();
                if lost != 0 {
                    writeln!(file, "{elapsed} dropped={lost}")?;
                }
                let line = format!("{elapsed} {msg}\n");
                file.write_all(line.as_bytes())?;
                bytes += line.len();
                if bytes >= 64 * 1024 * 1024 {
                    writeln!(file, "{elapsed} session_size_limit")?;
                    break;
                }
            }
            Ok(())
        })?;
        Ok((Self { tx: Some(tx), ..Self::default() }, worker))
    }

    pub(crate) fn record(&mut self, msg: String) {
        if msg.starts_with("document_change ") || msg == "leader_map_changed" || msg.starts_with("sync_enabled=") {
            self.new_session();
        }
        if let Some(tx) = &self.tx {
            let at = Instant::now();
            let msg = format!("{msg} session={} at_ns={}", self.session, dawsu_audio::dll::monotonic_rel_ns(at));
            match tx.try_send((at, self.dropped, msg)) {
                Ok(()) => self.dropped = 0,
                Err(mpsc::TrySendError::Full(_)) => self.dropped += 1,
                Err(mpsc::TrySendError::Disconnected(_)) => self.tx = None,
            }
        }
    }

    pub(crate) fn command(&mut self, msg: String) {
        self.detailed_until = Some(Instant::now() + Duration::from_secs(2));
        // Stop is an intent, not another dispatched worker.
        if msg == "stop_requested" {
            self.observation = None;
            self.record(msg);
            return;
        }
        if self.observation.is_some() {
            self.record(format!("observed state=superseded request={}", self.request));
        }
        self.request += 1;
        self.pending_result = Some((self.session, self.request));
        self.observation = Some(Observation {
            start_ns: dawsu_audio::monotonic_now_ns(),
            intent: msg.strip_prefix("toggle play=").and_then(|v| v.parse().ok()),
            target_ms: msg.split_once("target=").and_then(|(_, v)| v.split_whitespace().next()?.parse().ok()),
            last_ms: None,
            advancing: 0,
        });
        self.record(format!("{msg} request={}", self.request));
    }

    fn new_session(&mut self) {
        self.session += 1;
        self.observation = None;
    }

    pub(crate) fn worker(&self) -> Worker {
        Worker { tx: self.tx.clone(), id: self.request, session: self.session }
    }

    pub(crate) fn outbound_result(&mut self, reload: bool, ok: bool) {
        let request = if reload { None } else { self.pending_result.take() };
        let tag = request.map(|(session, id)| format!(" request={id} dispatch_session={session}")).unwrap_or_default();
        self.record(format!("outbound_result reload={reload} ok={ok}{tag}"));
    }

    // Only matched transport samples reach this point. Label observed motion,
    // never claim the command caused it or that a rendered frame was presented.
    pub(crate) fn transport_observed(&mut self, at_ns: i64, ms: f64, paused: bool, playing: bool) {
        let Some(o) = &mut self.observation else { return };
        if !ms.is_finite() || at_ns <= o.start_ns {
            return;
        }
        let elapsed = at_ns.saturating_sub(o.start_ns);
        let movement = o.last_ms.replace(ms).is_some_and(|last| ms > last);
        o.advancing = if movement { o.advancing.saturating_add(1) } else { 0 };
        let state = match o.intent {
            _ if elapsed > 2_000_000_000 => "expired",
            Some(false) if paused => "stationary",
            Some(true) if playing && o.advancing >= 2 => "advancing",
            None if o.target_ms.is_some_and(|target| (ms - target).abs() <= 2.) => "target_seen",
            _ => return,
        };
        self.observation = None;
        self.record(format!("observed state={state} request={} source_ns={at_ns} elapsed_us={}", self.request, elapsed / 1000));
    }

    fn status(status: &LiveSyncStatus) -> &'static str {
        match status {
            LiveSyncStatus::Off => "off",
            LiveSyncStatus::WaitingForTosu => "waiting",
            LiveSyncStatus::NotInEditor => "outside_editor",
            LiveSyncStatus::LazerUnsupported => "lazer",
            LiveSyncStatus::MapMismatch { .. } => "mismatch",
            LiveSyncStatus::Synced => "synced",
        }
    }

    pub(super) fn transition(&mut self, status: &LiveSyncStatus) {
        self.new_session();
        self.last_tick = None;
        self.record(format!("status={}", Self::status(status)));
    }

    pub(super) fn observe(&mut self, event: &LiveSyncEvent) {
        if let LiveSyncEvent::V2Snapshot { source, .. } | LiveSyncEvent::PreciseTick { source, .. } | LiveSyncEvent::Connected { source, .. } = event
            && self.source.replace(*source).is_some_and(|old| old != *source)
        {
            self.new_session();
        }
        match event {
            LiveSyncEvent::Connected { endpoint, source } => self.record(format!("connected {source:?} {endpoint:?}")),
            LiveSyncEvent::Disconnected { endpoint, source } => self.record(format!("disconnected {source:?} {endpoint:?}")),
            LiveSyncEvent::DirectSignaturesMissing => self.record("direct_unavailable".into()),
            LiveSyncEvent::V2Snapshot { snapshot, source, received_at } => {
                self.record(format!(
                    "snapshot {source:?} editor={} ms={:?} lag_ms={} source_ns={}",
                    snapshot.in_editor,
                    snapshot.live_time_ms,
                    received_at.elapsed().as_millis(),
                    dawsu_audio::dll::monotonic_rel_ns(*received_at)
                ));
            }
            LiveSyncEvent::PreciseTick { current_time_ms, received_at, source } => {
                if self.detailed_until.is_some_and(|until| *received_at <= until)
                    || self.last_tick.is_none_or(|t| received_at.duration_since(t) >= Duration::from_millis(100))
                {
                    self.last_tick = Some(*received_at);
                    self.record(format!(
                        "tick ms={current_time_ms} {source:?} lag_ms={} source_ns={}",
                        received_at.elapsed().as_millis(),
                        dawsu_audio::dll::monotonic_rel_ns(*received_at)
                    ));
                }
            }
            LiveSyncEvent::LiveEditorDiff { .. } => {}
        }
    }
}

impl crate::Application {
    pub(super) fn trace_live_sync_frame(&mut self) {
        let trace = &mut self.plugins.live_sync.trace;
        if trace.observation.as_ref().is_some_and(|o| dawsu_audio::monotonic_now_ns().saturating_sub(o.start_ns) > 2_000_000_000) {
            trace.observation = None;
            trace.record(format!("observed state=expired request={}", trace.request));
        }
        if trace.tx.is_none() || trace.last_report.is_some_and(|t| t.elapsed() < Duration::from_secs(1)) {
            return;
        }
        let sync = &self.plugins.live_sync;
        let prefs = &self.shell.preferences;
        let line = format!(
            "heartbeat status={} source={:?} direction={:?} routing={:?} control={} local_ms={:.1} playing={} clock={:?} pending={} busy={}",
            Trace::status(&sync.status),
            sync.active_source,
            prefs.live_sync_direction,
            prefs.live_sync_audio_routing,
            prefs.live_sync_control_osu_play,
            self.position_ms(),
            self.is_playing(),
            sync.clock_lock.transport(),
            sync.pending_outbound_uri.is_some(),
            sync.outbound_job.is_some()
        );
        self.plugins.live_sync.trace.last_report = Some(Instant::now());
        self.plugins.live_sync.trace.record(line);
    }
}

#[cfg(test)]
#[path = "../../../../tests/crates/dawsu-application/unit/live_sync/diagnostics.rs"]
mod tests;

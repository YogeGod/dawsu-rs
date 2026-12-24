//! Protocol v4 isolated VST3 sidecar host controller (`dawsu_vst3_host`).
//!
//! Mirrors `native/vst3-host/host.cpp` (Magic `"DVH4"`, Protocol 4).

use serde::{Deserialize, Serialize};
use std::fmt;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::AtomicU32;
use std::sync::mpsc;
use std::time::Duration;

/// Shared-memory magic `"DVH4"` (little-endian).
pub const PROTOCOL_MAGIC: u32 = 0x3448_5644;
/// Sidecar protocol version 4 (atomic SHM header, hybrid wait, Fx inputs, ProcessContext, DPI, bypass).
pub const PROTOCOL_VERSION: u32 = 4;
/// Maximum MIDI events per shared-memory audio block.
pub const MAX_EVENTS: usize = 1024;
/// Maximum stereo frames per shared-memory audio block.
pub const MAX_FRAMES: usize = 4096;

/// `ShmBlock::flags`: `in_left`/`in_right` carry stereo audio input (for Fx).
pub const SHM_FLAG_HAS_AUDIO_IN: u32 = 1 << 0;
/// `ShmBlock::flags`: host requests plug-in bypass (preferring `ParameterInfo::kIsBypass`).
pub const SHM_FLAG_BYPASSED: u32 = 1 << 1;
/// `ShmBlock::status` of a block that was not rendered because the plug-in is restarting itself.
pub const STATUS_RESTARTING: u32 = 2;

/// `ShmProcessContext::state_flags` (matches Steinberg `Vst::ProcessContext::StatesAndFlags`).
pub const CTX_FLAG_PLAYING: u32 = 1 << 1;
pub const CTX_FLAG_CYCLE_ACTIVE: u32 = 1 << 2;
pub const CTX_FLAG_PROJECT_TIME_MUSIC_VALID: u32 = 1 << 9;
pub const CTX_FLAG_BAR_POSITION_VALID: u32 = 1 << 11;
pub const CTX_FLAG_CYCLE_VALID: u32 = 1 << 12;
pub const CTX_FLAG_TEMPO_VALID: u32 = 1 << 10;
pub const CTX_FLAG_TIME_SIG_VALID: u32 = 1 << 13;

/// `ShmBlock::restart_flags` (matches Steinberg `Vst::RestartFlags`).
pub const RESTART_RELOAD_COMPONENT: u32 = 1 << 0;
pub const RESTART_IO_CHANGED: u32 = 1 << 1;
pub const RESTART_PARAM_VALUES_CHANGED: u32 = 1 << 2;
pub const RESTART_LATENCY_CHANGED: u32 = 1 << 3;
pub const RESTART_PARAM_TITLES_CHANGED: u32 = 1 << 4;
pub const RESTART_MIDI_CC_CHANGED: u32 = 1 << 5;

/// Single MIDI-style event inside the shared-memory audio block.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ShmEvent {
    pub offset: i32,
    pub status: u8,
    pub data1: u8,
    pub data2: u8,
    pub pad: u8,
}

/// Transport & musical timing context mirrored per block into `native/vst3-host/host.cpp`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShmProcessContext {
    pub state_flags: u32,
    pub time_sig_num: i32,
    pub time_sig_den: i32,
    pub _pad: u32,
    pub sample_rate: f64,
    pub tempo: f64,
    pub project_time_samples: i64,
    pub project_time_music: f64,
    pub bar_position_music: f64,
    pub cycle_start_music: f64,
    pub cycle_end_music: f64,
}

impl Default for ShmProcessContext {
    fn default() -> Self {
        Self {
            state_flags: CTX_FLAG_TEMPO_VALID | CTX_FLAG_TIME_SIG_VALID,
            time_sig_num: 4,
            time_sig_den: 4,
            _pad: 0,
            sample_rate: 44_100.0,
            tempo: 120.0,
            project_time_samples: 0,
            project_time_music: 0.0,
            bar_position_music: 0.0,
            cycle_start_music: 0.0,
            cycle_end_music: 0.0,
        }
    }
}

/// Shared-memory audio exchange layout (must match `Shm` in `native/vst3-host/host.cpp`).
#[repr(C)]
pub struct ShmBlock {
    pub magic: u32,
    pub version: u32,
    pub frames: i32,
    pub event_count: i32,
    pub request_seq: AtomicU32,
    pub done_seq: AtomicU32,
    /// `0` when rendered, `1` or [`STATUS_RESTARTING`] when not rendered (silence).
    pub status: AtomicU32,
    /// Bitset of `SHM_FLAG_*`.
    pub flags: AtomicU32,
    /// Plug-in latency in samples reported by `IAudioProcessor::getLatencySamples`.
    pub latency_samples: AtomicU32,
    /// Plug-in tail length in samples reported by `IAudioProcessor::getTailSamples`.
    pub tail_samples: AtomicU32,
    /// Accumulated `RestartFlags` OR-ed by `IComponentHandler::restartComponent`.
    pub restart_flags: AtomicU32,
    pub _reserved: u32,
    pub context: ShmProcessContext,
    pub events: [ShmEvent; MAX_EVENTS],
    pub in_left: [f32; MAX_FRAMES],
    pub in_right: [f32; MAX_FRAMES],
    pub left: [f32; MAX_FRAMES],
    pub right: [f32; MAX_FRAMES],
}

/// Launch parameters for `dawsu_vst3_host --host ...`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Vst3HostConfig {
    pub host_executable: PathBuf,
    pub shm_name: String,
    pub parent_pid: u32,
    pub plugin_path: PathBuf,
    pub plugin_uid: Option<String>,
    pub offline: bool,
    /// Target audio sample rate in Hz (`0` defaults to `44_100`).
    #[serde(default = "default_sample_rate_hz")]
    pub sample_rate_hz: u32,
}

fn default_sample_rate_hz() -> u32 {
    44_100
}

impl Vst3HostConfig {
    /// Effective sample rate in Hz (falls back to `44_100` when unset or zero).
    pub fn effective_sample_rate_hz(&self) -> u32 {
        if self.sample_rate_hz > 0 { self.sample_rate_hz } else { 44_100 }
    }

    /// Builds the CLI argument list passed to `dawsu_vst3_host`.
    pub fn args(&self) -> Vec<String> {
        let mut args = vec!["--host".to_string(), self.shm_name.clone(), self.parent_pid.to_string(), self.plugin_path.to_string_lossy().into_owned()];
        if let Some(uid) = &self.plugin_uid
            && !uid.is_empty()
        {
            args.push(uid.clone());
        }
        if self.offline {
            args.push("--offline".to_string());
        }
        let sr = self.effective_sample_rate_hz();
        args.push("--sample-rate".to_string());
        args.push(sr.to_string());
        args
    }
}

/// A timed MIDI message for offline `RENDER` commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MidiEvent {
    pub frame: u64,
    pub status: u8,
    pub data1: u8,
    pub data2: u8,
}

/// Parameters for an offline `RENDER` command.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RenderRequest {
    pub out_path: PathBuf,
    pub max_frames: u64,
    pub quiet_frames: u64,
    pub threshold: f64,
    pub events: Vec<MidiEvent>,
}

/// Result returned by a successful offline `RENDER` command.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RenderResult {
    pub frames: u64,
    pub truncated: bool,
    pub peak: f32,
}

/// Control commands sent over stdin to the VST3 sidecar host.
#[derive(Debug, Clone, PartialEq)]
pub enum HostCommand {
    Show,
    Hide,
    SetOwner(u64),
    SetTopmost(bool),
    Lower,
    GetState,
    SetState(String),
    SetBypass(bool),
    NoteNames,
    Render(RenderRequest),
    Quit,
}

impl HostCommand {
    /// Formats a tagged protocol line (`"<id>\t<command>"`, without trailing newline).
    pub fn format_tagged(&self, id: u64) -> String {
        match self {
            Self::Show => format!("{id}\tSHOW"),
            Self::Hide => format!("{id}\tHIDE"),
            Self::SetOwner(hwnd) => format!("{id}\tOWNER\t{hwnd}"),
            Self::SetTopmost(on) => format!("{id}\tTOPMOST\t{}", u8::from(*on)),
            Self::Lower => format!("{id}\tLOWER"),
            Self::GetState => format!("{id}\tGETSTATE"),
            Self::SetState(b64) => format!("{id}\tSETSTATE\t{}", sanitize_field(b64)),
            Self::SetBypass(on) => format!("{id}\tSET_BYPASS\t{}", u8::from(*on)),
            Self::NoteNames => format!("{id}\tNOTENAMES"),
            Self::Render(req) => {
                let events: Vec<String> = req.events.iter().map(|e| format!("{}:{}:{}:{}", e.frame, e.status, e.data1, e.data2)).collect();
                format!(
                    "{id}\tRENDER\t{}\t{}\t{}\t{}\t{}",
                    sanitize_field(&req.out_path.to_string_lossy()),
                    req.max_frames,
                    req.quiet_frames,
                    req.threshold,
                    events.join(";")
                )
            }
            Self::Quit => format!("{id}\tQUIT"),
        }
    }
}

fn sanitize_field(value: &str) -> String {
    value
        .chars()
        .map(|c| match c {
            '\t' | '\n' | '\r' => ' ',
            other => other,
        })
        .collect()
}

/// Parsed reply from the VST3 sidecar host.
#[derive(Debug, Clone, PartialEq)]
pub enum HostReply {
    Ok,
    State(String),
    NoteNames(Vec<(u8, String)>),
    Rendered(RenderResult),
    Error(String),
}

/// Errors from spawning, talking to, or monitoring the sidecar host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostError {
    SpawnFailed(String),
    Io(String),
    ProtocolMismatch { expected: u32, actual: u32 },
    PluginError(String),
    Crashed(String),
    InvalidReply(String),
    Closed,
}

impl fmt::Display for HostError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SpawnFailed(msg) => write!(f, "failed to start VST3 host: {msg}"),
            Self::Io(msg) => write!(f, "VST3 host I/O error: {msg}"),
            Self::ProtocolMismatch { expected, actual } => {
                write!(f, "VST3 host protocol mismatch: expected {expected}, got {actual}")
            }
            Self::PluginError(msg) => write!(f, "VST3 plug-in error: {msg}"),
            Self::Crashed(msg) => write!(f, "VST3 host crashed: {msg}"),
            Self::InvalidReply(msg) => write!(f, "invalid reply from VST3 host: {msg}"),
            Self::Closed => write!(f, "VST3 host session is already closed"),
        }
    }
}

impl std::error::Error for HostError {}

/// Line-oriented transport abstraction so `HostSession` can be unit-tested without a real `.exe`.
pub trait HostTransport {
    fn write_line(&mut self, line: &str) -> Result<(), HostError>;
    /// Reads the next line (without trailing `\r`/`\n`), or `Ok(None)` on EOF.
    fn read_line(&mut self) -> Result<Option<String>, HostError>;
    /// Reads the next line enforcing `timeout`, killing the child process on hang.
    fn read_line_timeout(&mut self, _timeout: Duration) -> Result<Option<String>, HostError> {
        self.read_line()
    }
    fn default_timeout(&self) -> Duration {
        Duration::from_secs(15)
    }
    fn render_timeout(&self) -> Duration {
        Duration::from_secs(120)
    }
    fn is_alive(&mut self) -> bool;
    fn kill(&mut self);
}

const DEFAULT_CONTROL_TIMEOUT: Duration = Duration::from_secs(15);
const DEFAULT_RENDER_TIMEOUT: Duration = Duration::from_secs(120);

/// Real child-process transport backed by `dawsu_vst3_host`'s stdin/stdout pipes and a
/// reader thread enabling bounded `recv_timeout` + kill-on-timeout recovery.
pub struct ProcessTransport {
    child: Child,
    stdin: ChildStdin,
    line_rx: mpsc::Receiver<Result<Option<String>, String>>,
    read_timeout: Duration,
    render_timeout: Duration,
}

impl ProcessTransport {
    pub fn spawn(config: &Vst3HostConfig) -> Result<Self, HostError> {
        // A project file names a plug-in without its folder. Such a name must not start whatever
        // has that name in the current folder.
        if !config.plugin_path.is_absolute() {
            return Err(HostError::SpawnFailed(format!("{} was not found on this computer", config.plugin_path.display())));
        }
        let mut cmd = Command::new(&config.host_executable);
        cmd.args(config.args()).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        Self::from_command(cmd)
    }

    fn from_command(mut cmd: Command) -> Result<Self, HostError> {
        let mut child = cmd.spawn().map_err(|err| HostError::SpawnFailed(err.to_string()))?;

        let stdin = child.stdin.take().ok_or_else(|| HostError::SpawnFailed("child stdin pipe unavailable".to_string()))?;
        let stdout = child.stdout.take().ok_or_else(|| HostError::SpawnFailed("child stdout pipe unavailable".to_string()))?;

        let (line_tx, line_rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let mut buf = String::new();
                match reader.read_line(&mut buf) {
                    Ok(0) => {
                        let _ = line_tx.send(Ok(None));
                        break;
                    }
                    Ok(_) => {
                        let line = buf.trim_end_matches(['\r', '\n']).to_string();
                        if line_tx.send(Ok(Some(line))).is_err() {
                            break;
                        }
                    }
                    Err(err) => {
                        let _ = line_tx.send(Err(err.to_string()));
                        break;
                    }
                }
            }
        });

        Ok(Self { child, stdin, line_rx, read_timeout: DEFAULT_CONTROL_TIMEOUT, render_timeout: DEFAULT_RENDER_TIMEOUT })
    }

    /// Overrides the timeout applied to interactive control reads (and `read_line`).
    pub fn with_read_timeout(mut self, timeout: Duration) -> Self {
        self.read_timeout = timeout;
        self
    }
}

impl HostTransport for ProcessTransport {
    fn write_line(&mut self, line: &str) -> Result<(), HostError> {
        self.stdin
            .write_all(line.as_bytes())
            .and_then(|()| self.stdin.write_all(b"\n"))
            .and_then(|()| self.stdin.flush())
            .map_err(|err| HostError::Io(err.to_string()))
    }

    fn read_line(&mut self) -> Result<Option<String>, HostError> {
        self.read_line_timeout(self.read_timeout)
    }

    fn read_line_timeout(&mut self, timeout: Duration) -> Result<Option<String>, HostError> {
        match self.line_rx.recv_timeout(timeout) {
            Ok(Ok(line)) => Ok(line),
            Ok(Err(err)) => Err(HostError::Io(err)),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                self.kill();
                Err(HostError::Crashed(format!("VST3 host control command timed out after {} ms", timeout.as_millis())))
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => Ok(None),
        }
    }

    fn default_timeout(&self) -> Duration {
        self.read_timeout
    }

    fn render_timeout(&self) -> Duration {
        self.render_timeout
    }

    fn is_alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for ProcessTransport {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Active session talking to one isolated VST3 sidecar host process.
pub struct HostSession<T: HostTransport = ProcessTransport> {
    transport: T,
    shm: Option<crate::shm::ShmChannel>,
    plugin_name: String,
    protocol_version: u32,
    next_id: u64,
    crashed: bool,
    closed: bool,
}

impl HostSession<ProcessTransport> {
    /// Spawns `dawsu_vst3_host` (creating shared memory first) and completes the `READY` handshake.
    pub fn spawn(config: &Vst3HostConfig) -> Result<Self, HostError> {
        let shm = crate::shm::ShmChannel::create(&config.shm_name, f64::from(config.effective_sample_rate_hz()))?;
        let transport = ProcessTransport::spawn(config)?;
        let mut session = Self::from_transport(transport)?;
        session.shm = Some(shm);
        Ok(session)
    }

    /// Moves the shared-memory audio channel out of the session (for attaching to the audio thread).
    pub fn take_shm(&mut self) -> Option<crate::shm::ShmChannel> {
        self.shm.take()
    }
}

impl<T: HostTransport> HostSession<T> {
    /// Attaches to an already-created transport and performs the `READY` handshake.
    pub fn from_transport(mut transport: T) -> Result<Self, HostError> {
        let ready_timeout = transport.default_timeout();
        let Some(banner) = (match transport.read_line_timeout(ready_timeout) {
            Ok(line) => line,
            Err(err) => {
                transport.kill();
                return Err(err);
            }
        }) else {
            return Err(HostError::Crashed("host exited before sending READY".to_string()));
        };
        let (plugin_name, protocol_version) = match parse_ready_banner(&banner) {
            Ok(parsed) => parsed,
            Err(err) => {
                transport.kill();
                return Err(err);
            }
        };
        if protocol_version != PROTOCOL_VERSION {
            transport.kill();
            return Err(HostError::ProtocolMismatch { expected: PROTOCOL_VERSION, actual: protocol_version });
        }
        Ok(Self { transport, shm: None, plugin_name, protocol_version, next_id: 1, crashed: false, closed: false })
    }

    pub fn plugin_name(&self) -> &str {
        &self.plugin_name
    }

    pub fn protocol_version(&self) -> u32 {
        self.protocol_version
    }

    pub fn is_crashed(&mut self) -> bool {
        if self.crashed {
            return true;
        }
        if !self.closed && !self.transport.is_alive() {
            self.crashed = true;
        }
        self.crashed
    }

    /// Sends a tagged command and waits for its matching tagged reply.
    pub fn send(&mut self, command: &HostCommand) -> Result<HostReply, HostError> {
        if self.crashed {
            return Err(HostError::Crashed("host previously crashed".to_string()));
        }
        if self.closed {
            return Err(HostError::Closed);
        }
        if !self.transport.is_alive() {
            self.crashed = true;
            return Err(HostError::Crashed("host process exited unexpectedly".to_string()));
        }

        let id = self.next_id;
        self.next_id += 1;
        let wire = command.format_tagged(id);

        if let Err(err) = self.transport.write_line(&wire) {
            if !self.transport.is_alive() {
                self.crashed = true;
                return Err(HostError::Crashed(format!("write failed after exit: {err}")));
            }
            return Err(err);
        }

        if matches!(command, HostCommand::Quit) {
            self.closed = true;
            return Ok(HostReply::Ok);
        }

        let reply_timeout = if matches!(command, HostCommand::Render(_)) { self.transport.render_timeout() } else { self.transport.default_timeout() };
        let line = match self.transport.read_line_timeout(reply_timeout) {
            Ok(Some(line)) => line,
            Ok(None) => {
                self.crashed = true;
                return Err(HostError::Crashed("host closed stdout before replying".to_string()));
            }
            Err(err) => {
                if matches!(err, HostError::Crashed(_)) {
                    self.crashed = true;
                    return Err(err);
                }
                if !self.transport.is_alive() {
                    self.crashed = true;
                    return Err(HostError::Crashed(format!("read failed after exit: {err}")));
                }
                return Err(err);
            }
        };

        parse_tagged_reply(&line, id)
    }

    pub fn show(&mut self) -> Result<(), HostError> {
        expect_ok(self.send(&HostCommand::Show)?)
    }

    pub fn hide(&mut self) -> Result<(), HostError> {
        expect_ok(self.send(&HostCommand::Hide)?)
    }

    pub fn set_owner(&mut self, hwnd: u64) -> Result<(), HostError> {
        expect_ok(self.send(&HostCommand::SetOwner(hwnd))?)
    }

    pub fn set_topmost(&mut self, enabled: bool) -> Result<(), HostError> {
        expect_ok(self.send(&HostCommand::SetTopmost(enabled))?)
    }

    pub fn lower_editor(&mut self) -> Result<(), HostError> {
        expect_ok(self.send(&HostCommand::Lower)?)
    }

    pub fn get_state(&mut self) -> Result<String, HostError> {
        match self.send(&HostCommand::GetState)? {
            HostReply::State(b64) => Ok(b64),
            HostReply::Error(msg) => Err(HostError::PluginError(msg)),
            other => Err(HostError::InvalidReply(format!("expected STATE, got {other:?}"))),
        }
    }

    pub fn set_state(&mut self, base64_state: &str) -> Result<(), HostError> {
        expect_ok(self.send(&HostCommand::SetState(base64_state.to_string()))?)
    }

    pub fn set_bypass(&mut self, bypassed: bool) -> Result<(), HostError> {
        expect_ok(self.send(&HostCommand::SetBypass(bypassed))?)
    }

    pub fn note_names(&mut self) -> Result<Vec<(u8, String)>, HostError> {
        match self.send(&HostCommand::NoteNames)? {
            HostReply::NoteNames(names) => Ok(names),
            HostReply::Error(msg) => Err(HostError::PluginError(msg)),
            other => Err(HostError::InvalidReply(format!("expected NAMES, got {other:?}"))),
        }
    }

    pub fn render(&mut self, request: &RenderRequest) -> Result<RenderResult, HostError> {
        match self.send(&HostCommand::Render(request.clone()))? {
            HostReply::Rendered(res) => Ok(res),
            HostReply::Error(msg) => Err(HostError::PluginError(msg)),
            other => Err(HostError::InvalidReply(format!("expected RENDERED, got {other:?}"))),
        }
    }

    pub fn quit(&mut self) -> Result<(), HostError> {
        expect_ok(self.send(&HostCommand::Quit)?)
    }

    /// Consumes the session and returns the underlying transport (useful in tests).
    pub fn into_transport(mut self) -> T {
        self.closed = true;
        // Assign, not `drop(..)`: off Windows `ShmChannel` has no `Drop` (clippy::drop_non_drop).
        self.shm = None;
        drop(std::mem::take(&mut self.plugin_name));
        // Safety: we mark `closed = true` and drop owned sibling fields first so `Drop` won't
        // send QUIT and no heap/SHM handles leak before moving `transport` out via `ptr::read`.
        let this = std::mem::ManuallyDrop::new(self);
        // SAFETY: `this` will not be dropped, so moving `transport` out is sound.
        unsafe { std::ptr::read(&this.transport) }
    }
}

impl<T: HostTransport> Drop for HostSession<T> {
    fn drop(&mut self) {
        if !self.closed && !self.crashed && self.transport.is_alive() {
            let id = self.next_id;
            let _ = self.transport.write_line(&HostCommand::Quit.format_tagged(id));
        }
        self.closed = true;
    }
}

fn expect_ok(reply: HostReply) -> Result<(), HostError> {
    match reply {
        HostReply::Ok => Ok(()),
        HostReply::Error(msg) => Err(HostError::PluginError(msg)),
        other => Err(HostError::InvalidReply(format!("expected OK, got {other:?}"))),
    }
}

fn parse_ready_banner(line: &str) -> Result<(String, u32), HostError> {
    if let Some(msg) = line.strip_prefix("ERROR\t") {
        return Err(HostError::PluginError(msg.to_string()));
    }
    let Some(rest) = line.strip_prefix("READY\t") else {
        return Err(HostError::InvalidReply(line.to_string()));
    };
    let mut parts = rest.split('\t');
    let name = parts.next().ok_or_else(|| HostError::InvalidReply(line.to_string()))?;
    let proto_str = parts.next().ok_or_else(|| HostError::InvalidReply(line.to_string()))?;
    let protocol = proto_str.parse::<u32>().map_err(|_| HostError::InvalidReply(line.to_string()))?;
    Ok((name.to_string(), protocol))
}

fn parse_tagged_reply(line: &str, expected_id: u64) -> Result<HostReply, HostError> {
    let Some((id_str, payload)) = line.split_once('\t') else {
        return Err(HostError::InvalidReply(line.to_string()));
    };
    let id = id_str.parse::<u64>().map_err(|_| HostError::InvalidReply(line.to_string()))?;
    if id != expected_id {
        return Err(HostError::InvalidReply(format!("reply id mismatch: expected {expected_id}, got {id}")));
    }

    if payload == "OK" {
        return Ok(HostReply::Ok);
    }
    if let Some(msg) = payload.strip_prefix("ERROR\t") {
        return Ok(HostReply::Error(msg.to_string()));
    }
    if let Some(b64) = payload.strip_prefix("STATE\t") {
        return Ok(HostReply::State(b64.to_string()));
    }
    if payload == "STATE" {
        return Ok(HostReply::State(String::new()));
    }
    if payload == "NAMES" {
        return Ok(HostReply::NoteNames(Vec::new()));
    }
    if let Some(rest) = payload.strip_prefix("NAMES\t") {
        let mut names = Vec::new();
        for entry in rest.split('\t') {
            if entry.is_empty() {
                continue;
            }
            let Some((pitch_str, label)) = entry.split_once('=') else {
                return Err(HostError::InvalidReply(line.to_string()));
            };
            let pitch = pitch_str.parse::<u8>().map_err(|_| HostError::InvalidReply(line.to_string()))?;
            names.push((pitch, label.to_string()));
        }
        return Ok(HostReply::NoteNames(names));
    }
    if let Some(rest) = payload.strip_prefix("RENDERED\t") {
        let parts: Vec<&str> = rest.split('\t').collect();
        if parts.len() != 3 {
            return Err(HostError::InvalidReply(line.to_string()));
        }
        let frames = parts[0].parse::<u64>().map_err(|_| HostError::InvalidReply(line.to_string()))?;
        let truncated = match parts[1] {
            "0" => false,
            "1" => true,
            _ => return Err(HostError::InvalidReply(line.to_string())),
        };
        let peak = parts[2].parse::<f32>().map_err(|_| HostError::InvalidReply(line.to_string()))?;
        return Ok(HostReply::Rendered(RenderResult { frames, truncated, peak }));
    }

    Err(HostError::InvalidReply(line.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::mem::{offset_of, size_of};

    /// The name a `.dawsuhs` project keeps for a plug-in that is not on this computer.
    #[test]
    fn a_plugin_name_without_its_folder_starts_no_host() {
        for name in ["Vital.vst3", r"VST3\Vital.vst3", ""] {
            let config = Vst3HostConfig {
                // It is there, so only the plug-in's name can be why nothing starts.
                host_executable: std::env::current_exe().unwrap(),
                shm_name: "dawsu-test-no-host".into(),
                parent_pid: std::process::id(),
                plugin_path: name.into(),
                plugin_uid: None,
                offline: true,
                sample_rate_hz: 0,
            };
            let refusal = ProcessTransport::spawn(&config).err().expect("refused").to_string();
            assert!(refusal.contains("was not found on this computer"), "{refusal}");
        }
    }

    struct MockTransport {
        sent: Vec<String>,
        replies: VecDeque<Option<String>>,
        alive: bool,
        killed: bool,
    }

    impl MockTransport {
        fn new(replies: impl IntoIterator<Item = Option<&'static str>>) -> Self {
            Self { sent: Vec::new(), replies: replies.into_iter().map(|r| r.map(ToString::to_string)).collect(), alive: true, killed: false }
        }
    }

    impl HostTransport for MockTransport {
        fn write_line(&mut self, line: &str) -> Result<(), HostError> {
            self.sent.push(line.to_string());
            Ok(())
        }

        fn read_line(&mut self) -> Result<Option<String>, HostError> {
            Ok(self.replies.pop_front().flatten())
        }

        fn is_alive(&mut self) -> bool {
            self.alive
        }

        fn kill(&mut self) {
            self.alive = false;
            self.killed = true;
        }
    }

    #[test]
    fn shm_layout_matches_cpp_host() {
        assert_eq!(PROTOCOL_MAGIC, u32::from_le_bytes(*b"DVH4"));
        assert_eq!(PROTOCOL_VERSION, 4);
        assert_eq!(size_of::<ShmEvent>(), 8);
        assert_eq!(size_of::<ShmProcessContext>(), 72);
        assert_eq!(offset_of!(ShmBlock, request_seq), 16);
        assert_eq!(offset_of!(ShmBlock, done_seq), 20);
        assert_eq!(offset_of!(ShmBlock, status), 24);
        assert_eq!(offset_of!(ShmBlock, flags), 28);
        assert_eq!(offset_of!(ShmBlock, latency_samples), 32);
        assert_eq!(offset_of!(ShmBlock, tail_samples), 36);
        assert_eq!(offset_of!(ShmBlock, restart_flags), 40);
        assert_eq!(offset_of!(ShmBlock, context), 48);
        assert_eq!(offset_of!(ShmBlock, events), 120);
        assert_eq!(offset_of!(ShmBlock, in_left), 120 + MAX_EVENTS * 8);
        assert_eq!(offset_of!(ShmBlock, in_right), 120 + MAX_EVENTS * 8 + MAX_FRAMES * 4);
        assert_eq!(offset_of!(ShmBlock, left), 120 + MAX_EVENTS * 8 + MAX_FRAMES * 8);
        assert_eq!(offset_of!(ShmBlock, right), 120 + MAX_EVENTS * 8 + MAX_FRAMES * 12);
    }

    #[test]
    fn tagged_command_framing_and_replies() {
        let transport = MockTransport::new([
            Some("READY\tVital\t4"),
            Some("1\tOK"),
            Some("2\tOK"),
            Some("3\tSTATE\tAQAAAA=="),
            Some("4\tOK"),
            Some("5\tOK"),
            Some("6\tNAMES\t36=Kick\t38=Snare"),
            Some("7\tRENDERED\t22050\t0\t0.850000"),
        ]);

        let mut session = HostSession::from_transport(transport).unwrap();
        assert_eq!(session.plugin_name(), "Vital");
        assert_eq!(session.protocol_version(), 4);

        session.show().unwrap();
        session.hide().unwrap();
        assert_eq!(session.get_state().unwrap(), "AQAAAA==");
        session.set_state("AQAAAA==").unwrap();
        session.set_bypass(true).unwrap();
        assert_eq!(session.note_names().unwrap(), vec![(36, "Kick".to_string()), (38, "Snare".to_string())]);

        let render = session
            .render(&RenderRequest {
                out_path: PathBuf::from("out.f32"),
                max_frames: 44100,
                quiet_frames: 2048,
                threshold: 0.0005,
                events: vec![MidiEvent { frame: 0, status: 0x90, data1: 60, data2: 100 }, MidiEvent { frame: 4410, status: 0x80, data1: 60, data2: 0 }],
            })
            .unwrap();
        assert_eq!(render, RenderResult { frames: 22050, truncated: false, peak: 0.85 });

        session.quit().unwrap();
        let transport = session.into_transport();
        assert_eq!(
            transport.sent,
            vec![
                "1\tSHOW",
                "2\tHIDE",
                "3\tGETSTATE",
                "4\tSETSTATE\tAQAAAA==",
                "5\tSET_BYPASS\t1",
                "6\tNOTENAMES",
                "7\tRENDER\tout.f32\t44100\t2048\t0.0005\t0:144:60:100;4410:128:60:0",
                "8\tQUIT",
            ]
        );
    }

    #[test]
    fn rejects_wrong_protocol_version() {
        let transport = MockTransport::new([Some("READY\tOldHost\t3")]);
        let err = HostSession::from_transport(transport).err().unwrap();
        assert_eq!(err, HostError::ProtocolMismatch { expected: 4, actual: 3 });
    }

    #[test]
    fn detects_crash_on_unexpected_eof() {
        let transport = MockTransport::new([Some("READY\tCrashy\t4"), None]);
        let mut session = HostSession::from_transport(transport).unwrap();
        let err = session.show().unwrap_err();
        assert!(matches!(err, HostError::Crashed(_)));
        assert!(session.is_crashed());
        // Subsequent calls also report Crashed without hanging.
        assert!(matches!(session.hide(), Err(HostError::Crashed(_))));
    }

    #[test]
    fn process_transport_kills_wedged_child_on_read_timeout() {
        #[cfg(windows)]
        let mut cmd = {
            let mut c = Command::new("powershell");
            c.args(["-NoProfile", "-Command", "Start-Sleep -Seconds 30"]);
            c
        };
        #[cfg(unix)]
        let mut cmd = {
            let mut c = Command::new("sh");
            c.args(["-c", "sleep 30"]);
            c
        };
        cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());

        let mut transport = ProcessTransport::from_command(cmd).unwrap().with_read_timeout(Duration::from_millis(120));
        assert!(transport.is_alive());
        let err = transport.read_line().unwrap_err();
        assert!(matches!(err, HostError::Crashed(ref msg) if msg.contains("timed out")), "expected timeout crash error, got {err:?}");
        assert!(!transport.is_alive(), "wedged child must be terminated after read_line timeout");
    }

    #[test]
    fn host_config_passes_negotiated_sample_rate_flag() {
        let cfg = Vst3HostConfig {
            host_executable: PathBuf::from("dawsu_vst3_host.exe"),
            shm_name: "dawsu_test".into(),
            parent_pid: 42,
            plugin_path: PathBuf::from("Kit.vst3"),
            plugin_uid: None,
            offline: false,
            sample_rate_hz: 48_000,
        };
        let args = cfg.args();
        let pos = args.iter().position(|a| a == "--sample-rate").unwrap();
        assert_eq!(args[pos + 1], "48000");
    }

    #[test]
    fn host_cpp_sets_process_data_mode_for_offline_rendering() {
        let host_cpp = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../native/vst3-host/host.cpp");
        let source = std::fs::read_to_string(&host_cpp).expect("read native/vst3-host/host.cpp");
        let count = source.matches("data.processMode = offline ? kOffline : kRealtime;").count();
        assert!(
            count >= 2,
            "native/vst3-host/host.cpp must set data.processMode = offline ? kOffline : kRealtime in Block() and Block::Process(); found {count}"
        );
    }

    #[test]
    fn host_cpp_says_when_a_block_was_not_rendered_because_of_a_restart() {
        let host_cpp = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../native/vst3-host/host.cpp");
        let source = std::fs::read_to_string(&host_cpp).expect("read native/vst3-host/host.cpp");
        assert!(source.contains(&format!("constexpr uint32_t StatusRestarting = {STATUS_RESTARTING};")));
        assert!(source.contains("shm->status.store(StatusRestarting, std::memory_order_release);"));
    }

    #[test]
    fn host_cpp_does_not_attach_cross_process_owner_via_gwlp_hwndparent() {
        let host_cpp = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../native/vst3-host/host.cpp");
        let source = std::fs::read_to_string(&host_cpp).expect("read native/vst3-host/host.cpp");
        assert!(
            !source.contains("GWLP_HWNDPARENT"),
            "native/vst3-host/host.cpp must not set cross-process GWLP_HWNDPARENT (attaches Win32 input queues and deadlocks synchronous UI commands)"
        );
    }

    #[test]
    fn host_session_does_not_double_wrap_timeout_crash_error() {
        struct TimeoutTransport {
            alive: bool,
            ready_sent: bool,
        }
        impl HostTransport for TimeoutTransport {
            fn write_line(&mut self, _line: &str) -> Result<(), HostError> {
                Ok(())
            }
            fn read_line(&mut self) -> Result<Option<String>, HostError> {
                if !self.ready_sent {
                    self.ready_sent = true;
                    return Ok(Some("READY\tHungPlug\t4".to_string()));
                }
                self.kill();
                Err(HostError::Crashed("VST3 host control command timed out after 15000 ms".to_string()))
            }
            fn is_alive(&mut self) -> bool {
                self.alive
            }
            fn kill(&mut self) {
                self.alive = false;
            }
        }

        let mut session = HostSession::from_transport(TimeoutTransport { alive: true, ready_sent: false }).unwrap();
        let err = session.show().unwrap_err();
        assert_eq!(err, HostError::Crashed("VST3 host control command timed out after 15000 ms".to_string()));
        assert!(session.is_crashed());
    }
}

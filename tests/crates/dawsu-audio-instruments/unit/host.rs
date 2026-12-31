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
    assert!(count >= 2, "native/vst3-host/host.cpp must set data.processMode = offline ? kOffline : kRealtime in Block() and Block::Process(); found {count}");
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

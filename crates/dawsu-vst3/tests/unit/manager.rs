use super::*;
use crate::types::{VelocityExportMode, Vst3DrumHit, plan_vst3_drum_export};
use dawsu_test_support::{Scratch, moduleinfo_bundle};
use std::fs;

#[test]
fn scan_empty_and_missing_paths_succeeds_without_sidecar() {
    let scratch = Scratch::new("vst3-mgr-empty");
    let empty_dir = scratch.dir().to_path_buf();
    let missing_dir = empty_dir.join("does-not-exist");
    let missing_sidecar = empty_dir.join("dawsu-vst3-host.exe");

    let mut manager = Vst3Manager::with_search_dirs(vec![missing_dir, empty_dir]).with_host_executable(&missing_sidecar);

    assert!(!manager.is_sidecar_available());
    let report = manager.scan_plugins().unwrap();

    assert!(report.discovered_paths.is_empty());
    assert!(report.plugins.is_empty());
    assert!(report.skipped.is_empty());
    assert!(!report.sidecar_available);
    assert!(manager.scanned_plugins().is_empty());
}

#[test]
fn graceful_missing_sidecar_error_on_scan_and_load() {
    let scratch = Scratch::new("vst3-mgr-missing-sidecar");
    let plugin_path = scratch.path("Vital.vst3");
    fs::write(&plugin_path, b"placeholder").unwrap();
    let missing_sidecar = scratch.path("dawsu-vst3-host.exe");

    let mut manager = Vst3Manager::with_search_dirs(vec![scratch.dir().to_path_buf()]).with_host_executable(&missing_sidecar);

    let scan_err = manager.scan_plugins().unwrap_err();
    assert!(
        matches!(scan_err, Vst3Error::SidecarNotBuilt { ref searched } if searched == std::slice::from_ref(&missing_sidecar)),
        "unexpected scan error: {scan_err:?}"
    );
    assert!(scan_err.to_string().contains("not built yet"));

    let load_inst_err = manager.load_instrument_at_rate(&plugin_path, None, 44_100).unwrap_err();
    assert!(matches!(load_inst_err, Vst3Error::SidecarNotBuilt { .. }));

    let load_fx_err = manager.load_effect_at_rate(&plugin_path, None, 44_100).unwrap_err();
    assert!(matches!(load_fx_err, Vst3Error::SidecarNotBuilt { .. }));
}

#[test]
fn state_listing_and_missing_instance_errors() {
    let mut manager = Vst3Manager::with_search_dirs(Vec::new()).with_host_executable(PathBuf::from("nonexistent-dawsu-vst3-host"));

    assert!(manager.list_loaded().is_empty());
    assert!(manager.scanned_plugins().is_empty());

    assert!(matches!(
        manager.open_editor("vst3-99"),
        Err(Vst3Error::PluginNotFound(id)) if id == "vst3-99"
    ));
    assert!(matches!(manager.close_editor("vst3-99"), Err(Vst3Error::PluginNotFound(_))));
    assert!(matches!(manager.unload_plugin("vst3-99"), Err(Vst3Error::PluginNotFound(_))));
    assert!(matches!(manager.get_plugin_state("vst3-99"), Err(Vst3Error::PluginNotFound(_))));
    assert!(matches!(
        manager.send_preview_note("vst3-99", MidiPreviewNote { channel: 0, note: 60, velocity: 100, duration_ms: 250 }),
        Err(Vst3Error::PluginNotFound(_))
    ));
}

#[test]
fn preview_note_converts_to_clamped_midi_events() {
    let events = Vst3Manager::preview_note_to_midi_events(MidiPreviewNote { channel: 20, note: 200, velocity: 127, duration_ms: 500 }, 48_000);
    assert_eq!(events[0], MidiEvent { frame: 0, status: 0x9F, data1: 127, data2: 127 });
    assert_eq!(events[1], MidiEvent { frame: 24_000, status: 0x8F, data1: 127, data2: 0 });
}

#[test]
fn bounce_audio_to_wav_writes_trimmed_pcm16() {
    let scratch = Scratch::new("vst3-mgr-bounce");
    let stereo = [0.5_f32, -0.5, 0.25, -0.25, 0.0, 0.0];
    for sample_rate in [48_000, 44_100] {
        let path = scratch.path(&format!("hit_{sample_rate}.wav"));
        let options = BounceOptions { sample_rate, silence_threshold: 0.001, ..BounceOptions::default() };
        let out = Vst3Manager::bounce_audio_to_wav(&stereo, &path, &options).unwrap();
        assert_eq!(out.frames, 2);
        assert_eq!(out.sample_rate, sample_rate);
        assert!((out.peak - 0.5).abs() < 1e-6);
        assert!(!out.truncated);
        assert_eq!(fs::read(&path).unwrap()[24..28], sample_rate.to_le_bytes(), "the rate in the file");
    }
}

#[test]
fn execute_vst3_drum_export_reports_sidecar_not_built_gracefully() {
    let scratch = Scratch::new("vst3-mgr-drum-export-no-sidecar");
    let missing_sidecar = scratch.path("dawsu-vst3-host.exe");
    let mut manager = Vst3Manager::with_search_dirs(Vec::new()).with_host_executable(&missing_sidecar);

    let hits = vec![Vst3DrumHit { time_ms: 0.0, pitch: 36, volume: 85, name: "Kick".into() }];
    let plan = plan_vst3_drum_export(&hits, VelocityExportMode::default());
    let err = manager.execute_vst3_drum_export_with_options("vst3-1", &plan, scratch.dir(), 48_000, true, None).unwrap_err();
    assert!(matches!(err, Vst3Error::SidecarNotBuilt { .. }));
}

#[test]
fn ensure_closed_midi_events_closes_dangling_notes_and_keeps_closed_pairs() {
    let mut closed = Vst3Manager::preview_note_to_midi_events(MidiPreviewNote { channel: 0, note: 60, velocity: 100, duration_ms: 100 }, 48_000).to_vec();
    Vst3Manager::ensure_closed_midi_events(&mut closed);
    assert_eq!(closed.len(), 2);

    let mut dangling = vec![MidiEvent { frame: 10, status: 0x92, data1: 64, data2: 110 }, MidiEvent { frame: 20, status: 0xB2, data1: 64, data2: 127 }];
    Vst3Manager::ensure_closed_midi_events(&mut dangling);
    assert!(dangling.iter().any(|e| e.frame == 21 && e.status == 0xB2 && e.data1 == 64 && e.data2 == 0));
    assert!(dangling.iter().any(|e| e.frame == 21 && e.status == 0x82 && e.data1 == 64));
}

#[test]
fn moduleinfo_fast_scan_and_blacklist_retry_work_without_sidecar() {
    let scratch = Scratch::new("vst3-mgr-moduleinfo-blacklist");
    let root = scratch.dir().to_path_buf();
    let missing_sidecar = root.join("dawsu-vst3-host.exe");
    let blacklist_file = root.join("vst3-blacklist.json");

    let good = moduleinfo_bundle(&root, "GoodSynth");

    let wrong_arch = root.join("WrongArch.vst3");
    fs::create_dir_all(wrong_arch.join("Contents").join("Resources")).unwrap();
    fs::write(
        wrong_arch.join("Contents").join("Resources").join("moduleinfo.json"),
        serde_json::json!({
            "Factory Info": { "Vendor": "Other" },
            "Classes": [{
                "CID": "11111111111111111111111111111111",
                "Category": "Audio Module Class",
                "Name": "WrongArch",
                "Sub Categories": ["Fx"]
            }]
        })
        .to_string(),
    )
    .unwrap();

    let mut manager = Vst3Manager::with_search_dirs(vec![root.clone()]).with_host_executable(&missing_sidecar).with_blacklist_path(&blacklist_file);

    let report = manager.scan_plugins().unwrap();
    assert_eq!(report.plugins.len(), 1);
    assert_eq!(report.plugins[0].name, "GoodSynth");
    assert_eq!(report.skipped.len(), 1);
    assert_eq!(report.skipped[0].path, wrong_arch);
    assert!(report.blocked.is_empty());

    let mut bl = Vst3Blacklist::load(&blacklist_file);
    bl.record_failure(&good, "Previous crash".to_string());
    bl.save(&blacklist_file).unwrap();

    let mut reloaded = Vst3Manager::with_search_dirs(vec![root.clone()]).with_host_executable(&missing_sidecar).with_blacklist_path(&blacklist_file);
    let blocked_report = reloaded.scan_plugins().unwrap();
    assert!(blocked_report.plugins.is_empty());
    assert_eq!(blocked_report.blocked.len(), 1);
    assert_eq!(blocked_report.blocked[0].path, good);

    // Retry blocked plug-ins, as the scan in the background does it.
    let (blacklist, reset) = reloaded.blacklist_snapshot(true);
    let (retried, blacklist, changed) = scan_dirs_with_blacklist(reloaded.host_executable(), &[root], blacklist).unwrap();
    reloaded.apply_scan_result(&retried, blacklist, reset || changed);
    assert_eq!(retried.plugins.len(), 1);
    assert!(retried.blocked.is_empty());
    assert!(Vst3Blacklist::load(&blacklist_file).entries.is_empty());
}

#[test]
fn open_editor_never_sends_owner_and_preserves_topmost_crash_error() {
    let scratch = Scratch::new("vst3-mgr-open-editor-no-owner");
    let root = scratch.dir().to_path_buf();

    #[cfg(windows)]
    let (ok_host, crash_host) = {
        // Let cmd itself answer READY. Starting a PowerShell child can exhaust the host
        // timeout on CI and leave that child holding the pipe after cmd is killed.
        let ok_script = root.join("fake_ok.cmd");
        let ok_body = "@echo off\r\n\
                echo READY\tFakePlug\t4\r\n\
                :next\r\n\
                set \"line=\"\r\n\
                set /p line=\r\n\
                rem The previous command's newline can arrive in a separate write.\r\n\
                if not defined line set /p line=\r\n\
                if not defined line exit /b 1\r\n\
                >>\"%~dp0commands.log\" echo %line%\r\n\
                for /f \"tokens=1,2 delims=\t\" %%i in (\"%line%\") do (\r\n\
                    if \"%%j\"==\"QUIT\" exit /b 0\r\n\
                    echo %%i\tOK\r\n\
                )\r\n\
                goto next\r\n";
        fs::write(&ok_script, ok_body).unwrap();

        let crash_script = root.join("fake_crash_topmost.cmd");
        let crash_body = "@echo off\r\necho READY\tCrashPlug\t4\r\nset /p line=\r\nexit /b 1\r\n";
        fs::write(&crash_script, crash_body).unwrap();
        (ok_script, crash_script)
    };
    #[cfg(unix)]
    let (ok_host, crash_host) = {
        use std::os::unix::fs::PermissionsExt;
        let ok_script = root.join("fake_ok.sh");
        let ok_body = "#!/bin/sh\n\
                printf 'READY\\tFakePlug\\t4\\n'\n\
                while IFS= read -r line; do\n\
                    printf '%s\\n' \"$line\" >> \"$(dirname \"$0\")/commands.log\"\n\
                    id=\"${line%%\t*}\"\n\
                    cmd=\"${line#*\t}\"\n\
                    [ \"$cmd\" = \"QUIT\" ] && break\n\
                    printf '%s\\tOK\\n' \"$id\"\n\
                done\n";
        fs::write(&ok_script, ok_body).unwrap();
        fs::set_permissions(&ok_script, fs::Permissions::from_mode(0o755)).unwrap();

        let crash_script = root.join("fake_crash_topmost.sh");
        let crash_body = "#!/bin/sh\n\
                printf 'READY\\tCrashPlug\\t4\\n'\n\
                IFS= read -r _\n\
                exit 1\n";
        fs::write(&crash_script, crash_body).unwrap();
        fs::set_permissions(&crash_script, fs::Permissions::from_mode(0o755)).unwrap();
        (ok_script, crash_script)
    };

    let make_session = |exe: PathBuf| {
        let cfg = Vst3HostConfig {
            host_executable: exe,
            shm_name: "dawsu_test_unused".into(),
            parent_pid: std::process::id(),
            plugin_path: root.join("Fake.vst3"),
            plugin_uid: None,
            offline: false,
            sample_rate_hz: 44_100,
        };
        let transport = ProcessTransport::spawn(&cfg).unwrap();
        HostSession::from_transport(transport).unwrap()
    };

    let mut manager = Vst3Manager::with_search_dirs(Vec::new());
    manager.set_owner_hwnd(0x1234);
    let ok_loaded = manager.insert_loaded_session("Fake.vst3", None, PluginRole::Instrument, make_session(ok_host));
    manager.set_owner_hwnd(0x5678);
    manager.open_editor(&ok_loaded.id).unwrap();
    let log = fs::read_to_string(root.join("commands.log")).unwrap();
    let sent: Vec<&str> = log.lines().collect();
    assert_eq!(sent, vec!["1\tTOPMOST\t0", "2\tSHOW"], "Vst3Manager must not send OWNER to the sidecar");
    let _ = manager.unload_plugin(&ok_loaded.id);

    let crash_loaded = manager.insert_loaded_session("Crash.vst3", None, PluginRole::Instrument, make_session(crash_host));
    let err = manager.open_editor(&crash_loaded.id).unwrap_err();
    assert!(
        matches!(err, Vst3Error::Host(HostError::Crashed(ref msg)) if msg.contains("closed stdout before replying")),
        "expected TOPMOST crash cause to surface directly, got {err:?}"
    );
    let _ = manager.unload_plugin(&crash_loaded.id);
}

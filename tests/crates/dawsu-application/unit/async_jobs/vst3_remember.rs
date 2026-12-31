use super::*;
use dawsu_test_support::Scratch;

/// A full path on the computer that runs the test.
fn full(path: &str) -> String {
    format!("{}{path}", if cfg!(windows) { "C:/" } else { "/" })
}

fn app_with_tracks(scratch: &Scratch) -> Application {
    let mut app = Application::headless_with_projects(scratch.path("data"));
    let a = app.keysound.keysounds.document.add_track("Piano", 0, false);
    let b = app.keysound.keysounds.document.add_track("Pad", 1, false);
    let c = app.keysound.keysounds.document.add_track("Strings", 2, false);
    for t in &mut app.keysound.keysounds.document.tracks {
        if t.id == a {
            t.instrument.soundfont_path = Some(full("VST3/Kontakt 7.vst3"));
            t.instrument.vst3_plugin_uid = Some("UID-K7".into());
            t.instrument.vst3_state_b64 = Some("S0FUQ0g=".into());
        } else if t.id == b {
            t.instrument.soundfont_path = Some(full("sf/pad.sf2"));
        } else if t.id == c {
            t.instrument.soundfont_path = Some(full("VST3/Synth.VST3/"));
        }
    }
    app
}

#[test]
fn restore_plan_lists_only_vst3_tracks_with_their_saved_state() {
    let scratch = Scratch::new("ks-vst3-restore-plan");
    let mut app = app_with_tracks(&scratch);
    let ids: Vec<u64> = app.keysound.keysounds.document.tracks.iter().map(|t| t.id).collect();
    let plan = restore_plan(&app);
    assert_eq!(plan.len(), 2, "{plan:?}");
    assert_eq!(plan[0].track_id, ids[0]);
    assert_eq!(plan[0].plugin_path, PathBuf::from(full("VST3/Kontakt 7.vst3")));
    assert_eq!(plan[0].plugin_uid.as_deref(), Some("UID-K7"));
    assert_eq!(plan[0].state_b64.as_deref(), Some("S0FUQ0g="));
    assert_eq!(plan[1].track_id, ids[2]);
    assert_eq!(plan[1].state_b64, None);
    // A track whose instrument already runs is not loaded twice.
    app.keysound.keysound_history.track_instances.insert(ids[0], "vst3-9".into());
    assert_eq!(restore_plan(&app).len(), 1);
}

#[test]
fn the_saved_state_goes_to_the_reloaded_plugin() {
    struct FakePlugin {
        received: Vec<String>,
    }
    let mut rejected_called = false;
    let (loaded, default) = load_with_state(
        || Ok::<_, String>(FakePlugin { received: Vec::new() }),
        |p, s| {
            p.received.push(s.to_string());
            Ok(())
        },
        |_| panic!("an accepted state needs no default read"),
        Some("S0FUQ0g="),
        |r| {
            rejected_called = true;
            assert!(r.is_ok());
        },
    )
    .unwrap();
    assert_eq!(loaded.received, vec!["S0FUQ0g=".to_string()]);
    assert!(rejected_called);
    assert_eq!(default, None);

    // No saved state: nothing is sent, and a failed start is an error message.
    let (fresh, _) =
        load_with_state(|| Ok::<_, String>(FakePlugin { received: Vec::new() }), |_, _| Err("no".into()), |_| Ok(String::new()), None, |_| panic!("no state"))
            .unwrap();
    assert!(fresh.received.is_empty());
    let failed = load_with_state(|| Err::<FakePlugin, _>("plug-in not found".to_string()), |_, _| Ok(()), |_| Ok(String::new()), Some("x"), |_| ());
    assert_eq!(failed.err().as_deref(), Some("plug-in not found"));
}

#[test]
fn a_rejected_state_is_not_overwritten_by_the_plugin_default() {
    // The plug-in rejects the saved patch and falls back to its default sound.
    let mut plugin = String::from("DEFAULT");
    let mut warned = false;
    let default = send_saved_state(&mut plugin, |_, _| Err("bad state"), |p| Ok(p.clone()), Some("S0FUQ0g="), |r| warned = r.is_err());
    assert!(warned, "the rejection is reported");
    assert_eq!(default.as_deref(), Some("DEFAULT"));

    // Captures that read the default keep the saved state; a picked patch ends the guard.
    let mut baselines = HashMap::new();
    baselines.insert("vst3-4".to_string(), "DEFAULT".to_string());
    let mut reader = |state: &str| skip_rejected_default(&mut baselines, "vst3-4", Some(state.to_string()));
    assert_eq!(reader("DEFAULT"), None);
    assert_eq!(reader("DEFAULT"), None);
    assert_eq!(reader("NEW-PATCH").as_deref(), Some("NEW-PATCH"));
    assert_eq!(reader("DEFAULT").as_deref(), Some("DEFAULT"), "after a real change every state counts");
    // Other instances and empty reads are not affected / never saved.
    let mut baselines = HashMap::new();
    baselines.insert("vst3-4".to_string(), "DEFAULT".to_string());
    assert_eq!(skip_rejected_default(&mut baselines, "vst3-5", Some("DEFAULT".into())).as_deref(), Some("DEFAULT"));
    assert_eq!(skip_rejected_default(&mut baselines, "vst3-5", Some(String::new())), None);
}

#[test]
fn the_drum_rejected_default_is_adopted_only_for_its_own_load() {
    let scratch = Scratch::new("drum-vst3-rejected-default");
    let mut app = app_with_tracks(&scratch);
    let slot = app.jobs.async_jobs.keysound_vst3_restore.drum_rejected_slot();
    *slot.lock().unwrap() = Some((4, "DEFAULT".into()));
    app.adopt_drum_rejected_default(5, "vst3-1");
    assert!(app.jobs.async_jobs.keysound_vst3_restore.rejected_baselines.is_empty(), "an older load's default is dropped");
    assert!(slot.lock().unwrap().is_none());
    *slot.lock().unwrap() = Some((6, "DEFAULT".into()));
    app.adopt_drum_rejected_default(6, "vst3-2");
    assert_eq!(app.jobs.async_jobs.keysound_vst3_restore.rejected_baselines.get("vst3-2").map(String::as_str), Some("DEFAULT"));
}

#[test]
fn a_throttled_focus_capture_runs_later_from_the_poll() {
    let scratch = Scratch::new("ks-vst3-focus-pending");
    let mut app = app_with_tracks(&scratch);
    let jobs = &mut app.jobs.async_jobs.keysound_vst3_restore;
    jobs.focus_capture_pending = true;
    jobs.last_focus_capture = Some(Instant::now());
    app.poll_keysound_vst3_restore();
    assert!(app.jobs.async_jobs.keysound_vst3_restore.focus_capture_pending, "still inside the interval");
    assert!(app.jobs.async_jobs.is_active(), "a pending capture keeps the poll running");
    let past = Instant::now().checked_sub(FOCUS_CAPTURE_INTERVAL + Duration::from_millis(10));
    app.jobs.async_jobs.keysound_vst3_restore.last_focus_capture = past;
    app.poll_keysound_vst3_restore();
    assert!(!app.jobs.async_jobs.keysound_vst3_restore.focus_capture_pending);
    assert!(app.jobs.async_jobs.keysound_vst3_restore.last_focus_capture.is_some_and(|at| at.elapsed() < FOCUS_CAPTURE_INTERVAL));
}

#[test]
fn a_failed_restore_shows_a_message_and_keeps_the_saved_instrument() {
    let scratch = Scratch::new("ks-vst3-restore-fail");
    let mut app = app_with_tracks(&scratch);
    app.plugins.vst3 = crate::vst3::Vst3Manager::with_search_dirs(Vec::new()).with_host_executable(scratch.path("missing-dawsu-vst3-host.exe"));
    let before = app.keysound.keysounds.document.clone();
    app.spawn_keysound_vst3_restore();
    assert!(app.jobs.async_jobs.is_active());
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.jobs.async_jobs.keysound_vst3_restore.is_active() {
        app.poll_keysound_vst3_restore();
        assert!(Instant::now() < deadline, "restore job timed out");
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(app.shell.status.contains("did not load"), "{}", app.shell.status);
    assert!(app.shell.status.contains("saved instrument stays"), "{}", app.shell.status);
    assert_eq!(app.keysound.keysounds.document, before, "the saved plug-in and state are kept");
    assert!(app.keysound.keysound_history.track_instances.is_empty());
    assert!(!app.keysound.keysound_history.dirty);
}

#[test]
fn a_restore_for_an_earlier_map_is_dropped() {
    let scratch = Scratch::new("ks-vst3-restore-stale");
    let mut app = app_with_tracks(&scratch);
    let track = restore_plan(&app).remove(0);
    let (send, receive) = mpsc::channel();
    app.jobs.async_jobs.keysound_vst3_restore.rx = Some(receive);
    keysound_session::reset_for_map(&mut app, None);
    assert!(send.send(RestoredTrack { track, result: Err("no host".into()) }).is_err(), "nobody waits for it any more");
    app.poll_keysound_vst3_restore();
    assert!(!app.shell.status.contains("did not load"), "{}", app.shell.status);
}

fn kontakt() -> LastVst3Instrument {
    LastVst3Instrument {
        plugin_path: PathBuf::from(full("VST3/Kontakt 7.vst3")),
        plugin_uid: Some("UID-K7".into()),
        plugin_name: "Kontakt 7".into(),
        state_b64: Some("S0FUQ0g=".into()),
    }
}

#[test]
fn a_track_without_an_instrument_offers_the_last_one_and_loads_nothing() {
    let scratch = Scratch::new("ks-vst3-last-offer");
    let mut app = app_with_tracks(&scratch);
    let empty = app.keysound.keysounds.document.add_track("Lead", 3, false);
    let with_vst3 = app.keysound.keysounds.document.tracks[0].id;
    assert_eq!(app.last_vst3_instrument_offer(empty), None, "nothing remembered yet");

    app.shell.preferences.last_vst3_instrument = Some(kontakt());
    let before = app.keysound.keysounds.document.clone();
    assert_eq!(app.last_vst3_instrument_offer(empty), Some("Kontakt 7"));
    // Offering never loads: no job, no instance, the track is unchanged.
    assert!(!app.jobs.async_jobs.is_active());
    assert!(app.keysound.keysound_history.track_instances.is_empty());
    assert_eq!(app.keysound.keysounds.document, before);

    // A track with a saved instrument (VST3 or SoundFont) or a live one gets no offer.
    let soundfont = app.keysound.keysounds.document.tracks[1].id;
    assert_eq!(app.last_vst3_instrument_offer(with_vst3), None);
    assert_eq!(app.last_vst3_instrument_offer(soundfont), None);
    app.keysound.keysound_history.track_instances.insert(empty, "vst3-7".into());
    assert_eq!(app.last_vst3_instrument_offer(empty), None);
    assert!(app.spawn_keysounds_load_last_vst3(with_vst3).is_err());
}

#[test]
fn load_last_instrument_loads_only_that_plugin_and_a_failure_keeps_the_memory() {
    let scratch = Scratch::new("ks-vst3-last-load");
    let mut app = app_with_tracks(&scratch);
    // A host file that cannot start: the load runs and fails like a broken plug-in.
    let dummy_host = scratch.path("dummy-vst3-host.exe");
    std::fs::write(&dummy_host, b"").unwrap();
    app.plugins.vst3 = crate::vst3::Vst3Manager::with_search_dirs(vec![scratch.path("library")]).with_host_executable(dummy_host);
    let empty = app.keysound.keysounds.document.add_track("Lead", 3, false);
    app.shell.preferences.last_vst3_instrument = Some(kontakt());

    assert_eq!(app.spawn_keysounds_load_last_vst3(empty).as_deref(), Ok("Kontakt 7"));
    assert!(app.jobs.async_jobs.keysounds_vst3_load.is_some(), "the single-plugin load runs");
    assert!(app.jobs.async_jobs.vst3_scan.is_none(), "no library scan");
    assert_eq!(app.last_vst3_instrument_offer(empty), None, "no second offer while it loads");
    let deadline = Instant::now() + Duration::from_secs(60);
    let result = loop {
        app.poll_async_jobs();
        if let Some(result) = app.jobs.async_jobs.keysounds_vst3_load_result.take() {
            break result;
        }
        assert!(Instant::now() < deadline, "load timed out");
        std::thread::sleep(Duration::from_millis(2));
    };
    assert!(result.is_err(), "the host is missing here");
    assert_eq!(app.shell.preferences.last_vst3_instrument, Some(kontakt()), "a failed load keeps the memory");
    assert_eq!(app.last_vst3_instrument_offer(empty), Some("Kontakt 7"), "offered again");
}

#[test]
fn the_remembered_state_goes_to_the_plugin_and_a_rejection_keeps_it() {
    // Accepted: the track keeps the remembered state.
    let mut rejected = None;
    let kept = loaded_track_state(Some("S0FUQ0g=".into()), None, |d| rejected = Some(d), || panic!("no read"));
    assert_eq!(kept.as_deref(), Some("S0FUQ0g="));
    assert_eq!(rejected, None);

    // Rejected: the track still keeps the remembered state; the default only feeds the guard.
    let kept = loaded_track_state(Some("S0FUQ0g=".into()), Some("DEFAULT".into()), |d| rejected = Some(d), || panic!("no read"));
    assert_eq!(kept.as_deref(), Some("S0FUQ0g="));
    assert_eq!(rejected.as_deref(), Some("DEFAULT"));
    // A picked plug-in without a state reads its own.
    assert_eq!(loaded_track_state(None, None, |_| panic!("no rejection"), || Some("OWN".into())).as_deref(), Some("OWN"));

    // The guard reaches the track's instance on the next capture.
    let scratch = Scratch::new("ks-vst3-last-rejected");
    let mut app = app_with_tracks(&scratch);
    let id = app.keysound.keysounds.document.tracks[0].id;
    record_rejected(&app.jobs.async_jobs.keysound_vst3_restore.last_load_rejected, id, "DEFAULT".into());
    app.adopt_last_load_rejected_default(id, "vst3-3");
    assert_eq!(app.jobs.async_jobs.keysound_vst3_restore.rejected_baselines.get("vst3-3").map(String::as_str), Some("DEFAULT"));
}

#[test]
fn a_loaded_or_changed_keysound_vst3_becomes_the_last_instrument() {
    let scratch = Scratch::new("ks-vst3-last-remember");
    let mut app = app_with_tracks(&scratch);
    let ids: Vec<u64> = app.keysound.keysounds.document.tracks.iter().map(|t| t.id).collect();
    app.remember_last_vst3_instrument(ids[1], None);
    assert_eq!(app.shell.preferences.last_vst3_instrument, None, "a SoundFont is not a VST3");
    app.remember_last_vst3_instrument(ids[0], Some("Kontakt 7"));
    assert_eq!(app.shell.preferences.last_vst3_instrument, Some(kontakt()));
    // A new patch on the same plug-in keeps the name and takes the new state.
    app.keysound.keysounds.document.tracks[0].instrument.vst3_state_b64 = Some("TkVX".into());
    app.remember_last_vst3_instrument(ids[0], None);
    let last = app.shell.preferences.last_vst3_instrument.clone().unwrap();
    assert_eq!((last.plugin_name.as_str(), last.state_b64.as_deref()), ("Kontakt 7", Some("TkVX")));
    // Another plug-in without a known name is named after its file.
    app.remember_last_vst3_instrument(ids[2], None);
    assert_eq!(app.shell.preferences.last_vst3_instrument.unwrap().plugin_name, "Synth");
}

#[test]
fn remembering_without_live_plugins_changes_nothing() {
    let scratch = Scratch::new("ks-vst3-remember-none");
    let mut app = app_with_tracks(&scratch);
    // A dead instance id: the plug-in cannot answer, so the saved state is kept.
    let id = app.keysound.keysounds.document.tracks[0].id;
    app.keysound.keysound_history.track_instances.insert(id, "vst3-gone".into());
    let before = app.keysound.keysounds.document.clone();
    app.remember_vst3_instruments();
    assert_eq!(app.keysound.keysounds.document, before);
    assert!(!app.keysound.keysound_history.dirty);
    app.remember_vst3_instruments_on_focus();
    assert_eq!(app.keysound.keysounds.document, before);
}

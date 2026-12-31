use super::*;
use dawsu_test_support::Scratch;
use serde_json::json;

/// An app with one Keysounds track, "Piano", and its id. `playback` turns Keysounds playback on first.
fn piano(name: &str, playback: bool) -> (Scratch, Application, u64) {
    let scratch = Scratch::new(name);
    let mut app = Application::headless_with_projects(scratch.path("data"));
    if playback {
        app.set_keysounds_playback(true);
    }
    let r = app.keysounds_action(&json!({ "kind": "add_track", "name": "Piano" })).unwrap();
    let tid = r["activeTrackId"].as_u64().unwrap();
    (scratch, app, tid)
}

#[test]
fn keysound_playback_cues_and_pending_previews_honor_mute_and_solo() {
    let scratch = Scratch::new("keysound-ops-solo-mute-playback");
    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.set_keysounds_playback(true);

    let r1 = app.keysounds_action(&json!({ "kind": "add_track", "name": "Lead" })).unwrap();
    let t1 = r1["activeTrackId"].as_u64().unwrap();
    let r2 = app.keysounds_action(&json!({ "kind": "add_track", "name": "Bass" })).unwrap();
    let t2 = r2["activeTrackId"].as_u64().unwrap();
    app.keysounds_action(&json!({
        "kind": "add_note", "trackId": t1, "startMs": 500.0, "endMs": 800.0, "pitch": 60, "velocity": 100
    }))
    .unwrap();
    app.keysounds_action(&json!({
        "kind": "add_note", "trackId": t2, "startMs": 1000.0, "endMs": 1300.0, "pitch": 48, "velocity": 100
    }))
    .unwrap();

    // Both tracks audible -> 2 scheduled playback cues.
    settle_cue_clips(&app);
    assert_eq!(scheduled_keysound_cues(&app).len(), 2);

    // Mute Track 1 -> cancels pending preview & drops Track 1 from scheduled cues.
    let (tx, rx) = std::sync::mpsc::channel();
    app.jobs.async_jobs.keysounds_preview_rx = Some(rx);
    let _ = tx.send((Some(t1), crate::keysound_session::synth_note_clip(60, 100, 120.0), 0.8));
    app.keysounds_action(&json!({ "kind": "toggle_mute", "trackId": t1 })).unwrap();
    assert!(app.jobs.async_jobs.keysounds_preview_rx.is_none(), "toggle_mute must drop stale preview channel");
    let cues_muted = scheduled_keysound_cues(&app);
    assert_eq!(cues_muted.len(), 1);
    assert!((cues_muted[0].at_ms - 1000.0).abs() < 1e-6);

    // Unmute Track 1, then Solo Track 1 -> only Track 1 plays; Track 2 is excluded.
    app.keysounds_action(&json!({ "kind": "toggle_mute", "trackId": t1 })).unwrap();
    app.keysounds_action(&json!({ "kind": "toggle_solo", "trackId": t1 })).unwrap();
    let cues_solo = scheduled_keysound_cues(&app);
    assert_eq!(cues_solo.len(), 1);
    assert!((cues_solo[0].at_ms - 500.0).abs() < 1e-6);

    // Undo solo -> both tracks audible again.
    app.keysounds_action(&json!({ "kind": "undo" })).unwrap();
    assert_eq!(scheduled_keysound_cues(&app).len(), 2);

    // Turning Keysounds playback off removes keysound cues from transport playback.
    app.set_keysounds_playback(false);
    assert!(scheduled_keysound_cues(&app).is_empty());
}

#[test]
fn scheduled_keysound_cues_play_one_shot_and_scale_velocity_linearly() {
    let (_scratch, mut app, tid) = piano("keysound-ops-one-shot-linear-vel", true);
    // Duration 112 ms rounds to 100 ms bucket: end_ms must be None so Mixer never loops the clip.
    app.keysounds_action(&json!({
        "kind": "add_note", "trackId": tid, "startMs": 100.0, "endMs": 212.0, "pitch": 60, "velocity": 64
    }))
    .unwrap();
    app.keysounds_action(&json!({
        "kind": "add_note", "trackId": tid, "startMs": 300.0, "endMs": 412.0, "pitch": 60, "velocity": 127
    }))
    .unwrap();

    settle_cue_clips(&app);
    let cues = scheduled_keysound_cues(&app);
    assert_eq!(cues.len(), 2);
    assert!(cues.iter().all(|c| c.end_ms.is_none()), "keysound cues must be one-shots, not looped slides");
    assert!(Arc::ptr_eq(&cues[0].clip, &cues[1].clip), "same (pitch, dur_bucket) must reuse cached clip");
    let peak_soft = cues[0].clip.samples.iter().fold(0.0f32, |m, &s| m.max(s.abs())) * cues[0].gain;
    let peak_loud = cues[1].clip.samples.iter().fold(0.0f32, |m, &s| m.max(s.abs())) * cues[1].gain;
    let ratio = peak_soft / peak_loud;
    assert!((ratio - (64.0 / 127.0)).abs() < 0.02, "velocity scaling must be linear (expected ~{:.3}, got {ratio:.3})", 64.0 / 127.0);
}

#[test]
fn move_notes_moves_chord_in_single_undo_step_and_preserves_durations() {
    let (_scratch, mut app, tid) = piano("keysound-ops-move-notes-undo", false);
    for (start, dur, pitch) in [(1000.0, 200.0, 60u8), (1000.0, 350.0, 64), (1000.0, 500.0, 67)] {
        app.keysounds_action(&json!({
            "kind": "add_note", "trackId": tid, "startMs": start, "endMs": start + dur, "pitch": pitch, "velocity": 100
        }))
        .unwrap();
    }
    app.keysounds_action(&json!({
        "kind": "move_notes",
        "trackId": tid,
        "moves": [
            { "noteIndex": 0, "startMs": 1500.0, "pitch": 62 },
            { "noteIndex": 1, "startMs": 1500.0, "pitch": 66 },
            { "noteIndex": 2, "startMs": 1500.0, "pitch": 69 },
        ]
    }))
    .unwrap();
    let moved: Vec<(f64, f64, u8)> = app.keysound.keysounds.document.tracks[0].notes.iter().map(|n| (n.start_ms, n.duration_ms(), n.pitch)).collect();
    assert_eq!(moved, vec![(1500.0, 200.0, 62), (1500.0, 350.0, 66), (1500.0, 500.0, 69)]);

    // One undo step restores all 3 notes simultaneously.
    app.keysounds_action(&json!({ "kind": "undo" })).unwrap();
    let restored: Vec<(f64, f64, u8)> = app.keysound.keysounds.document.tracks[0].notes.iter().map(|n| (n.start_ms, n.duration_ms(), n.pitch)).collect();
    assert_eq!(restored, vec![(1000.0, 200.0, 60), (1000.0, 350.0, 64), (1000.0, 500.0, 67)]);
}

#[test]
fn a_note_shortened_under_the_sustain_pedal_plays_until_pedal_up_or_the_clamp() {
    let (_scratch, mut app, tid) = piano("keysound-ops-sustain-pedal-cue-length", true);
    // Shortened inside a pedal hold: rings until pedal up at 800 ms (700 ms cue).
    app.keysounds_action(&json!({
        "kind": "add_note", "trackId": tid, "startMs": 100.0, "endMs": 200.0, "pitch": 60, "velocity": 100
    }))
    .unwrap();
    // Released under a pedal hold longer than 2 s: rings until pedal up at 5500 ms (4500 ms cue).
    app.keysounds_action(&json!({
        "kind": "add_note", "trackId": tid, "startMs": 1000.0, "endMs": 1100.0, "pitch": 62, "velocity": 100
    }))
    .unwrap();
    // Released under a pedal hold longer than 10 s: the bounce's 10 s clamp applies.
    app.keysounds_action(&json!({
        "kind": "add_note", "trackId": tid, "startMs": 9500.0, "endMs": 9600.0, "pitch": 64, "velocity": 100
    }))
    .unwrap();
    let track = app.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == tid).unwrap();
    track.sustain_spans = vec![
        dawsu_keysounding::SustainSpan { start_ms: 150.0, end_ms: 800.0 },
        dawsu_keysounding::SustainSpan { start_ms: 900.0, end_ms: 5500.0 },
        dawsu_keysounding::SustainSpan { start_ms: 9400.0, end_ms: 30000.0 },
    ];

    settle_cue_clips(&app);
    let mut cues = scheduled_keysound_cues(&app);
    cues.sort_by(|a, b| a.at_ms.total_cmp(&b.at_ms));
    assert_eq!(cues.len(), 3);
    let held = crate::keysound_session::synth_note_clip(60, 127, 700.0);
    assert_eq!(cues[0].clip.samples.len(), held.samples.len(), "cue must ring until pedal up (700 ms)");
    let long = crate::keysound_session::synth_note_clip(62, 127, 4500.0);
    assert_eq!(cues[1].clip.samples.len(), long.samples.len(), "a hold past 2 s rings until pedal up (4500 ms)");
    let clamped = crate::keysound_session::synth_note_clip(64, 127, 10_000.0);
    assert_eq!(cues[2].clip.samples.len(), clamped.samples.len(), "holds past 10 s keep the bounce's clamp");
}

#[test]
fn cue_lengths_step_by_25_ms_up_to_2_s_then_share_a_few_long_lengths() {
    assert_eq!(cue_bucket_ms(40.0), 50);
    assert_eq!(cue_bucket_ms(712.0), 700);
    assert_eq!(cue_bucket_ms(2000.0), 2000);
    assert_eq!(cue_bucket_ms(2240.0), 2000);
    // Past 2 s: the longest step that does not ring past the sounding end.
    assert_eq!(cue_bucket_ms(2999.0), 2000);
    assert_eq!(cue_bucket_ms(4100.0), 3000);
    assert_eq!(cue_bucket_ms(8130.0), 6500);
    assert_eq!(cue_bucket_ms(9990.0), 6500);
    assert_eq!(cue_bucket_ms(CUE_MAX_MS), 10_000);
}

#[test]
fn live_cue_clips_are_kept_between_builds_and_unused_ones_are_dropped_past_the_cap() {
    let (_scratch, mut app, tid) = piano("keysound-ops-cue-clip-cache", true);
    for (start, pitch) in [(0.0, 60), (500.0, 62), (1000.0, 60)] {
        app.keysounds_action(&json!({
            "kind": "add_note", "trackId": tid, "startMs": start, "endMs": start + 300.0, "pitch": pitch, "velocity": 100
        }))
        .unwrap();
    }
    let synthesized = |app: &Application| app.keysound.keysound_cue_clips.lock().unwrap().synthesized;
    let before = synthesized(&app);
    settle_cue_clips(&app);
    let first = scheduled_keysound_cues(&app);
    assert_eq!(synthesized(&app) - before, 2, "one clip per (pitch, length)");
    let second = scheduled_keysound_cues(&app);
    assert_eq!(synthesized(&app) - before, 2, "a second build synthesizes nothing");
    assert!(Arc::ptr_eq(&first[0].clip, &second[0].clip));

    // A tiny cap: clips the latest build no longer uses are dropped; the used ones stay.
    app.keysound.keysound_cue_clips.lock().unwrap().cap_bytes = 1;
    let track = app.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == tid).unwrap();
    track.notes.retain(|n| n.pitch == 62);
    let only = scheduled_keysound_cues(&app);
    {
        let cache = app.keysound.keysound_cue_clips.lock().unwrap();
        assert_eq!(cache.clips.len(), 1, "the unused pitch-60 clip is dropped");
        assert_eq!(cache.bytes, only[0].clip.samples.len() * std::mem::size_of::<f32>());
    }

    // Playback off frees every clip: no build will use them until it is on again.
    app.set_keysounds_playback(false);
    let cache = app.keysound.keysound_cue_clips.lock().unwrap();
    assert!(cache.clips.is_empty() && cache.bytes == 0);
}

#[test]
fn a_cue_build_with_missing_clips_returns_at_once_and_resyncs_when_the_worker_is_done() {
    let (_scratch, mut app, tid) = piano("keysound-ops-cue-synth-worker", true);
    for (start, pitch) in [(0.0, 60), (500.0, 64)] {
        app.keysounds_action(&json!({
            "kind": "add_note", "trackId": tid, "startMs": start, "endMs": start + 300.0, "pitch": pitch, "velocity": 100
        }))
        .unwrap();
    }
    let wait_for_resync = |app: &mut Application| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while !app.poll_keysound_cue_clips() {
            assert!(std::time::Instant::now() < deadline, "the worker never finished");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    };

    // Every clip missing: the build leaves the notes out and synthesizes nothing itself.
    let before = app.keysound.keysound_cue_clips.lock().unwrap().synthesized;
    assert!(scheduled_keysound_cues(&app).is_empty(), "no cue waits for a clip");
    {
        let cache = app.keysound.keysound_cue_clips.lock().unwrap();
        assert!(cache.clips.is_empty(), "nothing was synthesized on the calling thread");
        assert_eq!(cache.pending.len(), 2, "both clips went to the worker");
        assert!(cache.busy());
    }
    // Poll takes the clips in and resyncs once; the next build has every cue.
    wait_for_resync(&mut app);
    assert_eq!(app.keysound.keysound_cue_clips.lock().unwrap().synthesized - before, 2);
    assert!(!app.poll_keysound_cue_clips(), "one resync per finished batch");
    assert_eq!(scheduled_keysound_cues(&app).len(), 2);
    assert_eq!(app.keysound.keysound_cue_clips.lock().unwrap().synthesized - before, 2, "kept clips are not made again");

    // Playback off while a worker runs: its late clips never fill the freed cache.
    app.keysounds_action(&json!({
        "kind": "add_note", "trackId": tid, "startMs": 1000.0, "endMs": 1300.0, "pitch": 67, "velocity": 100
    }))
    .unwrap();
    let _ = scheduled_keysound_cues(&app);
    // A second build while the worker may still run asks for no clip twice.
    let _ = scheduled_keysound_cues(&app);
    assert!(app.keysound.keysound_cue_clips.lock().unwrap().batches.len() <= 1);
    app.set_keysounds_playback(false);
    std::thread::sleep(std::time::Duration::from_millis(50));
    assert!(!app.poll_keysound_cue_clips());
    let cache = app.keysound.keysound_cue_clips.lock().unwrap();
    assert!(cache.clips.is_empty() && cache.bytes == 0 && cache.pending.is_empty() && !cache.busy());
}

/// The roll reads the active track's pedal holds from the answer by these key names
/// (`roll.rs` `sustain_spans_of`): a rename on this side must fail here, not go blank there.
#[test]
fn the_answer_names_the_active_tracks_sustain_spans_as_the_roll_reads_them() {
    let (_scratch, mut app, tid) = piano("keysound-ops-sustain-spans-answer", false);
    let track = app.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == tid).unwrap();
    track.sustain_spans = vec![dawsu_keysounding::SustainSpan { start_ms: 150.0, end_ms: 800.0 }];
    let view = app.keysounds_action(&json!({ "kind": "view" })).unwrap();
    assert_eq!(view["activeTrackId"].as_u64(), Some(tid));
    let track = view["tracks"].as_array().unwrap().iter().find(|t| t["id"].as_u64() == Some(tid)).unwrap();
    let span = &track["sustainSpans"][0];
    assert_eq!((span["start_ms"].as_f64(), span["end_ms"].as_f64()), (Some(150.0), Some(800.0)));
}

#[test]
fn switching_the_sustain_pedal_off_plays_each_note_to_its_own_end_and_undoes() {
    let (scratch, mut app, tid) = piano("keysound-ops-sustain-pedal-switch", true);
    app.keysounds_action(&json!({
        "kind": "add_note", "trackId": tid, "startMs": 100.0, "endMs": 200.0, "pitch": 60, "velocity": 100
    }))
    .unwrap();
    let track = app.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == tid).unwrap();
    track.sustain_spans = vec![dawsu_keysounding::SustainSpan { start_ms: 150.0, end_ms: 800.0 }];
    let cue_len = |app: &Application| {
        settle_cue_clips(app);
        scheduled_keysound_cues(app)[0].clip.samples.len()
    };
    let held = crate::keysound_session::synth_note_clip(60, 127, 700.0).samples.len();
    let own = crate::keysound_session::synth_note_clip(60, 127, 100.0).samples.len();
    assert_eq!(app.keysound_sustain_pedal(tid), Some(true));
    assert_eq!(cue_len(&app), held);

    let revision = app.editor_view.view_revision;
    app.keysound.keysound_history.mark_saved(scratch.path("saved.dawsuks"), Vec::new());
    let saved = app.keysounds_action(&json!({ "kind": "view" })).unwrap();
    assert_eq!(saved["dirty"], json!(false));
    app.set_keysound_sustain_pedal(tid, false).unwrap();
    assert_eq!(app.keysound_sustain_pedal(tid), Some(false));
    assert!(app.editor_view.view_revision > revision, "the switch is a UI-visible change");
    let view = app.keysounds_action(&json!({ "kind": "view" })).unwrap();
    assert_eq!(view["canUndo"], json!(true), "Edit > Undo turns on");
    assert_eq!(view["dirty"], json!(true), "the unsaved dot turns on");
    assert_eq!(cue_len(&app), own, "with the pedal off the note stops at its own end");
    let notes = &app.keysound.keysounds.document.tracks[0].notes;
    assert_eq!((notes[0].start_ms, notes[0].end_ms), (100.0, 200.0), "sound only: no note moves");

    app.keysounds_action(&json!({ "kind": "undo" })).unwrap();
    assert_eq!(app.keysound_sustain_pedal(tid), Some(true), "the switch is one undo step");
    assert_eq!(cue_len(&app), held);
    assert!(app.set_keysound_sustain_pedal(tid + 99, false).is_err());
    assert_eq!(app.keysound_sustain_pedal(tid + 99), None);
}

#[test]
fn soloing_keysound_track_mutes_song_and_hitsounds_until_unsoloed() {
    let scratch = Scratch::new("keysound-ops-solo-mutes-song-and-hitsounds");
    let map_dir = scratch.path("mapset");
    std::fs::create_dir_all(&map_dir).unwrap();
    let map_path = map_dir.join("Artist - Song (Mapper) [Hard].osu");
    let osu = concat!(
        "osu file format v14\r\n",
        "[General]\r\nMode:0\r\n",
        "[Metadata]\r\nArtist:Artist\r\nTitle:Song\r\nCreator:Mapper\r\nVersion:Hard\r\n",
        "[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n",
        "[TimingPoints]\r\n0,500,4,1,0,100,1,0\r\n",
        "[HitObjects]\r\n256,192,2000,1,8,0:0:0:0:\r\n",
    );
    std::fs::write(&map_path, osu.as_bytes()).unwrap();

    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.open_now(crate::OpenSource::Map(map_path));
    while app.document().is_none() || app.is_busy() {
        app.poll();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }

    // Insert dummy hitsound clips for every lane in the beatmap and a constant song clip so
    // `scheduled_sounds(doc)` and `Mixer::render` exercise real cues and song audio.
    let hs_clip = Arc::new(AudioClip { samples: vec![0.4; 480], channels: 1, sample_rate: 48_000 });
    let lanes: Vec<_> = app.document().unwrap().composer.hitsounds().lanes().iter().map(|l| (l.identity.clone(), l.plays_as())).collect();
    assert!(lanes.len() >= 2, "expected hitnormal + clap lanes");
    for (_, played) in &lanes {
        app.playback.samples.insert(played.clone(), hs_clip.clone());
    }
    let clap_lane = lanes
        .iter()
        .find(|(id, _)| matches!(id, dawsu_foundation::SampleIdentity::Standard { sound: dawsu_foundation::Sound::Hit(dawsu_foundation::Hitsound::Clap), .. }))
        .expect("clap lane")
        .0
        .clone();
    app.playback.song = Some(Arc::new(AudioClip { samples: vec![0.25; 48_000 * 3], channels: 1, sample_rate: 48_000 }));
    app.shell.preferences.song_gain = 1.0;
    app.shell.preferences.hitsound_gain = 1.0;

    let count_at =
        |app: &Application, target_ms: f64| app.scheduled_sounds(app.document().unwrap()).into_iter().filter(|c| (c.at_ms - target_ms).abs() < 1e-6).count();
    let render_at = |app: &Application, pos_ms: f64| {
        let mut mixer = dawsu_audio::Mixer::new(48_000);
        mixer.song = app.active_song_clip();
        mixer.song_gain = app.playback_song_gain();
        mixer.hitsound_gain = app.playback_hitsound_gain();
        mixer.cues = app.scheduled_sounds(app.document().unwrap());
        mixer.seek(pos_ms);
        mixer.playing = true;
        let mut buf = [0.0f32; 256];
        mixer.render(&mut buf, 1);
        buf.into_iter().fold(0.0f32, |m, s| m.max(s.abs()))
    };
    let arm_sync_sentinel = |app: &mut Application| {
        app.playback.cached_listen_version = u64::MAX;
    };
    let assert_synced = |app: &Application, context: &str| {
        let expected = app.document().unwrap().composer.listen_version;
        assert_eq!(app.playback.cached_listen_version, expected, "expected sync_audio() on {context}");
    };

    // Baseline: song gain > 0, hitsound gain > 0, and hitsound cues at 2000 ms are scheduled.
    assert!(app.playback_song_gain() > 0.0);
    assert!(app.playback_hitsound_gain() > 0.0);
    assert_eq!(count_at(&app, 2000.0), 2);

    // Enable Keysounds playback and add two tracks with notes at 500 ms and 1200 ms.
    arm_sync_sentinel(&mut app);
    let rev_before = app.editor_view.view_revision;
    app.set_keysounds_playback(true);
    assert_synced(&app, "set_keysounds_playback(true)");
    assert!(app.editor_view.view_revision > rev_before);

    let r1 = app.keysounds_action(&json!({ "kind": "add_track", "name": "Lead" })).unwrap();
    let t1 = r1["activeTrackId"].as_u64().unwrap();
    let r2 = app.keysounds_action(&json!({ "kind": "add_track", "name": "Bass" })).unwrap();
    let t2 = r2["activeTrackId"].as_u64().unwrap();
    app.keysounds_action(&json!({
        "kind": "add_note", "trackId": t1, "startMs": 500.0, "endMs": 800.0, "pitch": 60, "velocity": 100
    }))
    .unwrap();
    app.keysounds_action(&json!({
        "kind": "add_note", "trackId": t2, "startMs": 1200.0, "endMs": 1500.0, "pitch": 48, "velocity": 100
    }))
    .unwrap();

    // Save an unsoloed .dawsuks snapshot for the live load_dawsuks resync check below.
    let unsoloed_path = scratch.path("unsoloed.dawsuks");
    app.keysounds_action(&json!({
        "kind": "save_dawsuks", "path": unsoloed_path.to_string_lossy()
    }))
    .unwrap();

    settle_cue_clips(&app);
    assert_eq!(app.scheduled_sounds(app.document().unwrap()).len(), 4);
    assert_eq!(count_at(&app, 500.0), 1);
    assert_eq!(count_at(&app, 1200.0), 1);
    assert_eq!(count_at(&app, 2000.0), 2);

    // Solo Track 1: immediately resyncs live audio, mutes song, excludes hitsounds & Track 2.
    arm_sync_sentinel(&mut app);
    app.keysounds_action(&json!({ "kind": "toggle_solo", "trackId": t1 })).unwrap();
    assert_synced(&app, "toggle_solo on");
    assert_eq!(app.playback_song_gain(), 0.0);
    assert!(app.playback_hitsound_gain() > 0.0);
    let cues = app.scheduled_sounds(app.document().unwrap());
    assert_eq!(cues.len(), 1, "only Track 1 keysound cue should be scheduled");
    assert!((cues[0].at_ms - 500.0).abs() < 1e-6);
    assert_eq!(count_at(&app, 1200.0), 0);
    assert_eq!(count_at(&app, 2000.0), 0);
    assert!(render_at(&app, 500.0) > 0.01, "soloed Track 1 must render audio");
    assert!(render_at(&app, 2000.0) < 1e-6, "song and hitsounds must be silent at 2000 ms");

    // Explicit Song Solo overrides keysound-solo song mute while keeping hitsounds excluded.
    arm_sync_sentinel(&mut app);
    app.set_song_solo(true);
    assert_synced(&app, "set_song_solo(true)");
    assert!(app.playback_song_gain() > 0.0);
    assert!(app.playback_hitsound_gain() > 0.0);
    assert_eq!(app.scheduled_sounds(app.document().unwrap()).len(), 1);
    assert_eq!(count_at(&app, 500.0), 1);
    assert_eq!(count_at(&app, 2000.0), 0);
    assert!((render_at(&app, 2000.0) - 0.25).abs() < 0.02, "song plays without hitsounds at 2000 ms");

    app.set_song_solo(false);
    assert_eq!(app.playback_song_gain(), 0.0);

    // Explicit Hitsounds Solo overrides keysound-solo hitsound mute while Track 1 stays soloed.
    arm_sync_sentinel(&mut app);
    app.set_hitsounds_solo(true);
    assert_synced(&app, "set_hitsounds_solo(true)");
    assert_eq!(app.playback_song_gain(), 0.0);
    assert_eq!(count_at(&app, 500.0), 1);
    assert_eq!(count_at(&app, 1200.0), 0);
    assert_eq!(count_at(&app, 2000.0), 2);
    app.set_hitsounds_solo(false);
    assert_eq!(count_at(&app, 2000.0), 0);

    // Explicit lane solo overrides keysound-solo hitsound mute for just the soloed lane.
    arm_sync_sentinel(&mut app);
    app.solo(clap_lane.clone());
    assert_synced(&app, "lane solo on");
    assert_eq!(app.playback_song_gain(), 0.0);
    assert_eq!(count_at(&app, 500.0), 1);
    assert_eq!(count_at(&app, 1200.0), 0);
    assert_eq!(count_at(&app, 2000.0), 1);
    app.solo(clap_lane);
    assert_eq!(count_at(&app, 2000.0), 0);

    // Muting the soloed keysound track triggers live resync and drops its cue while song stays muted.
    arm_sync_sentinel(&mut app);
    app.keysounds_action(&json!({ "kind": "toggle_mute", "trackId": t1 })).unwrap();
    assert_synced(&app, "toggle_mute on soloed track");
    assert_eq!(app.playback_song_gain(), 0.0);
    assert!(app.scheduled_sounds(app.document().unwrap()).is_empty());
    app.keysounds_action(&json!({ "kind": "toggle_mute", "trackId": t1 })).unwrap();
    assert_eq!(count_at(&app, 500.0), 1);

    // Unsolo Track 1: restores song gain, hitsounds, and both keysound tracks.
    arm_sync_sentinel(&mut app);
    app.keysounds_action(&json!({ "kind": "toggle_solo", "trackId": t1 })).unwrap();
    assert_synced(&app, "toggle_solo off");
    assert!(app.playback_song_gain() > 0.0);
    assert!(app.playback_hitsound_gain() > 0.0);
    assert_eq!(app.scheduled_sounds(app.document().unwrap()).len(), 4);
    assert_eq!(count_at(&app, 500.0), 1);
    assert_eq!(count_at(&app, 1200.0), 1);
    assert_eq!(count_at(&app, 2000.0), 2);

    // Switching out of Keysounds tab while Track 1 is soloed must NOT silently mute the map.
    app.keysounds_action(&json!({ "kind": "toggle_solo", "trackId": t1 })).unwrap();
    assert_eq!(app.playback_song_gain(), 0.0);
    arm_sync_sentinel(&mut app);
    app.set_keysounds_playback(false);
    assert_synced(&app, "set_keysounds_playback(false)");
    assert!(app.playback_song_gain() > 0.0);
    assert!(app.playback_hitsound_gain() > 0.0);
    assert_eq!(app.scheduled_sounds(app.document().unwrap()).len(), 2);
    assert_eq!(count_at(&app, 2000.0), 2);

    // Returning to Keysounds tab immediately re-engages Track 1 solo on live playback.
    arm_sync_sentinel(&mut app);
    app.set_keysounds_playback(true);
    assert_synced(&app, "set_keysounds_playback(true) with solo retained");
    settle_cue_clips(&app); // the clips were freed while playback was off
    assert_eq!(app.playback_song_gain(), 0.0);
    assert_eq!(app.scheduled_sounds(app.document().unwrap()).len(), 1);
    assert_eq!(count_at(&app, 500.0), 1);

    // Loading an unsoloed .dawsuks project while Track 1 is soloed must resync live audio too.
    arm_sync_sentinel(&mut app);
    app.keysounds_action(&json!({
        "kind": "load_dawsuks", "path": unsoloed_path.to_string_lossy()
    }))
    .unwrap();
    assert_synced(&app, "load_dawsuks");
    settle_cue_clips(&app); // Track 2's clip was not built while Track 1 was soloed
    assert!(app.playback_song_gain() > 0.0);
    assert_eq!(app.scheduled_sounds(app.document().unwrap()).len(), 4);
}

#[test]
fn clear_instrument_resets_track_to_builtin_synth_and_supports_undo() {
    let plugin = if cfg!(windows) { "C:/VST3/Vital.vst3" } else { "/vst3/Vital.vst3" };
    let scratch = Scratch::new("keysound-ops-clear-instrument");
    let mut app = Application::headless_with_projects(scratch.path("data"));
    let r = app.keysounds_action(&json!({ "kind": "add_track", "name": "Lead" })).unwrap();
    let tid = r["activeTrackId"].as_u64().unwrap();

    {
        let track = app.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == tid).unwrap();
        track.instrument.name = "Vital (vst3-1)".to_string();
        track.instrument.soundfont_path = Some(plugin.to_string());
        track.instrument.program = Some(3);
        track.instrument.vst3_plugin_uid = Some("uid-vital".to_string());
        track.instrument.vst3_state_b64 = Some("AQID".to_string());
    }

    let cleared = app.keysounds_action(&json!({ "kind": "clear_instrument", "trackId": tid })).unwrap();
    let track = &app.keysound.keysounds.document.tracks[0];
    assert_eq!(track.instrument.name, "Built-in synth");
    assert!(track.instrument.soundfont_path.is_none());
    assert!(track.instrument.program.is_none());
    assert!(track.instrument.vst3_plugin_uid.is_none());
    assert!(track.instrument.vst3_state_b64.is_none());
    assert_eq!(cleared["tracks"][0]["instrument"], "Built-in synth");
    assert_eq!(cleared["tracks"][0]["hasVst3"], false);

    // One undo step restores the previous instrument metadata.
    app.keysounds_action(&json!({ "kind": "undo" })).unwrap();
    let restored = &app.keysound.keysounds.document.tracks[0];
    assert_eq!(restored.instrument.name, "Vital (vst3-1)");
    assert_eq!(restored.instrument.soundfont_path.as_deref(), Some(plugin));
    assert_eq!(restored.instrument.vst3_plugin_uid.as_deref(), Some("uid-vital"));

    // Unknown track ID returns an error.
    let err = app.keysounds_action(&json!({ "kind": "clear_instrument", "trackId": 999999 })).unwrap_err();
    assert!(err.contains("not found"), "unexpected error: {err}");
}

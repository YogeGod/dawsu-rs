use super::*;
use dawsu_audio_instruments::{MidiInputEvent, TimestampedMidiEvent};
use dawsu_test_support::Scratch;
use serde_json::json;

#[test]
fn synth_live_note_sustains_beyond_four_seconds_and_releases_cleanly_on_note_off() {
    let scratch = Scratch::new("keysound-live-synth-sustain");
    let mut app = Application::headless_with_projects(scratch.path("data"));
    let res = app.keysounds_action(&json!({ "kind": "add_track", "name": "Synth" })).unwrap();
    let tid = res["activeTrackId"].as_u64().unwrap();

    app.live_keysound_note_on(Some(tid), 60, 100);
    // Render 240,000 frames = 5.0 seconds at 48 kHz: held voice must remain non-silent and active!
    let mut total_blocks = 0;
    let mut held_after_5s = 0;
    let mut tail_peak = 0.0_f32;
    while total_blocks < 470 {
        let (l, _r, held) = app.keysound.keysound_live.render_headless_block(512);
        if total_blocks == 469 {
            tail_peak = l.iter().fold(0.0_f32, |m, &s| m.max(s.abs()));
            held_after_5s = held;
        }
        total_blocks += 1;
    }
    assert_eq!(held_after_5s, 1, "held note must still sustain past 5 seconds");
    assert!(tail_peak > 0.05, "sustained tone must stay audible past 5s, got {tail_peak}");

    // Release note and render ~150 ms -> voice ramps to complete silence with zero hanging hold.
    app.live_keysound_note_off(Some(tid), 60);
    let mut end_peak = 0.0_f32;
    let mut held_after_off = 99;
    for b in 0..20 {
        let (l, _r, held) = app.keysound.keysound_live.render_headless_block(512);
        if b == 19 {
            end_peak = l.iter().fold(0.0_f32, |m, &s| m.max(s.abs()));
            held_after_off = held;
        }
    }
    assert_eq!(held_after_off, 0);
    assert!(end_peak < 1e-4, "released note must decay to silence, got {end_peak}");
}

#[test]
fn live_note_on_with_uncached_sfz_never_blocks_ui_and_warms_async() {
    let scratch = Scratch::new("keysound-live-async-sfz");
    let wav_path = scratch.path("tone.wav");
    let pcm: Vec<i16> = (0..4800).map(|i| if (i / 16) % 2 == 0 { 12_000 } else { -12_000 }).collect();
    std::fs::write(&wav_path, dawsu_test_support::wav16(48_000, 1, &pcm)).unwrap();

    let sfz_path = scratch.path("test.sfz");
    std::fs::write(&sfz_path, "<region> key=60 sample=tone.wav\n").unwrap();

    let mut app = Application::headless_with_projects(scratch.path("data"));
    let res = app.keysounds_action(&json!({ "kind": "add_track", "name": "SFZ" })).unwrap();
    let tid = res["activeTrackId"].as_u64().unwrap();
    app.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == tid).unwrap().instrument.soundfont_path = Some(sfz_path.to_string_lossy().into_owned());

    // First note-on must NOT parse or decode synchronously on UI thread; falls back to synth immediately.
    app.live_keysound_note_on(Some(tid), 60, 100);
    assert!(!app.keysound.keysound_history.soundfont_cache.contains_key(&sfz_path), "UI thread must never sync-load uncached SoundFont/SFZ");
    let (_l, _r, held) = app.keysound.keysound_live.render_headless_block(256);
    assert_eq!(held, 1, "synth fallback must hold immediately while SFZ warms off-thread");
    app.live_keysound_note_off(Some(tid), 60);

    // Background worker populates both soundfont_cache and sfz_clip_cache during poll().
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while !app.keysound.keysound_history.soundfont_cache.contains_key(&sfz_path)
        || !app.keysound.keysound_live.sfz_clip_cache.lock().unwrap().contains_key(&wav_path)
    {
        app.poll_keysound_live_assets();
        assert!(std::time::Instant::now() < deadline, "async warmup did not populate SFZ caches");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }

    // Subsequent note-on triggers the cached SFZ sample voice cleanly.
    app.live_keysound_note_on(Some(tid), 60, 100);
    let (l, _r, held2) = app.keysound.keysound_live.render_headless_block(512);
    assert_eq!(held2, 1);
    assert!(l.iter().fold(0.0_f32, |m, &s| m.max(s.abs())) > 0.01);

    // Closing the difficulty frees the samples, also one that a worker still loads.
    let late = app.live_asset_sender();
    crate::keysound_session::reset_for_map(&mut app, None);
    assert!(late.send(LoadedLiveAsset::SfzClip { path: wav_path, clip: None }).is_err());
    app.poll_keysound_live_assets();
    assert!(app.keysound.keysound_live.sfz_clip_cache.lock().unwrap().is_empty());
    assert!(app.keysound.keysound_live.sf2_clips_cache.lock().unwrap().is_empty());
}

#[test]
fn a_held_midi_key_ends_on_its_own_track_after_a_click_on_another() {
    let scratch = Scratch::new("keysound-live-key-other-track");
    let mut app = Application::headless_with_projects(scratch.path("data"));
    let first = app.keysounds_action(&json!({ "kind": "add_track", "name": "First" })).unwrap()["activeTrackId"].as_u64().unwrap();
    let second = app.keysounds_action(&json!({ "kind": "add_track", "name": "Second" })).unwrap()["activeTrackId"].as_u64().unwrap();
    app.keysounds_action(&json!({ "kind": "select_track", "trackId": first })).unwrap();

    // A MIDI keyboard names no track.
    app.live_keysound_note_on(None, 60, 100);
    assert_eq!(app.keysound.keysound_live.render_headless_block(512).2, 1);
    app.keysounds_action(&json!({ "kind": "select_track", "trackId": second })).unwrap();
    app.live_keysound_note_off(None, 60);
    assert_eq!(app.keysound.keysound_live.render_headless_block(512).2, 0, "the note on the first track ends when the key comes up");
}

#[test]
fn a_held_midi_key_ends_when_the_hitsounds_tab_opens() {
    let scratch = Scratch::new("keysound-live-key-other-tab");
    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.keysounds_action(&json!({ "kind": "add_track", "name": "Synth" })).unwrap();
    app.set_keysounds_playback(true);

    app.live_keysound_note_on(None, 60, 100);
    assert_eq!(app.keysound.keysound_live.render_headless_block(512).2, 1);
    app.set_keysounds_playback(false);
    assert_eq!(app.keysound.keysound_live.render_headless_block(512).2, 0, "no note sounds on in the Hitsounds tab");
}

#[test]
fn after_all_notes_off_a_late_key_up_goes_to_the_active_track() {
    let scratch = Scratch::new("keysound-live-key-forgotten");
    let mut app = Application::headless_with_projects(scratch.path("data"));
    let first = app.keysounds_action(&json!({ "kind": "add_track", "name": "First" })).unwrap()["activeTrackId"].as_u64().unwrap();
    app.live_keysound_note_on(None, 60, 100);
    app.live_keysound_all_notes_off();

    let second = app.keysounds_action(&json!({ "kind": "add_track", "name": "Second" })).unwrap()["activeTrackId"].as_u64().unwrap();
    app.live_keysound_note_on(Some(first), 60, 100);
    app.live_keysound_note_on(Some(second), 60, 100);
    app.live_keysound_note_off(None, 60);
    assert_eq!(app.keysound.keysound_live.render_headless_block(512).2, 1);
    app.live_keysound_note_off(Some(first), 60);
    assert_eq!(app.keysound.keysound_live.render_headless_block(512).2, 0, "the late key up ended the note on the active track");
}

#[test]
fn a_held_loop_leads_from_its_last_frame_into_its_first() {
    let mut live = KeysoundLiveHandle::default();
    live.ensure_headless_source();
    live.push_cmd(LiveNoteCmd::SamplerNoteOn {
        track_id: 1,
        pitch: 60,
        clip: Arc::new(SamplerClip { samples: vec![0.0, 0.0, 0.2, 0.0, 0.0, 0.6, -1.0, -1.0], channels: 1, sample_rate: 48_000 }),
        pitch_ratio: 0.5,
        gain: 1.0,
        pan: 0.0,
        attack_sec: 0.0,
        release_sec: 0.1,
        loop_range: Some((2, 6)),
        clear_prior: true,
    });
    // Half a sample per frame: frame 11 is at 5.5, between 0.6 and 0.2.
    let (left, _, _) = live.render_headless_block(16);
    assert!((left[11] - 0.4).abs() < 1e-4, "{}", left[11]);
}

/// Keysounds with the built-in synth on one track, and the cable of a MIDI keyboard.
fn midi_keyboard(name: &str) -> (Scratch, Application, mpsc::Sender<TimestampedMidiEvent>) {
    let scratch = Scratch::new(name);
    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.keysounds_action(&json!({ "kind": "add_track", "name": "Synth" })).unwrap();
    app.set_keysounds_playback(true);
    let (cable, rx) = mpsc::channel();
    app.keysound.midi_recorder.listener.attach_test_receiver(rx);
    (scratch, app, cable)
}

fn send(cable: &mpsc::Sender<TimestampedMidiEvent>, event: MidiInputEvent) {
    cable.send(TimestampedMidiEvent { received_at: std::time::Instant::now(), event }).unwrap();
}

#[test]
fn a_midi_key_let_go_during_a_save_ends_its_note() {
    let (_scratch, mut app, cable) = midi_keyboard("keysound-live-key-up-in-save");
    send(&cable, MidiInputEvent::NoteOn { channel: 0, pitch: 60, velocity: 100 });
    app.poll();
    assert_eq!(app.keysound.keysound_live.render_headless_block(512).2, 1);
    app.jobs.busy = true;
    send(&cable, MidiInputEvent::NoteOff { channel: 0, pitch: 60 });
    app.poll();
    assert_eq!(app.keysound.keysound_live.render_headless_block(512).2, 0, "the note sounds on after the key came up");
}

#[test]
fn a_midi_key_let_go_as_recording_stops_ends_its_note() {
    let (_scratch, mut app, cable) = midi_keyboard("keysound-live-key-up-at-record-stop");
    app.toggle_midi_recording(None, None, None).unwrap();
    send(&cable, MidiInputEvent::NoteOn { channel: 0, pitch: 60, velocity: 100 });
    app.poll();
    assert_eq!(app.keysound.keysound_live.render_headless_block(512).2, 1);
    send(&cable, MidiInputEvent::NoteOff { channel: 0, pitch: 60 });
    app.toggle_midi_recording(None, None, None).unwrap();
    app.poll();
    assert_eq!(app.keysound.keysound_live.render_headless_block(512).2, 0, "the note sounds on after the key came up");
}

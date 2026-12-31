use super::*;
use dawsu_test_support::Scratch;
use serde_json::json;

type RecordedEventBlocks = Arc<Mutex<Vec<(u64, Vec<ShmEvent>)>>>;

#[derive(Clone, Default)]
struct RecordingProcessor {
    events: RecordedEventBlocks,
    latency: u32,
    block_index: u64,
    out_gain: f32,
}

impl DrumBlockProcessor for RecordingProcessor {
    fn process_block(&mut self, _sample_rate: f64, events: &[ShmEvent], left: &mut [f32], right: &mut [f32]) -> bool {
        if !events.is_empty() {
            self.events.lock().unwrap().push((self.block_index, events.to_vec()));
        }
        self.block_index += 1;
        left.fill(self.out_gain);
        right.fill(self.out_gain);
        true
    }

    fn latency_samples(&self) -> u32 {
        self.latency
    }
}

/// Plays one block at 48 kHz and normal speed over silence.
fn play(source: &mut KeysoundVstRackSource, left: &mut [f32], right: &mut [f32], is_playing: bool, position_ms: f64) {
    left.fill(0.0);
    right.fill(0.0);
    source.mix_into_timeline_block(left, right, 48_000, is_playing, position_ms, 1.0);
}

#[test]
fn rack_plays_polyphonic_chord_releases_at_duration_and_flushes_on_seek_and_mute() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let proc = RecordingProcessor { events: events.clone(), latency: 0, block_index: 0, out_gain: 0.25 };

    let mut handle = KeysoundVstRackHandle::default();
    let mut source = handle.build_rack_source(Vec::new());
    handle.playback_active.store(true, Ordering::Relaxed);
    handle.attach_track_processor(1, 0, true, Box::new(proc));

    // C4 + E4 + G4 chord at 0 ms, lasting 20 ms (960 frames at 48 kHz -> Note Offs in block 2).
    let cues = vec![
        KeysoundMidiCue { start_ms: 0.0, end_ms: 20.0, pitch: 60, velocity: 100 },
        KeysoundMidiCue { start_ms: 0.0, end_ms: 20.0, pitch: 64, velocity: 100 },
        KeysoundMidiCue { start_ms: 0.0, end_ms: 20.0, pitch: 67, velocity: 100 },
    ];
    *handle.tracks.get(&1).unwrap().schedule.write().unwrap() = cues;

    let mut left = vec![0.0_f32; 512];
    let mut right = vec![0.0_f32; 512];
    let block_ms = 512.0 * 1000.0 / 48_000.0;
    play(&mut source, &mut left, &mut right, true, 0.0);
    assert!((left[0] - 0.25).abs() < 1e-6);

    // Advance two more blocks (~21.33 ms total): all 3 Note Offs fire at 960 frames (20 ms).
    play(&mut source, &mut left, &mut right, true, block_ms);
    play(&mut source, &mut left, &mut right, true, block_ms * 2.0);

    let recorded = events.lock().unwrap().clone();
    let note_ons: Vec<u8> = recorded.iter().flat_map(|(_, evs)| evs).filter(|e| e.status == 0x90).map(|e| e.data1).collect();
    let note_offs: Vec<u8> = recorded.iter().flat_map(|(_, evs)| evs).filter(|e| e.status == 0x80).map(|e| e.data1).collect();
    assert_eq!(note_ons, vec![60, 64, 67]);
    assert_eq!(note_offs.len(), 3);
    for p in [60, 64, 67] {
        assert!(note_offs.contains(&p), "missing Note Off for pitch {p}");
    }

    // Stopped live preview fires immediately via SPSC without timeline playback.
    events.lock().unwrap().clear();
    {
        let mut tx = handle.tracks.get(&1).unwrap().preview_tx.lock().unwrap();
        tx.try_push(LivePreviewCmd::Timed { pitch: 72, velocity: 110, dur_ms: 50 }).unwrap();
    }
    play(&mut source, &mut left, &mut right, false, 0.0);
    let preview_evs = events.lock().unwrap().clone();
    assert!(preview_evs.iter().flat_map(|(_, e)| e).any(|e| e.status == 0x90 && e.data1 == 72 && e.data2 == 110));

    // Muting track flushes active channel notes cleanly and outputs silence.
    events.lock().unwrap().clear();
    handle.tracks.get(&1).unwrap().audible.store(false, Ordering::Relaxed);
    play(&mut source, &mut left, &mut right, false, 0.0);
    assert!(left.iter().all(|&s| s == 0.0));
    let flush_evs = events.lock().unwrap().clone();
    assert!(flush_evs.iter().flat_map(|(_, e)| e).any(|e| e.status == 0x80 && e.data1 == 72));
}

#[test]
fn live_vst3_held_note_sustains_beyond_four_seconds_and_releases_on_note_off() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let proc = RecordingProcessor { events: events.clone(), latency: 0, block_index: 0, out_gain: 0.25 };

    let mut handle = KeysoundVstRackHandle::default();
    let mut source = handle.build_rack_source(Vec::new());
    handle.attach_track_processor(1, 0, true, Box::new(proc));

    {
        let mut tx = handle.tracks.get(&1).unwrap().preview_tx.lock().unwrap();
        tx.try_push(LivePreviewCmd::NoteOn { pitch: 64, velocity: 105 }).unwrap();
    }
    let mut left = vec![0.0_f32; 512];
    let mut right = vec![0.0_f32; 512];
    for _ in 0..470 {
        play(&mut source, &mut left, &mut right, false, 0.0);
    }
    {
        let evs = events.lock().unwrap();
        assert!(evs.iter().flat_map(|(_, e)| e).any(|e| e.status == 0x90 && e.data1 == 64 && e.data2 == 105));
        assert!(!evs.iter().flat_map(|(_, e)| e).any(|e| e.status == 0x80 && e.data1 == 64), "held note must not auto-release");
    }

    // Retrigger sends NoteOff then NoteOn, then explicit NoteOff releases cleanly.
    events.lock().unwrap().clear();
    {
        let mut tx = handle.tracks.get(&1).unwrap().preview_tx.lock().unwrap();
        tx.try_push(LivePreviewCmd::NoteOn { pitch: 64, velocity: 115 }).unwrap();
    }
    play(&mut source, &mut left, &mut right, false, 0.0);
    {
        let evs: Vec<_> = events.lock().unwrap().iter().flat_map(|(_, e)| e.clone()).collect();
        assert_eq!(evs.len(), 2);
        assert_eq!((evs[0].status, evs[0].data1), (0x80, 64));
        assert_eq!((evs[1].status, evs[1].data1, evs[1].data2), (0x90, 64, 115));
    }

    events.lock().unwrap().clear();
    {
        let mut tx = handle.tracks.get(&1).unwrap().preview_tx.lock().unwrap();
        tx.try_push(LivePreviewCmd::NoteOff { pitch: 64 }).unwrap();
    }
    play(&mut source, &mut left, &mut right, false, 0.0);
    assert!(events.lock().unwrap().iter().flat_map(|(_, e)| e).any(|e| e.status == 0x80 && e.data1 == 64));
}

#[test]
fn live_vst3_track_is_skipped_by_synth_cue_scheduler_and_receives_sustain_cues() {
    let scratch = Scratch::new("keysound-vst-skip-synth");
    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.set_keysounds_playback(true);

    let r1 = app.keysounds_action(&json!({ "kind": "add_track", "name": "VST Piano" })).unwrap();
    let t1 = r1["activeTrackId"].as_u64().unwrap();
    let r2 = app.keysounds_action(&json!({ "kind": "add_track", "name": "Built-in Synth" })).unwrap();
    let t2 = r2["activeTrackId"].as_u64().unwrap();

    app.keysounds_action(&json!({ "kind": "add_note", "trackId": t1, "startMs": 1000.0, "endMs": 1200.0, "pitch": 60, "velocity": 100 })).unwrap();
    app.keysounds_action(&json!({ "kind": "add_note", "trackId": t2, "startMs": 1500.0, "endMs": 1700.0, "pitch": 64, "velocity": 100 })).unwrap();
    app.keysound.keysounds.document.tracks[0].sustain_spans.push(dawsu_keysounding::model::SustainSpan { start_ms: 900.0, end_ms: 1800.0 });

    let proc = RecordingProcessor::default();
    app.attach_keysound_vst_processor(t1, Box::new(proc));

    // Live VST3 track receives sustain-extended MIDI cue.
    let scheduled = app.keysound.keysound_vst.scheduled_cues_for(t1);
    assert_eq!(scheduled.len(), 1);
    assert_eq!(scheduled[0].start_ms, 1000.0);
    assert_eq!(scheduled[0].end_ms, 1800.0);

    // Built-in synth cue scheduler skips the live VST3 track and only schedules Track 2.
    crate::keysound_ops::settle_cue_clips(&app);
    let cues = crate::keysound_ops::scheduled_keysound_cues(&app);
    assert_eq!(cues.len(), 1);
    assert!((cues[0].at_ms - 1500.0).abs() < 1e-6);

    // Instant preview returns true for the live VST3 track.
    assert!(app.preview_keysound_vst_note(t1, 60, 100, 140.0));
    assert!(!app.preview_keysound_vst_note(t2, 64, 100, 140.0));

    // Detach removes live track so synth scheduler picks it up again.
    app.detach_keysound_vst_track(t1);
    assert!(!app.keysound.keysound_vst.has_live_track(t1));
}

type BlockOffsets = Vec<(u64, i32)>;

/// The block and offset of each note-on and note-off when `cues` play from the start, 512 frames at 48 kHz per block.
fn played(cues: Vec<KeysoundMidiCue>, blocks: usize) -> (BlockOffsets, BlockOffsets) {
    let events = RecordedEventBlocks::default();
    let mut handle = KeysoundVstRackHandle::default();
    let mut source = handle.build_rack_source(Vec::new());
    handle.playback_active.store(true, Ordering::Relaxed);
    handle.attach_track_processor(1, 0, true, Box::new(RecordingProcessor { events: events.clone(), ..Default::default() }));
    *handle.tracks.get(&1).unwrap().schedule.write().unwrap() = cues;
    for block in 0..blocks {
        source.mix_into_timeline_block(&mut [0.0; 512], &mut [0.0; 512], 48_000, true, block as f64 * 512.0 / 48.0, 1.0);
    }
    let recorded = events.lock().unwrap();
    let of = |status: u8| -> BlockOffsets {
        recorded.iter().flat_map(|(block, evs)| evs.iter().filter(move |e| e.status == status).map(move |e| (*block, e.offset))).collect()
    };
    (of(0x90), of(0x80))
}

#[test]
fn a_plug_in_note_ends_after_its_own_length() {
    let (ons, offs) = played(vec![KeysoundMidiCue { start_ms: 0.0, end_ms: 20.0, pitch: 60, velocity: 100 }], 4);
    assert_eq!(ons, [(0, 0)]);
    assert_eq!(offs, [(1, 448)], "20 ms are 960 frames");
}

#[test]
fn a_plug_in_note_ends_before_the_same_pitch_starts_again_in_the_block() {
    let cues = vec![
        KeysoundMidiCue { start_ms: 0.0, end_ms: 22.0, pitch: 60, velocity: 100 },
        KeysoundMidiCue { start_ms: 28.0, end_ms: 60.0, pitch: 60, velocity: 100 },
    ];
    let (ons, offs) = played(cues, 3);
    assert_eq!(ons, [(0, 0), (2, 320)]);
    assert_eq!(offs, [(2, 32)], "22 ms are 1056 frames");
}

/// The block and offset of each note-on and note-off when each block starts with these live commands.
fn played_live(blocks: &[&[LivePreviewCmd]]) -> (BlockOffsets, BlockOffsets) {
    let events = RecordedEventBlocks::default();
    let mut handle = KeysoundVstRackHandle::default();
    let mut source = handle.build_rack_source(Vec::new());
    handle.attach_track_processor(1, 0, true, Box::new(RecordingProcessor { events: events.clone(), ..Default::default() }));
    for cmds in blocks {
        for cmd in *cmds {
            handle.tracks.get(&1).unwrap().preview_tx.lock().unwrap().try_push(*cmd).unwrap();
        }
        source.mix_into_timeline_block(&mut [0.0; 512], &mut [0.0; 512], 48_000, false, 0.0, 1.0);
    }
    let recorded = events.lock().unwrap();
    let of = |status: u8| -> BlockOffsets {
        recorded.iter().flat_map(|(block, evs)| evs.iter().filter(move |e| e.status == status).map(move |e| (*block, e.offset))).collect()
    };
    (of(0x90), of(0x80))
}

#[test]
fn a_key_tapped_within_one_block_ends_after_it_starts() {
    let tap = [LivePreviewCmd::NoteOn { pitch: 60, velocity: 100 }, LivePreviewCmd::NoteOff { pitch: 60 }];
    assert_eq!(played_live(&[&tap, &[], &[], &[]]), (vec![(0, 0)], vec![(1, 448)]), "20 ms are 960 frames");
}

#[test]
fn a_key_pressed_again_within_one_block_is_held_until_its_own_release() {
    let press = LivePreviewCmd::NoteOn { pitch: 60, velocity: 100 };
    let release = LivePreviewCmd::NoteOff { pitch: 60 };
    assert_eq!(played_live(&[&[press, release, press], &[], &[release], &[]]), (vec![(0, 0)], vec![(2, 0)]));
}

#[test]
fn a_key_pressed_just_before_all_notes_off_does_not_sound_on() {
    let (ons, _) = played_live(&[&[LivePreviewCmd::NoteOn { pitch: 60, velocity: 100 }, LivePreviewCmd::AllNotesOff], &[]]);
    assert!(ons.is_empty(), "{ons:?}");
}

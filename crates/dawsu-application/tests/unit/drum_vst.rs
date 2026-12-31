use super::*;
use dawsu_foundation::{CustomIndex, SampleSet};
use std::sync::Mutex;

struct RecordingProcessor {
    calls: Arc<Mutex<Vec<Vec<ShmEvent>>>>,
    fill_value: f32,
}

impl RecordingProcessor {
    fn new(fill_value: f32) -> (Self, Arc<Mutex<Vec<Vec<ShmEvent>>>>) {
        let calls = Arc::new(Mutex::new(Vec::new()));
        (Self { calls: calls.clone(), fill_value }, calls)
    }
}

impl DrumBlockProcessor for RecordingProcessor {
    fn process_block(&mut self, _sample_rate: f64, events: &[ShmEvent], left: &mut [f32], right: &mut [f32]) -> bool {
        self.calls.lock().unwrap().push(events.to_vec());
        left.fill(self.fill_value);
        right.fill(self.fill_value);
        true
    }
}

#[test]
fn preview_release_counts_the_trigger_block_and_retrigger_supersedes_it() {
    for (frames, retrigger) in [(512, false), (128, false), (512, true)] {
        let (proc, calls) = RecordingProcessor::new(0.0);
        let (handle, mut source) = DrumVstLiveHandle::new("mock".into(), "kit".into(), "kit.vst3".into(), None, true, Box::new(proc));
        handle.preview(36, 69);
        let mut l = vec![0.; frames];
        let mut r = vec![0.; frames];
        for block in 0..(11000 / frames) {
            if retrigger && block == 9 {
                handle.preview(36, 68);
            }
            source.process_block(&mut l, &mut r, 48000, false);
        }
        let mut offs = Vec::new();
        for (i, events) in calls.lock().unwrap().iter().enumerate() {
            for e in events.iter().filter(|e| e.status == NOTE_OFF_CH10 && e.data1 == 36) {
                offs.push(i * frames + e.offset as usize);
            }
        }
        assert_eq!(offs, if retrigger { vec![4608, 9408] } else { vec![4800] });
    }
}

#[test]
fn closed_hat_cuts_the_preview_at_the_scheduled_frame() {
    let (proc, calls) = RecordingProcessor::new(0.0);
    let (handle, mut source) = DrumVstLiveHandle::new("mock".into(), "kit".into(), "kit.vst3".into(), None, true, Box::new(proc));
    handle.set_choke_groups(HashMap::from([(46, 1), (42, 1)]));
    handle.set_schedule(vec![DrumMidiCue { at_ms: 125., note: 42, velocity: 100 }]);
    handle.preview(46, 69);
    for i in 0..15 {
        source.process_timeline_block(&mut [0.; 480], &mut [0.; 480], 48000, true, i as f64 * 10., 1.);
    }
    let calls = calls.lock().unwrap();
    assert!(calls[..12].iter().flatten().all(|e| e.status != NOTE_OFF_CH10 || e.data1 != 46));
    assert!(calls[12].iter().any(|e| e.offset == 240 && e.status == NOTE_OFF_CH10 && e.data1 == 46));
    assert!(calls[12].iter().any(|e| e.offset == 240 && e.status == NOTE_ON_CH10 && e.data1 == 42));
}

#[test]
fn schedules_timeline_cues_previews_retriggers_and_resets_cc120_123() {
    let (proc, _calls) = RecordingProcessor::new(0.25);
    let (handle, mut source) = DrumVstLiveHandle::new("vst3-1".into(), "Test Kit".into(), "kit.vst3".into(), None, true, Box::new(proc));
    handle.set_schedule(vec![DrumMidiCue { at_ms: 0.0, note: 36, velocity: 100 }, DrumMidiCue { at_ms: 5.0, note: 36, velocity: 120 }]);
    let mut l = [0.0f32; 512];
    let mut r = [0.0f32; 512];
    // Block 1: playing at 0 ms (44100 Hz -> 512 frames ~= 11.61 ms), fires both kicks with retrigger Note Off.
    source.process_timeline_block(&mut l, &mut r, 44_100, true, 0.0, 1.0);
    assert_eq!(l[0], 0.25);

    // Preview while stopped still renders audio and emits Note On at offset 0.
    handle.preview(38, 95);
    source.process_timeline_block(&mut l, &mut r, 44_100, false, 0.0, 1.0);
    assert_eq!(l[0], 0.25);

    // Reset emits CC 120 + CC 123.
    source.reset();
    source.process_timeline_block(&mut l, &mut r, 44_100, false, 0.0, 1.0);

    // Toggling OFF returns silence immediately.
    handle.set_enabled(false);
    source.process_timeline_block(&mut l, &mut r, 44_100, true, 0.0, 1.0);
    assert_eq!(l[0], 0.0);
    assert_eq!(r[0], 0.0);
}

#[test]
fn cycle_wrap_flushes_sustain_and_all_notes_off() {
    let (proc, calls) = RecordingProcessor::new(0.25);
    let (handle, mut source) = DrumVstLiveHandle::new("vst3-cycle".into(), "Test Kit".into(), "kit.vst3".into(), None, true, Box::new(proc));
    // A kick at 10 ms rings for 100 ms, so it is still held when the 0..50 ms loop wraps.
    handle.set_schedule(vec![DrumMidiCue { at_ms: 10.0, note: 36, velocity: 110 }]);
    source.midi_state.track_event(CC_CH10, 64, 127);
    let mut mixer = dawsu_audio::Mixer::new(48_000);
    mixer.limiter_enabled = false;
    mixer.cycle = Some((0.0, 50.0));
    mixer.playing = true;
    mixer.set_live_source(Some(Box::new(source)));
    let mut out = vec![0.0f32; 128 * 2];
    for _ in 0..24 {
        mixer.render(&mut out, 2); // 24 × 128 frames = 64 ms: one wrap at 50 ms.
    }

    let recorded = calls.lock().unwrap();
    let wrap_block = recorded
        .iter()
        .find(|blk| blk.iter().any(|e| e.status == CC_CH10 && e.data1 == CC_ALL_NOTES_OFF))
        .expect("a block after the wrap must flush with CC 123");
    let kinds: Vec<(u8, u8)> = wrap_block.iter().map(|e| (e.status, e.data1)).collect();
    let at = |k: (u8, u8)| kinds.iter().position(|x| *x == k).unwrap_or_else(|| panic!("missing {k:?} in {kinds:?}"));
    let (pedal, off, notes_off, sound_off) = (at((CC_CH10, 64)), at((NOTE_OFF_CH10, 36)), at((CC_CH10, CC_ALL_NOTES_OFF)), at((CC_CH10, CC_ALL_SOUND_OFF)));
    assert!(wrap_block[pedal].data2 == 0, "sustain must be released: {kinds:?}");
    // `enforce_same_pitch_note_off_gap` puts Note Offs first at a shared offset, so only the
    // pedal and the note need to come before the CC 123 / CC 120 safety resets.
    assert!(pedal < notes_off && off < notes_off && notes_off < sound_off, "flush order: {kinds:?}");
}

/// Records every block's events and reports a fixed plug-in latency.
struct LatentRecorder {
    latency: u32,
    calls: Arc<Mutex<Vec<Vec<ShmEvent>>>>,
}

impl DrumBlockProcessor for LatentRecorder {
    fn process_block(&mut self, _rate: f64, events: &[ShmEvent], left: &mut [f32], right: &mut [f32]) -> bool {
        self.calls.lock().unwrap().push(events.to_vec());
        left.fill(0.0);
        right.fill(0.0);
        true
    }
    fn latency_samples(&self) -> u32 {
        self.latency
    }
}

/// Plays `cues` through a `Mixer` with `cycle` from `start_ms` for `blocks` × 128 frames at
/// 48 kHz, with a 480-sample (10 ms) plug-in latency, and counts Note Ons per note. Also checks
/// that the block with the last Note On for note 36 flushes (CC 123, CC 120) before it, at offset 0.
fn note_ons_through_cycle(cycle: (f64, f64), start_ms: f64, blocks: usize, cues: Vec<DrumMidiCue>) -> HashMap<u8, usize> {
    let (counts, recorded) = record_through_cycle(cycle, start_ms, blocks, cues);
    let catch_up = recorded.iter().rev().find(|blk| blk.iter().any(|e| e.status == NOTE_ON_CH10 && e.data1 == 36)).expect("note 36 must fire after the jump");
    let pos = |status: u8, data1: u8| catch_up.iter().position(|e| e.status == status && e.data1 == data1);
    let on = pos(NOTE_ON_CH10, 36).unwrap();
    assert_eq!(catch_up[on].offset, 0, "catch-up hit lands at offset 0: {catch_up:?}");
    let notes_off = pos(CC_CH10, CC_ALL_NOTES_OFF).expect("jump block flushes CC 123");
    let sound_off = pos(CC_CH10, CC_ALL_SOUND_OFF).expect("jump block flushes CC 120");
    assert!(notes_off < on && sound_off < on, "flush before catch-up Note On: {catch_up:?}");
    counts
}

fn record_through_cycle(cycle: (f64, f64), start_ms: f64, blocks: usize, cues: Vec<DrumMidiCue>) -> (HashMap<u8, usize>, Vec<Vec<ShmEvent>>) {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let proc = LatentRecorder { latency: 480, calls: calls.clone() };
    let (handle, source) = DrumVstLiveHandle::new("vst3-wrap-lat".into(), "Latent Kit".into(), "kit.vst3".into(), None, true, Box::new(proc));
    handle.set_schedule(cues);
    let mut mixer = dawsu_audio::Mixer::new(48_000);
    mixer.limiter_enabled = false;
    mixer.cycle = Some(cycle);
    mixer.set_live_source(Some(Box::new(source)));
    mixer.seek(start_ms);
    mixer.playing = true;
    let mut out = vec![0.0f32; 128 * 2];
    for _ in 0..blocks {
        mixer.render(&mut out, 2);
    }
    let recorded = calls.lock().unwrap().clone();
    let mut counts = HashMap::new();
    for ev in recorded.iter().flatten() {
        if ev.status == NOTE_ON_CH10 {
            *counts.entry(ev.data1).or_insert(0) += 1;
        }
    }
    (counts, recorded)
}

#[test]
fn forward_skip_shorter_than_latency_fires_each_cue_once() {
    // Skip 200..205 with 10 ms latency: the lookahead before the jump already fired the cue at
    // 207 (and 203 inside the span); the jump to 205 must not send 207 again. 212 is a control.
    let cues = vec![DrumMidiCue { at_ms: 207.0, note: 36, velocity: 100 }, DrumMidiCue { at_ms: 212.0, note: 40, velocity: 100 }];
    // 150..200, then 205..232: 29 × 128 frames = 77.3 ms.
    let (counts, _) = record_through_cycle((205.0, 200.0), 150.0, 29, cues);
    for note in [36, 40] {
        assert_eq!(counts.get(&note), Some(&1), "note {note} must fire exactly once: {counts:?}");
    }
}

/// IDEA-11 probe cues: hits at L and L + latency/2 used to stay silent after the jump to L,
/// because the first window after `reset()` started at L + latency. L + 15 ms is a control.
fn cues_after_loop_start(l: f64) -> Vec<DrumMidiCue> {
    vec![
        DrumMidiCue { at_ms: l, note: 36, velocity: 100 },
        DrumMidiCue { at_ms: l + 5.0, note: 38, velocity: 100 },
        DrumMidiCue { at_ms: l + 15.0, note: 40, velocity: 100 },
    ]
}

#[test]
fn hits_just_after_loop_start_trigger_after_a_wrap_with_plugin_latency() {
    // Wrap: loop 100..200 from 50 ms, 72 × 128 frames = 192 ms: one full pass, then 100..142.
    let wrap = note_ons_through_cycle((100.0, 200.0), 50.0, 72, cues_after_loop_start(100.0));
    for note in [36, 38, 40] {
        assert_eq!(wrap.get(&note), Some(&2), "wrap: note {note} must fire once per pass: {wrap:?}");
    }
}

#[test]
fn hits_just_after_skip_target_trigger_with_plugin_latency() {
    // Skip: 200..300 skipped from 150 ms, 34 × 128 frames = 90.7 ms: 150..200, then 300..340.
    let skip = note_ons_through_cycle((300.0, 200.0), 150.0, 34, cues_after_loop_start(300.0));
    for note in [36, 38, 40] {
        assert_eq!(skip.get(&note), Some(&1), "skip: note {note} must fire once: {skip:?}");
    }
}

#[test]
fn jitter_at_fractional_speeds_fires_each_cue_exactly_once() {
    const SAMPLE_RATE: u32 = 44_100;
    const FRAMES: usize = 512;
    let jitter_pattern = [0.0, -3.0, 3.0, -2.5, 2.8, -1.9, 2.9];

    for speed in [0.75_f64, 1.5_f64] {
        let (proc, calls) = RecordingProcessor::new(0.0);
        let (handle, mut source) = DrumVstLiveHandle::new("vst3-jitter".into(), "Test Kit".into(), "kit.vst3".into(), None, true, Box::new(proc));

        let block_ms = FRAMES as f64 * speed * 1000.0 / SAMPLE_RATE as f64;
        // Place cues near block boundaries (including inside the +-3 ms jitter band) and mid-block.
        let mut cues = Vec::new();
        let mut note_on_counts: HashMap<(u8, u8), usize> = HashMap::new();
        for i in 0..24 {
            let at_ms = match i % 3 {
                0 => (i as f64 / 3.0 + 1.0) * block_ms - 0.4,
                1 => (i as f64 / 3.0 + 1.0) * block_ms + 0.4,
                _ => (i as f64 / 3.0 + 0.5) * block_ms,
            };
            let note = 36 + (i as u8 % 16);
            let velocity = 60 + i as u8;
            cues.push(DrumMidiCue { at_ms, note, velocity });
            note_on_counts.insert((note, velocity), 0);
        }
        let max_at_ms = cues.iter().map(|c| c.at_ms).fold(0.0_f64, f64::max);
        handle.set_schedule(cues);

        let mut l = [0.0f32; FRAMES];
        let mut r = [0.0f32; FRAMES];
        let total_blocks = (max_at_ms / block_ms).ceil() as usize + 2;
        for block_idx in 0..total_blocks {
            let nominal = block_idx as f64 * block_ms;
            let jitter = if block_idx == 0 { 0.0 } else { jitter_pattern[block_idx % jitter_pattern.len()] };
            let pos = (nominal + jitter).max(0.0);
            source.process_timeline_block(&mut l, &mut r, SAMPLE_RATE, true, pos, speed);
        }

        let recorded = calls.lock().unwrap();
        for block_events in recorded.iter() {
            for ev in block_events {
                if ev.status == NOTE_ON_CH10 {
                    *note_on_counts.entry((ev.data1, ev.data2)).or_insert(0) += 1;
                }
            }
        }

        for ((note, velocity), count) in &note_on_counts {
            assert_eq!(*count, 1, "speed={speed}: expected cue (note={note}, vel={velocity}) to fire once, got {count}");
        }
    }
}

#[test]
fn insertion_sort_preserves_note_off_before_note_on_with_many_events() {
    const SAMPLE_RATE: u32 = 44_100;
    const FRAMES: usize = 512;
    let (proc, calls) = RecordingProcessor::new(0.0);
    let (handle, mut source) = DrumVstLiveHandle::new("vst3-sort".into(), "Test Kit".into(), "kit.vst3".into(), None, true, Box::new(proc));

    let block_ms = FRAMES as f64 * 1000.0 / SAMPLE_RATE as f64;
    // Block 0: trigger 12 notes so `active_releases` holds pending Note Offs expiring in block 8.
    // In block 8 (at 8 * block_ms), those Note Offs fire at various offsets while previews (offset 0)
    // and retriggered timeline cues (at offsets before, equal to, and after those Note Offs)
    // produce > 30 unsorted events with shared offsets.
    let mut cues = Vec::new();
    for i in 0..12u8 {
        let note = 36 + i;
        let initial_ms = (i as f64) * 0.5;
        cues.push(DrumMidiCue { at_ms: initial_ms, note, velocity: 90 });

        // Re-trigger the same note twice at identical timestamps inside block 8.
        let block8_ms = 8.0 * block_ms + (11 - i) as f64 * 0.6;
        cues.push(DrumMidiCue { at_ms: block8_ms, note, velocity: 100 });
        cues.push(DrumMidiCue { at_ms: block8_ms, note, velocity: 110 });
    }
    handle.set_schedule(cues);

    let mut l = [0.0f32; FRAMES];
    let mut r = [0.0f32; FRAMES];
    for block_idx in 0..8 {
        source.process_timeline_block(&mut l, &mut r, SAMPLE_RATE, true, block_idx as f64 * block_ms, 1.0);
    }

    // Queue previews at offset 0 on already-active notes so Note Off + Note On appear at offset 0 too.
    handle.preview(36, 95);
    handle.preview(37, 96);
    source.process_timeline_block(&mut l, &mut r, SAMPLE_RATE, true, 8.0 * block_ms, 1.0);

    let recorded = calls.lock().unwrap();
    let block8_events = &recorded[8];
    assert!(block8_events.len() > 30, "expected > 30 events in block 8, got {}", block8_events.len());
    assert!(block8_events.windows(2).all(|w| w[0].offset <= w[1].offset), "events must be sorted by non-decreasing offset: {block8_events:?}");

    // Verify that for every retriggered note at the same offset, Note Off precedes Note On.
    for note in 36..48u8 {
        let mut offsets_seen: HashMap<i32, Vec<u8>> = HashMap::new();
        for ev in block8_events.iter().filter(|e| e.data1 == note) {
            offsets_seen.entry(ev.offset).or_default().push(ev.status);
        }
        for (offset, statuses) in offsets_seen {
            if statuses.contains(&NOTE_OFF_CH10) && statuses.contains(&NOTE_ON_CH10) {
                let first_off = statuses.iter().position(|&s| s == NOTE_OFF_CH10).unwrap();
                let first_on = statuses.iter().position(|&s| s == NOTE_ON_CH10).unwrap();
                assert!(first_off < first_on, "note {note} at offset {offset}: Note Off must precede Note On, got {statuses:?}");
            }
        }
    }
}

#[test]
fn skin_defaults_match_v3_1_4() {
    let mk = |sound| SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(sound), index: CustomIndex::new(0) };
    assert_eq!(default_skin_midi_note(&mk(Hitsound::Normal)), Some(36));
    assert_eq!(default_skin_midi_note(&mk(Hitsound::Clap)), Some(38));
    assert_eq!(default_skin_midi_note(&mk(Hitsound::Whistle)), Some(42));
    assert_eq!(default_skin_midi_note(&mk(Hitsound::Finish)), Some(49));
    let custom = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(2) };
    assert_eq!(default_skin_midi_note(&custom), None);
}

#[test]
fn bypass_and_cycle_reset_flush_active_notes_before_next_trigger() {
    let (proc, calls) = RecordingProcessor::new(0.25);
    let (handle, mut source) = DrumVstLiveHandle::new("vst3-flush".into(), "Test Kit".into(), "kit.vst3".into(), None, true, Box::new(proc));
    handle.set_schedule(vec![DrumMidiCue { at_ms: 100.0, note: 36, velocity: 110 }]);
    let mut l = [0.0f32; 512];
    let mut r = [0.0f32; 512];

    // Trigger note 36 at 100 ms (cycle.left), then reset right before wrapping back to 100 ms.
    source.process_timeline_block(&mut l, &mut r, 48_000, true, 100.0, 1.0);
    source.reset();
    source.process_timeline_block(&mut l, &mut r, 48_000, true, 100.0, 1.0);

    // Now mute live VST while note 36 is active -> emits explicit Note Off + CC 123/120 once, then goes idle.
    handle.set_enabled(false);
    source.process_timeline_block(&mut l, &mut r, 48_000, true, 110.0, 1.0);
    assert_eq!(l[0], 0.0);
    source.process_timeline_block(&mut l, &mut r, 48_000, true, 120.0, 1.0);

    let recorded = calls.lock().unwrap();
    assert_eq!(recorded.len(), 3, "second muted block must not call processor");
    // Block 1 (after reset + retrigger at 100 ms): NoteOff(36), CC 123, CC 120, then NoteOn(36).
    let wrap_block = &recorded[1];
    assert_eq!(wrap_block[0].status, NOTE_OFF_CH10);
    assert_eq!(wrap_block[0].data1, 36);
    assert!(wrap_block.iter().any(|e| e.status == CC_CH10 && e.data1 == CC_ALL_NOTES_OFF));
    assert!(wrap_block.iter().any(|e| e.status == CC_CH10 && e.data1 == CC_ALL_SOUND_OFF));
    assert_eq!(wrap_block.last().unwrap().status, NOTE_ON_CH10);
    assert_eq!(wrap_block.last().unwrap().data1, 36);

    // Block 2 (mute flush): NoteOff(36) before CC 123 / CC 120.
    let mute_block = &recorded[2];
    assert_eq!(mute_block[0].status, NOTE_OFF_CH10);
    assert_eq!(mute_block[0].data1, 36);
}

#[test]
fn timeline_playback_compensates_plugin_latency_samples_via_midi_lookahead() {
    let events = Arc::new(Mutex::new(Vec::new()));
    // 480 samples are 10.0 ms at 48 kHz.
    let proc = LatentRecorder { latency: 480, calls: events.clone() };
    let (handle, mut source) = DrumVstLiveHandle::new("vst3-pdc".into(), "Latent Kit".into(), "kit.vst3".into(), None, true, Box::new(proc));
    handle.set_schedule(vec![DrumMidiCue { at_ms: 100.0, note: 24, velocity: 110 }]);
    let mut l = [0.0f32; 480];
    let mut r = [0.0f32; 480];

    // At position 90.0 ms with 10.0 ms latency, lookahead window is [100.0, 110.0) -> fires at offset 0.
    source.process_timeline_block(&mut l, &mut r, 48_000, true, 90.0, 1.0);
    let recorded = events.lock().unwrap();
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].len(), 1);
    assert_eq!(recorded[0][0].status, NOTE_ON_CH10);
    assert_eq!(recorded[0][0].data1, 24);
    assert_eq!(recorded[0][0].offset, 0);
}

#[test]
fn stop_transition_flushes_timeline_and_preserves_live_preview_note_and_release() {
    let (proc, calls) = RecordingProcessor::new(0.25);
    let (handle, mut source) = DrumVstLiveHandle::new("vst3-stop-preview".into(), "Test Kit".into(), "kit.vst3".into(), None, true, Box::new(proc));
    handle.set_schedule(vec![DrumMidiCue { at_ms: 0.0, note: 36, velocity: 110 }]);
    let mut l = [0.0f32; 512];
    let mut r = [0.0f32; 512];

    // Block 0: playing triggers timeline kick 36.
    source.process_timeline_block(&mut l, &mut r, 48_000, true, 0.0, 1.0);

    // Block 1: stop playback while simultaneously previewing snare 38.
    handle.preview(38, 105);
    source.process_timeline_block(&mut l, &mut r, 48_000, false, 0.0, 1.0);

    // Advance > 100 ms (4800 frames = 10 blocks of 512 frames) while stopped so preview 38 releases.
    for _ in 0..10 {
        source.process_timeline_block(&mut l, &mut r, 48_000, false, 0.0, 1.0);
    }

    let recorded = calls.lock().unwrap();
    let stop_block = &recorded[1];
    assert!(stop_block.iter().any(|e| e.status == NOTE_OFF_CH10 && e.data1 == 36), "stop block must flush active timeline note 36: {stop_block:?}");
    assert!(stop_block.iter().any(|e| e.status == CC_CH10 && e.data1 == 64 && e.data2 == 0), "stop block must emit CC 64 = 0: {stop_block:?}");
    assert!(stop_block.iter().any(|e| e.status == CC_CH10 && e.data1 == CC_ALL_NOTES_OFF), "stop block must emit CC 123 = 0: {stop_block:?}");
    assert_eq!(stop_block.last().map(|e| (e.status, e.data1)), Some((NOTE_ON_CH10, 38)), "preview NoteOn(38) must arrive after stop-flush CCs: {stop_block:?}");
    assert!(
        !stop_block.iter().any(|e| e.status == NOTE_OFF_CH10 && e.data1 == 38),
        "stop flush must not emit NoteOff for the new preview note 38: {stop_block:?}"
    );
    assert!(
        recorded[2..].iter().any(|blk| blk.iter().any(|e| e.status == NOTE_OFF_CH10 && e.data1 == 38)),
        "preview note 38 must retain its active_releases entry and release after ~100 ms"
    );
}

#[test]
fn the_drum_instrument_plays_on_after_another_audio_output_was_picked() {
    let (proc, calls) = RecordingProcessor::new(0.25);
    let (handle, source) = DrumVstLiveHandle::new("mock".into(), "kit".into(), "kit.vst3".into(), None, true, Box::new(proc));
    handle.set_schedule(vec![DrumMidiCue { at_ms: 1.0, note: 42, velocity: 100 }]);
    // Plays one block on an output of its own, which ends with its source.
    let play = |source: DrumVstLiveSource| {
        let mut mixer = dawsu_audio::Mixer::new(48_000);
        mixer.playing = true;
        mixer.set_live_source(Some(Box::new(source)));
        let mut out = [0.0f32; 128 * 2];
        mixer.render(&mut out, 2);
        out[0]
    };
    handle.preview(38, 90);
    assert_eq!(play(source), 0.25);

    let source = handle.reclaim_source().expect("the old output hands the drum instrument back");
    assert!(handle.reclaim_source().is_none(), "there is only one to take");
    handle.preview(36, 90);
    assert_eq!(play(source), 0.25);
    let calls = calls.lock().unwrap();
    let notes: Vec<u8> = calls[1].iter().filter(|e| e.status == NOTE_ON_CH10).map(|e| e.data1).collect();
    assert_eq!(notes, [36, 42], "the preview hit and the hit of the map");
    let first_note = calls[1].iter().position(|e| e.status == NOTE_ON_CH10);
    let flush = calls[1].iter().position(|e| e.status == CC_CH10 && e.data1 == CC_ALL_NOTES_OFF);
    assert!(flush.is_some() && flush < first_note, "no note of the old output rings on: {:?}", calls[1]);
}

#[test]
fn an_unloaded_drum_instrument_ends_for_good() {
    struct Ending(Arc<AtomicBool>);
    impl DrumBlockProcessor for Ending {
        fn process_block(&mut self, _rate: f64, _events: &[ShmEvent], _left: &mut [f32], _right: &mut [f32]) -> bool {
            true
        }
    }
    impl Drop for Ending {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }
    for unloaded_first in [true, false] {
        let ended = Arc::new(AtomicBool::new(false));
        let (handle, source) = DrumVstLiveHandle::new("mock".into(), "kit".into(), "kit.vst3".into(), None, true, Box::new(Ending(Arc::clone(&ended))));
        if unloaded_first {
            drop(handle);
            assert!(!ended.load(Ordering::Relaxed), "the output still has the source");
            drop(source);
        } else {
            drop(source);
            drop(handle);
        }
        assert!(ended.load(Ordering::Relaxed), "unloaded before the output ended: {unloaded_first}");
    }
}

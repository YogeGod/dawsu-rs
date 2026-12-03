//! Deterministic integration tests for `dawsu-audio-instruments` (`FIX-02`):
//! - Same-pitch 1.5 ms Note-Off before Note-On gap enforcement (real-time + offline).
//! - Unconditional `CC 64 = 0` + `CC 123 = 0` flush on stop/seek/loop.
//! - Sampler playback & stereo summing stability with `dawsu_audio::Mixer`.

use dawsu_audio::{AudioClip, LiveAudioSource, Mixer};
use dawsu_audio_instruments::{
    MidiEvent, MidiStateTracker, ShmEvent, enforce_same_pitch_note_off_gap,
    enforce_same_pitch_note_off_gap_frames, same_pitch_gap_samples,
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

fn shm(offset: i32, status: u8, d1: u8, d2: u8) -> ShmEvent {
    ShmEvent {
        offset,
        status,
        data1: d1,
        data2: d2,
        pad: 0,
    }
}

#[test]
fn same_pitch_retrigger_enforces_1_5ms_note_off_gap_at_44k1_and_48k() {
    for rate in [44_100u32, 48_000u32] {
        let gap = same_pitch_gap_samples(rate);
        assert!(
            (44..=96).contains(&gap),
            "1.5 ms gap at {rate} Hz must be in 1..2 ms range (got {gap})"
        );
        let mut events = vec![
            shm(200, 0x80, 60, 0),
            shm(200, 0x90, 60, 100),
            shm(200, 0x90, 64, 90), // distinct pitch stays at 200
        ];
        enforce_same_pitch_note_off_gap(&mut events, rate, 512);
        let off = events.iter().find(|e| e.status == 0x80 && e.data1 == 60).unwrap();
        let on60 = events.iter().find(|e| e.status == 0x90 && e.data1 == 60).unwrap();
        let on64 = events.iter().find(|e| e.status == 0x90 && e.data1 == 64).unwrap();
        assert_eq!(on60.offset - off.offset, gap);
        assert_eq!(on64.offset, 200);
        assert!(events.windows(2).all(|w| w[0].offset <= w[1].offset));
    }
}

#[test]
fn same_pitch_offline_midi_events_enforce_note_off_gap() {
    let rate = 48_000u32;
    let gap = same_pitch_gap_samples(rate) as u64;
    let mut events = vec![
        MidiEvent { frame: 0, status: 0x90, data1: 60, data2: 100 },
        MidiEvent { frame: 4800, status: 0x80, data1: 60, data2: 0 },
        MidiEvent { frame: 4800, status: 0x90, data1: 60, data2: 110 },
        MidiEvent { frame: 9600, status: 0x80, data1: 60, data2: 0 },
    ];
    enforce_same_pitch_note_off_gap_frames(&mut events, rate);
    assert_eq!(events[1].status, 0x80);
    assert_eq!(events[2].status, 0x90);
    assert_eq!(events[2].frame - events[1].frame, gap);
}

#[test]
fn flush_channel_always_emits_cc64_zero_and_cc123_even_when_sustain_untracked() {
    let mut tracker = MidiStateTracker::new();
    let mut out = Vec::new();
    tracker.flush_channel(0, 0, &mut out, 64);
    assert!(
        out.iter().any(|e| e.status == 0xB0 && e.data1 == 64 && e.data2 == 0),
        "stop/seek/loop flush must always emit CC 64 = 0"
    );
    assert!(
        out.iter().any(|e| e.status == 0xB0 && e.data1 == 123 && e.data2 == 0),
        "stop/seek/loop flush must always emit CC 123 = 0"
    );
}

struct MockKeysoundVstSource {
    tracker: MidiStateTracker,
    flushed: Arc<AtomicBool>,
    was_playing: bool,
}

impl LiveAudioSource for MockKeysoundVstSource {
    fn process_block(&mut self, left: &mut [f32], right: &mut [f32], rate: u32, playing: bool) {
        self.process_timeline_block(left, right, rate, playing, 0.0, 1.0);
    }

    fn process_timeline_block(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        _rate: u32,
        is_playing: bool,
        _pos_ms: f64,
        _speed: f64,
    ) {
        if is_playing {
            self.was_playing = true;
            left.fill(0.25);
            right.fill(0.25);
        } else {
            if self.was_playing {
                let mut ev = Vec::new();
                self.tracker.flush_channel(0, 0, &mut ev, 32);
                let ok = ev.iter().any(|e| e.data1 == 64 && e.data2 == 0)
                    && ev.iter().any(|e| e.data1 == 123 && e.data2 == 0);
                self.flushed.store(ok, Ordering::Release);
                self.was_playing = false;
            }
            left.fill(0.0);
            right.fill(0.0);
        }
    }

    fn reset(&mut self) {
        let mut ev = Vec::new();
        self.tracker.flush_channel(0, 0, &mut ev, 32);
        let ok = ev.iter().any(|e| e.data1 == 64 && e.data2 == 0)
            && ev.iter().any(|e| e.data1 == 123 && e.data2 == 0);
        self.flushed.store(ok, Ordering::Release);
    }
}

#[test]
fn live_keysound_source_sums_cleanly_with_song_in_mixer() {
    let song = Arc::new(AudioClip {
        samples: vec![0.2; 4800],
        channels: 1,
        sample_rate: 48_000,
    });
    let flushed = Arc::new(AtomicBool::new(false));
    let mut mixer = Mixer::new(48_000);
    mixer.song = Some(song);
    mixer.set_live_source(Some(Box::new(MockKeysoundVstSource {
        tracker: MidiStateTracker::new(),
        flushed: flushed.clone(),
        was_playing: false,
    })));
    mixer.playing = true;
    let mut out = vec![0.0f32; 256 * 2];
    mixer.render(&mut out, 2);
    assert!(out.iter().all(|s| s.is_finite()));
    assert!(out.iter().any(|&s| (s - 0.45).abs() < 0.05));
    assert!(!flushed.load(Ordering::Acquire));

    // Transitioning playing -> stopped must flush CC 64 = 0 and CC 123 = 0 and output silence.
    mixer.playing = false;
    out.fill(0.0);
    mixer.render(&mut out, 2);
    assert!(flushed.load(Ordering::Acquire), "stop transition must flush CC 64 = 0 + CC 123 = 0");
    assert!(out.iter().all(|&s| s == 0.0));
}

#[test]
fn same_pitch_offset_zero_bump_never_inverts_subsequent_note_off_or_triple_notes() {
    let mut events = vec![
        shm(0, 0x80, 60, 0),
        shm(0, 0x90, 60, 100),
        shm(1, 0x80, 60, 0),
        shm(1, 0x90, 60, 110),
        shm(2, 0x80, 60, 0),
    ];
    enforce_same_pitch_note_off_gap(&mut events, 48_000, 512);
    let seq: Vec<(u8, i32)> = events.iter().map(|e| (e.status, e.offset)).collect();
    assert_eq!(
        seq,
        vec![(0x80, 0), (0x90, 1), (0x80, 2), (0x90, 3), (0x80, 4)],
        "bumping at offset 0 must cascade without inverting Note-On / Note-Off"
    );

    // Offline MidiEvent variant must preserve Note-On before its own Note-Off too.
    let mut offline = vec![
        MidiEvent { frame: 0, status: 0x80, data1: 60, data2: 0 },
        MidiEvent { frame: 0, status: 0x90, data1: 60, data2: 100 },
        MidiEvent { frame: 1, status: 0x80, data1: 60, data2: 0 },
    ];
    enforce_same_pitch_note_off_gap_frames(&mut offline, 48_000);
    let off_seq: Vec<(u8, u64)> = offline.iter().map(|e| (e.status, e.frame)).collect();
    assert_eq!(off_seq, vec![(0x80, 0), (0x90, 1), (0x80, 2)]);
}

#[test]
fn same_pitch_gap_handles_zero_one_frame_blocks_and_negative_offsets() {
    for block_frames in [0usize, 1usize] {
        let mut events = vec![shm(0, 0x80, 60, 0), shm(0, 0x90, 60, 100)];
        enforce_same_pitch_note_off_gap(&mut events, 48_000, block_frames);
        assert!(events.iter().all(|e| e.offset == 0));
        assert_eq!((events[0].status, events[1].status), (0x80, 0x90));
    }

    let mut neg = vec![shm(-5, 0x80, 60, 0), shm(-5, 0x90, 60, 100)];
    enforce_same_pitch_note_off_gap(&mut neg, 48_000, 512);
    assert_eq!((neg[0].status, neg[0].offset), (0x80, 0));
    assert_eq!((neg[1].status, neg[1].offset), (0x90, 1));
}

#[test]
fn flush_channel_does_not_crowd_out_cc123_when_buffer_nearly_full() {
    let mut tracker = MidiStateTracker::new();
    let mut out = vec![shm(0, 0x90, 60, 100); 3];
    // Only 1 slot remaining and sustain is untracked: CC 123 must win over defensive CC 64.
    tracker.flush_channel(0, 0, &mut out, 4);
    assert_eq!(out.len(), 4);
    assert_eq!((out[3].status, out[3].data1, out[3].data2), (0xB0, 123, 0));

    // With 2 slots remaining: both CC 64 = 0 and CC 123 = 0 fit.
    let mut out2 = vec![shm(0, 0x90, 60, 100); 2];
    tracker.flush_channel(0, 0, &mut out2, 4);
    assert_eq!(out2.len(), 4);
    assert_eq!((out2[2].status, out2[2].data1, out2[2].data2), (0xB0, 64, 0));
    assert_eq!((out2[3].status, out2[3].data1, out2[3].data2), (0xB0, 123, 0));
}

#[test]
fn host_window_focus_commands_format_expected_protocol_lines() {
    use dawsu_audio_instruments::HostCommand;
    assert_eq!(HostCommand::SetOwner(0x1234).format_tagged(7), "7\tOWNER\t4660");
    assert_eq!(HostCommand::SetTopmost(true).format_tagged(8), "8\tTOPMOST\t1");
    assert_eq!(HostCommand::SetTopmost(false).format_tagged(9), "9\tTOPMOST\t0");
    assert_eq!(HostCommand::Lower.format_tagged(10), "10\tLOWER");
}

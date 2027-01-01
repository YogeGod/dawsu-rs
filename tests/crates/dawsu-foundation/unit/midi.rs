use super::*;

fn push_vlq(out: &mut Vec<u8>, mut v: u32) {
    let mut buf = [0u8; 4];
    let mut n = 0;
    buf[n] = (v & 0x7F) as u8;
    n += 1;
    v >>= 7;
    while v > 0 {
        buf[n] = ((v & 0x7F) as u8) | 0x80;
        n += 1;
        v >>= 7;
    }
    for i in (0..n).rev() {
        out.push(buf[i]);
    }
}

fn build_track_chunk(body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + body.len());
    out.extend_from_slice(b"MTrk");
    out.extend_from_slice(&(body.len() as u32).to_be_bytes());
    out.extend_from_slice(body);
    out
}

fn build_smf(format: u16, division: u16, tracks: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"MThd");
    out.extend_from_slice(&6u32.to_be_bytes());
    out.extend_from_slice(&format.to_be_bytes());
    out.extend_from_slice(&(tracks.len() as u16).to_be_bytes());
    out.extend_from_slice(&division.to_be_bytes());
    for t in tracks {
        out.extend_from_slice(&build_track_chunk(t));
    }
    out
}

fn approx_eq(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "expected {a} ≈ {b}");
}

#[test]
fn parses_format_1_multitrack_with_tempo_changes_and_time_signature() {
    // Track 0: tempo map (120 BPM at tick 0 -> 60 BPM at tick 480) and 3/4 time signature.
    let mut t0 = Vec::new();
    // Track name "Tempo"
    push_vlq(&mut t0, 0);
    t0.extend_from_slice(&[0xFF, 0x03, 5]);
    t0.extend_from_slice(b"Tempo");
    // Time signature 3/4 (dd=2 -> 2^2 = 4)
    push_vlq(&mut t0, 0);
    t0.extend_from_slice(&[0xFF, 0x58, 4, 3, 2, 24, 8]);
    // Tempo 120 BPM = 500,000 us = 0x07A120
    push_vlq(&mut t0, 0);
    t0.extend_from_slice(&[0xFF, 0x51, 3, 0x07, 0xA1, 0x20]);
    // At tick 480 (1 quarter note = 500 ms), change to 60 BPM = 1,000,000 us = 0x0F4240
    push_vlq(&mut t0, 480);
    t0.extend_from_slice(&[0xFF, 0x51, 3, 0x0F, 0x42, 0x40]);
    // End of track
    push_vlq(&mut t0, 0);
    t0.extend_from_slice(&[0xFF, 0x2F, 0]);

    // Track 1: Piano track with Program Change and 2 notes across the tempo change.
    let mut t1 = Vec::new();
    push_vlq(&mut t1, 0);
    t1.extend_from_slice(&[0xFF, 0x03, 5]);
    t1.extend_from_slice(b"Piano");
    // Program Change ch 0 -> 1
    push_vlq(&mut t1, 0);
    t1.extend_from_slice(&[0xC0, 1]);
    // Note On C4 (60) vel 100 at tick 0
    push_vlq(&mut t1, 0);
    t1.extend_from_slice(&[0x90, 60, 100]);
    // Note Off C4 at tick 480 (= 500 ms)
    push_vlq(&mut t1, 480);
    t1.extend_from_slice(&[0x80, 60, 0]);
    // Note On E4 (64) vel 90 at tick 480 (= 500 ms)
    push_vlq(&mut t1, 0);
    t1.extend_from_slice(&[0x90, 64, 90]);
    // Note Off E4 at tick 960 (= 500 + 1000 = 1500 ms at 60 BPM)
    push_vlq(&mut t1, 480);
    t1.extend_from_slice(&[0x80, 64, 0]);
    push_vlq(&mut t1, 0);
    t1.extend_from_slice(&[0xFF, 0x2F, 0]);

    let bytes = build_smf(1, 480, &[t0, t1]);
    let timed = TimedMidi::parse(&bytes).expect("valid format 1 midi");

    assert_eq!(timed.format, MidiFormat::MultiTrack);
    assert_eq!(timed.division, TimeDivision::TicksPerQuarter(480));
    assert_eq!(timed.time_signatures.len(), 1);
    assert_eq!(timed.time_signatures[0].signature.numerator, 3);
    assert_eq!(timed.time_signatures[0].signature.denominator, 4);

    assert_eq!(timed.tempo_map.changes().len(), 2);
    approx_eq(timed.tempo_map.bpm_at_tick(0), 120.0);
    approx_eq(timed.tempo_map.bpm_at_tick(480), 60.0);
    approx_eq(timed.tempo_map.ms_to_tick(1000.0), 720.0);

    assert_eq!(timed.tracks.len(), 2);
    assert_eq!(timed.tracks[0].name.as_deref(), Some("Tempo"));
    assert_eq!(timed.tracks[1].name.as_deref(), Some("Piano"));
    assert_eq!(timed.tracks[1].program_changes.len(), 1);
    assert_eq!(timed.tracks[1].program_changes[0].program, 1);

    let notes = &timed.tracks[1].notes;
    assert_eq!(notes.len(), 2);
    assert_eq!(notes[0].pitch, 60);
    assert_eq!(notes[0].velocity, 100);
    approx_eq(notes[0].start_ms, 0.0);
    approx_eq(notes[0].end_ms, 500.0);

    assert_eq!(notes[1].pitch, 64);
    assert_eq!(notes[1].velocity, 90);
    approx_eq(notes[1].start_ms, 500.0);
    approx_eq(notes[1].end_ms, 1500.0);
}

#[test]
fn running_status_and_note_on_velocity_zero_as_note_off() {
    // Format 0, 480 TPQ, default 120 BPM (500 ms per 480 ticks).
    let mut t0 = Vec::new();
    // Note On ch 2, pitch 60, vel 80 at tick 0
    push_vlq(&mut t0, 0);
    t0.extend_from_slice(&[0x92, 60, 80]);
    // Running status: Note On ch 2, pitch 64, vel 85 at tick 240
    push_vlq(&mut t0, 240);
    t0.extend_from_slice(&[64, 85]);
    // Running status: Note On ch 2, pitch 60, vel 0 (= Note Off) at tick 480
    push_vlq(&mut t0, 240);
    t0.extend_from_slice(&[60, 0]);
    // Running status: Note On ch 2, pitch 64, vel 0 (= Note Off) at tick 720
    push_vlq(&mut t0, 240);
    t0.extend_from_slice(&[64, 0]);
    push_vlq(&mut t0, 0);
    t0.extend_from_slice(&[0xFF, 0x2F, 0]);

    let bytes = build_smf(0, 480, &[t0]);
    let timed = TimedMidi::parse(&bytes).expect("valid format 0 midi");

    assert_eq!(timed.format, MidiFormat::SingleTrack);
    let notes = &timed.tracks[0].notes;
    assert_eq!(notes.len(), 2);

    assert_eq!(notes[0].channel, 2);
    assert_eq!(notes[0].pitch, 60);
    approx_eq(notes[0].start_ms, 0.0);
    approx_eq(notes[0].end_ms, 500.0);

    assert_eq!(notes[1].channel, 2);
    assert_eq!(notes[1].pitch, 64);
    approx_eq(notes[1].start_ms, 250.0);
    approx_eq(notes[1].end_ms, 750.0);
}

#[test]
fn sustain_pedal_cc64_extends_note_until_release() {
    let mut t0 = Vec::new();
    // Sustain down at tick 0 (CC 64 = 127)
    push_vlq(&mut t0, 0);
    t0.extend_from_slice(&[0xB0, 64, 127]);
    // Note On pitch 60 at tick 0
    push_vlq(&mut t0, 0);
    t0.extend_from_slice(&[0x90, 60, 100]);
    // Note Off pitch 60 at tick 240 (held by sustain)
    push_vlq(&mut t0, 240);
    t0.extend_from_slice(&[0x80, 60, 0]);
    // Sustain up at tick 960 (CC 64 = 0)
    push_vlq(&mut t0, 720);
    t0.extend_from_slice(&[0xB0, 64, 0]);
    push_vlq(&mut t0, 0);
    t0.extend_from_slice(&[0xFF, 0x2F, 0]);

    let bytes = build_smf(0, 480, &[t0]);
    let timed = TimedMidi::parse(&bytes).expect("valid sustain midi");

    assert_eq!(timed.tracks[0].sustain_events.len(), 2);
    assert!(timed.tracks[0].sustain_events[0].pressed);
    assert!(!timed.tracks[0].sustain_events[1].pressed);

    assert_eq!(timed.tracks[0].notes.len(), 1);
    let note = &timed.tracks[0].notes[0];
    assert_eq!(note.start_tick, 0);
    assert_eq!(note.end_tick, 960);
    approx_eq(note.start_ms, 0.0);
    approx_eq(note.end_ms, 1000.0);
}

#[test]
fn a_midi_file_dawsu_wrote_is_read_back_and_a_broken_one_is_refused() {
    let timed = TimedMidi {
        format: MidiFormat::MultiTrack,
        division: TimeDivision::TicksPerQuarter(480),
        tempo_map: TempoMap::from_changes(TimeDivision::TicksPerQuarter(480), [(0, 500_000), (480, 1_000_000)]),
        time_signatures: vec![TimedTimeSignature {
            tick: 0,
            time_ms: 0.0,
            signature: TimeSignature { numerator: 4, denominator: 4, clocks_per_click: 24, thirty_seconds_per_quarter: 8 },
        }],
        tracks: vec![TimedTrack {
            index: 0,
            name: Some("Keys".into()),
            notes: vec![
                MidiNote { channel: 0, pitch: 60, velocity: 100, start_tick: 0, end_tick: 480, start_ms: 0.0, end_ms: 500.0 },
                MidiNote { channel: 0, pitch: 64, velocity: 90, start_tick: 480, end_tick: 960, start_ms: 500.0, end_ms: 1500.0 },
            ],
            program_changes: vec![TimedProgramChange { tick: 0, time_ms: 0.0, channel: 0, program: 5 }],
            sustain_events: Vec::new(),
        }],
    };

    let bytes = timed.to_bytes();
    let reparsed = TimedMidi::parse(&bytes).expect("round-trip parse");
    assert_eq!(reparsed.tracks.len(), 2);
    assert_eq!(reparsed.tracks[1].name.as_deref(), Some("Keys"));
    assert_eq!(reparsed.tracks[1].notes.len(), 2);
    assert_eq!(reparsed.tracks[1].notes[0].pitch, 60);
    assert_eq!(reparsed.tracks[1].notes[0].velocity, 100);
    approx_eq(reparsed.tracks[1].notes[0].start_ms, 0.0);
    approx_eq(reparsed.tracks[1].notes[0].end_ms, 500.0);
    assert_eq!(reparsed.tracks[1].notes[1].pitch, 64);
    approx_eq(reparsed.tracks[1].notes[1].start_ms, 500.0);
    approx_eq(reparsed.tracks[1].notes[1].end_ms, 1500.0);

    // No MIDI file, and a kind that is not supported.
    assert_eq!(MidiFile::parse(b"NOT_MIDI"), Err(MidiError::InvalidHeader("missing MThd magic")));
    let fmt2 = build_smf(2, 480, &[]);
    assert_eq!(MidiFile::parse(&fmt2), Err(MidiError::UnsupportedFormat(2)));
}

use super::*;
use dawsu_foundation::{MidiEvent, MidiEventKind, MidiFile, MidiFormat, MidiTrack, TimeDivision, TimeSignature};

fn sample_multichannel_midi() -> TimedMidi {
    let track0 = MidiTrack {
        name: Some("Meta".into()),
        events: vec![
            MidiEvent { tick: 0, kind: MidiEventKind::SetTempo { us_per_quarter: 500_000 } },
            MidiEvent {
                tick: 0,
                kind: MidiEventKind::TimeSignature(TimeSignature { numerator: 4, denominator: 4, clocks_per_click: 24, thirty_seconds_per_quarter: 8 }),
            },
            MidiEvent { tick: 0, kind: MidiEventKind::EndOfTrack },
        ],
    };

    let track1 = MidiTrack {
        name: Some("Keys & Kit".into()),
        events: vec![
            MidiEvent { tick: 0, kind: MidiEventKind::ProgramChange { channel: 0, program: 4 } },
            MidiEvent { tick: 0, kind: MidiEventKind::NoteOn { channel: 0, pitch: 60, velocity: 100 } },
            MidiEvent { tick: 480, kind: MidiEventKind::NoteOff { channel: 0, pitch: 60, velocity: 0 } },
            MidiEvent { tick: 0, kind: MidiEventKind::NoteOn { channel: 9, pitch: 36, velocity: 120 } },
            MidiEvent { tick: 240, kind: MidiEventKind::NoteOff { channel: 9, pitch: 36, velocity: 0 } },
            MidiEvent { tick: 480, kind: MidiEventKind::EndOfTrack },
        ],
    };

    let midi = MidiFile { format: MidiFormat::MultiTrack, division: TimeDivision::TicksPerQuarter(480), tracks: vec![track0, track1] };
    TimedMidi::from_midi(&midi)
}

#[test]
fn imports_one_track_per_midi_track_and_channel_with_drum_detection() {
    let timed = sample_multichannel_midi();
    let tracks = import_midi_tracks(&timed);

    assert_eq!(tracks.len(), 2);
    assert_eq!(tracks[0].channel, 0);
    assert!(!tracks[0].is_drum);
    assert_eq!(tracks[0].instrument.program, Some(4));
    assert_eq!(tracks[0].name, "Keys & Kit (Ch 1)");
    assert_eq!(tracks[0].notes.len(), 1);
    assert_eq!(tracks[0].notes[0].pitch, 60);

    assert_eq!(tracks[1].channel, 9);
    assert!(tracks[1].is_drum);
    assert!(tracks[1].instrument.is_drum);
    assert_eq!(tracks[1].name, "Keys & Kit (Ch 10)");
    assert_eq!(tracks[1].notes.len(), 1);
    assert_eq!(tracks[1].notes[0].pitch, 36);
}

#[test]
fn importing_same_midi_twice_gives_equal_tracks() {
    let timed = sample_multichannel_midi();
    let first = import_midi_tracks(&timed);
    let second = import_midi_tracks(&timed);
    assert_eq!(first, second);
}

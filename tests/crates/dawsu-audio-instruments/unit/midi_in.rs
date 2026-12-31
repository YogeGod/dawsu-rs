use super::*;

#[test]
fn decodes_note_on() {
    assert_eq!(decode_midi_bytes(&[0x99, 36, 110]), Some(MidiInputEvent::NoteOn { channel: 9, pitch: 36, velocity: 110 }));
}

#[test]
fn normalizes_note_on_velocity_zero_to_note_off() {
    assert_eq!(decode_midi_bytes(&[0x90, 60, 0]), Some(MidiInputEvent::NoteOff { channel: 0, pitch: 60 }));
}

#[test]
fn decodes_note_off() {
    assert_eq!(decode_midi_bytes(&[0x82, 48, 64]), Some(MidiInputEvent::NoteOff { channel: 2, pitch: 48 }));
}

#[test]
fn decodes_control_change() {
    assert_eq!(decode_midi_bytes(&[0xB0, 64, 127]), Some(MidiInputEvent::ControlChange { channel: 0, controller: 64, value: 127 }));
}

#[test]
fn decodes_pitch_bend() {
    // Center (0x2000 = 8192 -> 0)
    assert_eq!(decode_midi_bytes(&[0xE0, 0x00, 0x40]), Some(MidiInputEvent::PitchBend { channel: 0, value: 0 }));
    // Minimum (0x0000 -> -8192)
    assert_eq!(decode_midi_bytes(&[0xE3, 0x00, 0x00]), Some(MidiInputEvent::PitchBend { channel: 3, value: -8192 }));
    // Maximum (0x3FFF = 16383 -> +8191)
    assert_eq!(decode_midi_bytes(&[0xE1, 0x7F, 0x7F]), Some(MidiInputEvent::PitchBend { channel: 1, value: 8191 }));
}

#[test]
fn rejects_malformed_or_short_bytes() {
    assert_eq!(decode_midi_bytes(&[]), None);
    assert_eq!(decode_midi_bytes(&[0x90]), None);
    assert_eq!(decode_midi_bytes(&[0x90, 60]), None);
    assert_eq!(decode_midi_bytes(&[0x80, 60]), None);
    assert_eq!(decode_midi_bytes(&[0xB0, 64]), None);
    assert_eq!(decode_midi_bytes(&[0xE0, 0x00]), None);
    // Data byte without status
    assert_eq!(decode_midi_bytes(&[0x40, 0x3C, 0x64]), None);
    // System / realtime / unsupported channel messages
    assert_eq!(decode_midi_bytes(&[0xF8]), None);
    assert_eq!(decode_midi_bytes(&[0xF0, 0x7E, 0xF7]), None);
    assert_eq!(decode_midi_bytes(&[0xC0, 1]), None);
}

#[test]
fn list_midi_input_ports_is_safe_on_any_machine() {
    let ports = list_midi_input_ports();
    // Should never panic; every returned name is a valid UTF-8 String.
    let _count = ports.len();
}

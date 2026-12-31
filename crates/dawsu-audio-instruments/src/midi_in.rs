//! Cross-platform live MIDI hardware input via `midir` (WinMM, CoreMIDI, ALSA).
//!
//! Domain-free: decodes raw MIDI 1.0 channel voice bytes into [`MidiInputEvent`]
//! and manages port enumeration and live connections via [`MidiInputRouter`].

use serde::{Deserialize, Serialize};
use std::sync::mpsc;
use std::time::Instant;

/// A decoded live MIDI 1.0 channel voice event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MidiInputEvent {
    NoteOn {
        channel: u8,
        pitch: u8,
        velocity: u8,
    },
    NoteOff {
        channel: u8,
        pitch: u8,
    },
    ControlChange {
        channel: u8,
        controller: u8,
        value: u8,
    },
    /// Signed 14-bit pitch bend value in `-8192..=8191` (`0` is center).
    PitchBend {
        channel: u8,
        value: i16,
    },
}

/// A decoded MIDI event paired with its monotonic capture timestamp (`Instant::now()`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimestampedMidiEvent {
    pub received_at: Instant,
    pub event: MidiInputEvent,
}

/// Decodes a raw MIDI 1.0 message into a [`MidiInputEvent`].
///
/// Normalizes `NoteOn` with velocity `0` into [`MidiInputEvent::NoteOff`].
/// Returns `None` for malformed, truncated, or unsupported messages (e.g. SysEx, clock).
pub fn decode_midi_bytes(msg: &[u8]) -> Option<MidiInputEvent> {
    let status = *msg.first()?;
    if !(0x80..0xF0).contains(&status) {
        return None;
    }
    let kind = status & 0xF0;
    let channel = status & 0x0F;
    match kind {
        0x80 => {
            if msg.len() < 3 {
                return None;
            }
            Some(MidiInputEvent::NoteOff { channel, pitch: msg[1] & 0x7F })
        }
        0x90 => {
            if msg.len() < 3 {
                return None;
            }
            let pitch = msg[1] & 0x7F;
            let velocity = msg[2] & 0x7F;
            if velocity == 0 { Some(MidiInputEvent::NoteOff { channel, pitch }) } else { Some(MidiInputEvent::NoteOn { channel, pitch, velocity }) }
        }
        0xB0 => {
            if msg.len() < 3 {
                return None;
            }
            Some(MidiInputEvent::ControlChange { channel, controller: msg[1] & 0x7F, value: msg[2] & 0x7F })
        }
        0xE0 => {
            if msg.len() < 3 {
                return None;
            }
            let lsb = (msg[1] & 0x7F) as i16;
            let msb = (msg[2] & 0x7F) as i16;
            let raw = lsb | (msb << 7);
            Some(MidiInputEvent::PitchBend { channel, value: raw - 8192 })
        }
        _ => None,
    }
}

/// Returns the names of all currently available MIDI input ports.
///
/// Returns an empty `Vec` gracefully if no MIDI backend or devices are available.
pub fn list_midi_input_ports() -> Vec<String> {
    let Ok(midi_in) = midir::MidiInput::new("dawsu-scan") else {
        return Vec::new();
    };
    midi_in.ports().iter().filter_map(|port| midi_in.port_name(port).ok()).collect()
}

/// Manages one or more live MIDI input connections and forwards decoded events.
///
/// All open connections are closed automatically when dropped.
#[derive(Default)]
pub struct MidiInputRouter {
    connections: Vec<midir::MidiInputConnection<()>>,
}

impl MidiInputRouter {
    /// Creates an empty router with no active connections.
    pub fn new() -> Self {
        Self { connections: Vec::new() }
    }

    /// Number of currently open MIDI input connections.
    pub fn connected_count(&self) -> usize {
        self.connections.len()
    }

    /// Closes all active MIDI input connections.
    pub fn disconnect_all(&mut self) {
        self.connections.clear();
    }

    /// Connects to a specific MIDI input port by name and forwards decoded events with arrival
    /// timestamps (`Instant::now()`) to `callback`.
    pub fn connect_port_timestamped<F>(&mut self, port_name: &str, callback: F) -> Result<(), String>
    where
        F: Fn(TimestampedMidiEvent) + Send + 'static,
    {
        let midi_in = midir::MidiInput::new("dawsu-in").map_err(|e| format!("Could not initialize MIDI input: {e}"))?;
        let ports = midi_in.ports();
        let port = ports
            .iter()
            .find(|p| midi_in.port_name(p).ok().as_deref() == Some(port_name))
            .ok_or_else(|| format!("MIDI input port \"{port_name}\" not found."))?;
        let connection = midi_in
            .connect(
                port,
                "dawsu-midi-in",
                move |_stamp, message, _| {
                    let received_at = Instant::now();
                    if let Some(event) = decode_midi_bytes(message) {
                        callback(TimestampedMidiEvent { received_at, event });
                    }
                },
                (),
            )
            .map_err(|e| format!("Could not connect to MIDI port \"{port_name}\": {e}"))?;
        self.connections.push(connection);
        Ok(())
    }

    /// Connects to a specific MIDI input port and sends decoded timestamped events to `tx`.
    pub fn connect_port_timestamped_channel(&mut self, port_name: &str, tx: mpsc::Sender<TimestampedMidiEvent>) -> Result<(), String> {
        self.connect_port_timestamped(port_name, move |ev| {
            let _ = tx.send(ev);
        })
    }
}

impl Drop for MidiInputRouter {
    fn drop(&mut self) {
        self.disconnect_all();
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-audio-instruments/unit/midi_in.rs"]
mod tests;

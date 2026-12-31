use super::{MidiEvent, MidiEventKind, MidiFile, MidiFormat, MidiTrack, TimeDivision, TimedMidi};

fn write_vlq(out: &mut Vec<u8>, mut value: u64) {
    let mut buf = [0u8; 8];
    let mut n = 0;
    buf[n] = (value & 0x7F) as u8;
    n += 1;
    value >>= 7;
    while value > 0 {
        buf[n] = ((value & 0x7F) as u8) | 0x80;
        n += 1;
        value >>= 7;
    }
    for i in (0..n).rev() {
        out.push(buf[i]);
    }
}

fn encode_track(track: &MidiTrack) -> Vec<u8> {
    let mut events: Vec<(u64, usize, &MidiEventKind)> =
        track.events.iter().enumerate().filter(|(_, e)| !matches!(e.kind, MidiEventKind::EndOfTrack)).map(|(i, e)| (e.tick, i, &e.kind)).collect();
    events.sort_by_key(|(tick, idx, _)| (*tick, *idx));

    let mut body = Vec::new();
    let mut last_tick = 0u64;

    // Emit TrackName at tick 0 if set and not already present as an event.
    let has_track_name = events.iter().any(|(_, _, k)| matches!(k, MidiEventKind::TrackName(_)));
    if !has_track_name && let Some(name) = &track.name {
        let bytes = name.as_bytes();
        let len = bytes.len().min(u32::MAX as usize);
        write_vlq(&mut body, 0);
        body.extend_from_slice(&[0xFF, 0x03]);
        write_vlq(&mut body, len as u64);
        body.extend_from_slice(&bytes[..len]);
    }

    for (tick, _, kind) in events {
        let delta = tick.saturating_sub(last_tick);
        last_tick = tick;
        write_vlq(&mut body, delta);
        match kind {
            MidiEventKind::NoteOff { channel, pitch, velocity } => {
                body.push(0x80 | (channel & 0x0F));
                body.push(pitch & 0x7F);
                body.push(velocity & 0x7F);
            }
            MidiEventKind::NoteOn { channel, pitch, velocity } => {
                body.push(0x90 | (channel & 0x0F));
                body.push(pitch & 0x7F);
                body.push(velocity & 0x7F);
            }
            MidiEventKind::PolyPressure { channel, pitch, pressure } => {
                body.push(0xA0 | (channel & 0x0F));
                body.push(pitch & 0x7F);
                body.push(pressure & 0x7F);
            }
            MidiEventKind::ControlChange { channel, controller, value } => {
                body.push(0xB0 | (channel & 0x0F));
                body.push(controller & 0x7F);
                body.push(value & 0x7F);
            }
            MidiEventKind::ProgramChange { channel, program } => {
                body.push(0xC0 | (channel & 0x0F));
                body.push(program & 0x7F);
            }
            MidiEventKind::ChannelPressure { channel, pressure } => {
                body.push(0xD0 | (channel & 0x0F));
                body.push(pressure & 0x7F);
            }
            MidiEventKind::PitchBend { channel, value } => {
                let v = value & 0x3FFF;
                body.push(0xE0 | (channel & 0x0F));
                body.push((v & 0x7F) as u8);
                body.push(((v >> 7) & 0x7F) as u8);
            }
            MidiEventKind::TrackName(name) => {
                let bytes = name.as_bytes();
                body.extend_from_slice(&[0xFF, 0x03]);
                write_vlq(&mut body, bytes.len() as u64);
                body.extend_from_slice(bytes);
            }
            MidiEventKind::SetTempo { us_per_quarter } => {
                let b = us_per_quarter.to_be_bytes();
                body.extend_from_slice(&[0xFF, 0x51, 0x03, b[1], b[2], b[3]]);
            }
            MidiEventKind::TimeSignature(sig) => {
                let dd = (sig.denominator.max(1) as f64).log2().round().clamp(0.0, 255.0) as u8;
                body.extend_from_slice(&[0xFF, 0x58, 0x04, sig.numerator, dd, sig.clocks_per_click, sig.thirty_seconds_per_quarter]);
            }
            MidiEventKind::EndOfTrack => {}
            MidiEventKind::SysEx(data) => {
                body.push(0xF0);
                write_vlq(&mut body, data.len() as u64);
                body.extend_from_slice(data);
            }
            MidiEventKind::Meta { meta_type, data } => {
                body.push(0xFF);
                body.push(*meta_type);
                write_vlq(&mut body, data.len() as u64);
                body.extend_from_slice(data);
            }
        }
    }

    // End of Track
    write_vlq(&mut body, 0);
    body.extend_from_slice(&[0xFF, 0x2F, 0x00]);
    body
}

impl MidiFile {
    /// Encodes this [`MidiFile`] into Standard MIDI File bytes.
    pub fn to_bytes(&self) -> Vec<u8> {
        let format_raw: u16 = match self.format {
            MidiFormat::SingleTrack => 0,
            MidiFormat::MultiTrack => 1,
        };
        let division_raw: u16 = match self.division {
            TimeDivision::TicksPerQuarter(ppq) => ppq & 0x7FFF,
            TimeDivision::Smpte { fps, ticks_per_frame } => {
                let signed_fps = -(fps as i8) as u8;
                ((signed_fps as u16) << 8) | (ticks_per_frame as u16)
            }
        };
        let mut out = Vec::new();
        out.extend_from_slice(b"MThd");
        out.extend_from_slice(&6u32.to_be_bytes());
        out.extend_from_slice(&format_raw.to_be_bytes());
        out.extend_from_slice(&(self.tracks.len() as u16).to_be_bytes());
        out.extend_from_slice(&division_raw.to_be_bytes());
        for track in &self.tracks {
            let chunk = encode_track(track);
            out.extend_from_slice(b"MTrk");
            out.extend_from_slice(&(chunk.len() as u32).to_be_bytes());
            out.extend_from_slice(&chunk);
        }
        out
    }
}

impl TimedMidi {
    /// Converts this millisecond-timed MIDI back into a Standard MIDI File.
    pub fn to_midi(&self) -> MidiFile {
        let mut tracks = Vec::with_capacity(self.tracks.len() + 1);
        let mut tempo_events = Vec::new();
        for tc in self.tempo_map.changes() {
            tempo_events.push(MidiEvent { tick: tc.tick, kind: MidiEventKind::SetTempo { us_per_quarter: tc.us_per_quarter } });
        }
        for ts in &self.time_signatures {
            tempo_events.push(MidiEvent { tick: ts.tick, kind: MidiEventKind::TimeSignature(ts.signature) });
        }
        tracks.push(MidiTrack { name: Some("Tempo".into()), events: tempo_events });

        for t in &self.tracks {
            if t.notes.is_empty() && t.program_changes.is_empty() && t.sustain_events.is_empty() {
                continue;
            }
            let mut events = Vec::new();
            for pc in &t.program_changes {
                events.push(MidiEvent {
                    tick: self.tempo_map.ms_to_tick(pc.time_ms).round().max(0.0) as u64,
                    kind: MidiEventKind::ProgramChange { channel: pc.channel, program: pc.program },
                });
            }
            for note in &t.notes {
                let start_tick = self.tempo_map.ms_to_tick(note.start_ms).round().max(0.0) as u64;
                let end_tick = self.tempo_map.ms_to_tick(note.end_ms).round().max(start_tick as f64 + 1.0) as u64;
                events.push(MidiEvent {
                    tick: start_tick,
                    kind: MidiEventKind::NoteOn { channel: note.channel, pitch: note.pitch, velocity: note.velocity.clamp(1, 127) },
                });
                events.push(MidiEvent { tick: end_tick, kind: MidiEventKind::NoteOff { channel: note.channel, pitch: note.pitch, velocity: 0 } });
            }
            tracks.push(MidiTrack { name: t.name.clone(), events });
        }

        MidiFile { format: MidiFormat::MultiTrack, division: self.division, tracks }
    }

    /// Encodes this [`TimedMidi`] directly into Standard MIDI File bytes.
    pub fn to_bytes(&self) -> Vec<u8> {
        self.to_midi().to_bytes()
    }
}

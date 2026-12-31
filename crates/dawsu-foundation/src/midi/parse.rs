use super::{MidiError, MidiEvent, MidiEventKind, MidiFile, MidiFormat, MidiTrack, TimeDivision, TimeSignature};

impl MidiFile {
    /// Parses a Standard MIDI File (Format 0 or Format 1) from raw bytes.
    pub fn parse(bytes: &[u8]) -> Result<Self, MidiError> {
        let mut cursor = Cursor::new(bytes);

        let header_magic = cursor.read_bytes(4)?;
        if header_magic != b"MThd" {
            return Err(MidiError::InvalidHeader("missing MThd magic"));
        }
        let header_len = cursor.read_u32_be()? as usize;
        if header_len < 6 {
            return Err(MidiError::InvalidHeader("header length shorter than 6 bytes"));
        }
        let format_raw = cursor.read_u16_be()?;
        let format = match format_raw {
            0 => MidiFormat::SingleTrack,
            1 => MidiFormat::MultiTrack,
            other => return Err(MidiError::UnsupportedFormat(other)),
        };
        let declared_tracks = cursor.read_u16_be()? as usize;
        let division_raw = cursor.read_u16_be()?;
        let division = if (division_raw & 0x8000) == 0 {
            let tpq = division_raw & 0x7FFF;
            if tpq == 0 {
                return Err(MidiError::InvalidHeader("ticks per quarter note cannot be zero"));
            }
            TimeDivision::TicksPerQuarter(tpq)
        } else {
            let fps_signed = ((division_raw >> 8) as u8) as i8;
            let fps = fps_signed.unsigned_abs();
            let ticks_per_frame = (division_raw & 0x00FF) as u8;
            if fps == 0 || ticks_per_frame == 0 {
                return Err(MidiError::InvalidHeader("SMPTE fps and ticks per frame must be non-zero"));
            }
            TimeDivision::Smpte { fps, ticks_per_frame }
        };

        if header_len > 6 {
            cursor.skip(header_len - 6)?;
        }

        let mut tracks = Vec::with_capacity(declared_tracks);
        while tracks.len() < declared_tracks && !cursor.is_eof() {
            let chunk_id = cursor.read_bytes(4)?;
            let chunk_len = cursor.read_u32_be()? as usize;
            let chunk_data = cursor.read_bytes(chunk_len).map_err(|_| MidiError::TruncatedTrack { track: tracks.len() })?;
            if chunk_id != b"MTrk" {
                continue;
            }
            let track = parse_track(chunk_data)?;
            tracks.push(track);
        }

        if tracks.len() < declared_tracks {
            return Err(MidiError::TruncatedTrack { track: tracks.len() });
        }

        Ok(MidiFile { format, division, tracks })
    }
}

fn parse_track(bytes: &[u8]) -> Result<MidiTrack, MidiError> {
    let mut cursor = Cursor::new(bytes);
    let mut events = Vec::new();
    let mut name: Option<String> = None;
    let mut tick: u64 = 0;
    let mut running_status: Option<u8> = None;

    while !cursor.is_eof() {
        let delta = cursor.read_vlq()?;
        tick = tick.saturating_add(delta as u64);

        let peek = cursor.peek_u8()?;
        let status = if peek >= 0x80 {
            let b = cursor.read_u8()?;
            if b < 0xF0 {
                running_status = Some(b);
            } else {
                running_status = None;
            }
            b
        } else {
            running_status.ok_or(MidiError::MissingRunningStatus { offset: cursor.pos })?
        };

        let kind = match status & 0xF0 {
            0x80 => {
                let pitch = cursor.read_u8()? & 0x7F;
                let velocity = cursor.read_u8()? & 0x7F;
                MidiEventKind::NoteOff { channel: status & 0x0F, pitch, velocity }
            }
            0x90 => {
                let pitch = cursor.read_u8()? & 0x7F;
                let velocity = cursor.read_u8()? & 0x7F;
                MidiEventKind::NoteOn { channel: status & 0x0F, pitch, velocity }
            }
            0xA0 => {
                let pitch = cursor.read_u8()? & 0x7F;
                let pressure = cursor.read_u8()? & 0x7F;
                MidiEventKind::PolyPressure { channel: status & 0x0F, pitch, pressure }
            }
            0xB0 => {
                let controller = cursor.read_u8()? & 0x7F;
                let value = cursor.read_u8()? & 0x7F;
                MidiEventKind::ControlChange { channel: status & 0x0F, controller, value }
            }
            0xC0 => {
                let program = cursor.read_u8()? & 0x7F;
                MidiEventKind::ProgramChange { channel: status & 0x0F, program }
            }
            0xD0 => {
                let pressure = cursor.read_u8()? & 0x7F;
                MidiEventKind::ChannelPressure { channel: status & 0x0F, pressure }
            }
            0xE0 => {
                let lsb = (cursor.read_u8()? & 0x7F) as u16;
                let msb = (cursor.read_u8()? & 0x7F) as u16;
                MidiEventKind::PitchBend { channel: status & 0x0F, value: lsb | (msb << 7) }
            }
            0xF0 => match status {
                0xF0 | 0xF7 => {
                    let len = cursor.read_vlq()? as usize;
                    let data = cursor.read_bytes(len)?.to_vec();
                    MidiEventKind::SysEx(data)
                }
                0xFF => {
                    let meta_type = cursor.read_u8()?;
                    let len = cursor.read_vlq()? as usize;
                    let data = cursor.read_bytes(len)?;
                    match meta_type {
                        0x03 => {
                            let s = String::from_utf8_lossy(data).into_owned();
                            if name.is_none() {
                                name = Some(s.clone());
                            }
                            MidiEventKind::TrackName(s)
                        }
                        0x2F => MidiEventKind::EndOfTrack,
                        0x51 if data.len() == 3 => {
                            let us = ((data[0] as u32) << 16) | ((data[1] as u32) << 8) | (data[2] as u32);
                            MidiEventKind::SetTempo { us_per_quarter: us.max(1) }
                        }
                        0x58 if data.len() == 4 => {
                            let denom_shift = data[1].min(15);
                            MidiEventKind::TimeSignature(TimeSignature {
                                numerator: data[0],
                                denominator: 1u16 << denom_shift,
                                clocks_per_click: data[2],
                                thirty_seconds_per_quarter: data[3],
                            })
                        }
                        _ => MidiEventKind::Meta { meta_type, data: data.to_vec() },
                    }
                }
                _ => return Err(MidiError::InvalidStatus { status, offset: cursor.pos.saturating_sub(1) }),
            },
            _ => return Err(MidiError::InvalidStatus { status, offset: cursor.pos.saturating_sub(1) }),
        };

        let is_eot = matches!(kind, MidiEventKind::EndOfTrack);
        events.push(MidiEvent { tick, kind });
        if is_eot {
            break;
        }
    }

    Ok(MidiTrack { name, events })
}

struct Cursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn is_eof(&self) -> bool {
        self.pos >= self.bytes.len()
    }

    fn peek_u8(&self) -> Result<u8, MidiError> {
        self.bytes.get(self.pos).copied().ok_or(MidiError::UnexpectedEof)
    }

    fn read_u8(&mut self) -> Result<u8, MidiError> {
        let b = self.peek_u8()?;
        self.pos += 1;
        Ok(b)
    }

    fn read_bytes(&mut self, len: usize) -> Result<&'a [u8], MidiError> {
        let end = self.pos.checked_add(len).ok_or(MidiError::UnexpectedEof)?;
        if end > self.bytes.len() {
            return Err(MidiError::UnexpectedEof);
        }
        let slice = &self.bytes[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn skip(&mut self, len: usize) -> Result<(), MidiError> {
        let _ = self.read_bytes(len)?;
        Ok(())
    }

    fn read_u16_be(&mut self) -> Result<u16, MidiError> {
        let b = self.read_bytes(2)?;
        Ok(u16::from_be_bytes([b[0], b[1]]))
    }

    fn read_u32_be(&mut self) -> Result<u32, MidiError> {
        let b = self.read_bytes(4)?;
        Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn read_vlq(&mut self) -> Result<u32, MidiError> {
        let mut value: u32 = 0;
        for _ in 0..4 {
            let b = self.read_u8()?;
            value = (value << 7) | ((b & 0x7F) as u32);
            if (b & 0x80) == 0 {
                return Ok(value);
            }
        }
        Err(MidiError::InvalidVariableLength)
    }
}

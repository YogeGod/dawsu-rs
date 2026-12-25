//! Small domain-free building blocks: safe file writes, the time-ordered list,
//! time types, the shared sample vocabulary, the cue and the FFT.
//!
//! This crate uses the Rust standard library only and references no other dawsu crate
//! (foundation invariants 1 and 2).

pub mod cue;
pub mod digest;
pub mod drum_kind;
pub mod error;
pub mod fft;
pub mod midi;
pub mod path;
pub mod safe_write;
pub mod samples;
pub mod time;
pub mod time_list;

pub use cue::Cue;
pub use error::Error;
pub use midi::{
    MidiError, MidiEvent, MidiEventKind, MidiFile, MidiFormat, MidiNote, MidiTrack, TempoChange, TempoMap, TimeDivision, TimeSignature, TimedMidi,
    TimedProgramChange, TimedSustainEvent, TimedTimeSignature, TimedTrack,
};
pub use path::display_path;
pub use samples::{CustomIndex, Hitsound, SampleIdentity, SampleSet, SliderSound, Sound};
pub use time::{NoteTicks, SongTime};
pub use time_list::{TimeOrderedList, Timed};

/// Case-insensitive natural string comparison (`"Map 2"` < `"Map 10"`).
pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let (mut ia, mut ib) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (ia.peek().copied(), ib.peek().copied()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (Some(ca), Some(cb)) if ca.is_ascii_digit() && cb.is_ascii_digit() => {
                let take_num = |it: &mut std::iter::Peekable<std::str::Chars<'_>>| -> u128 {
                    let mut n = 0u128;
                    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
                        it.next();
                        n = n.saturating_mul(10).saturating_add(u128::from(c as u8 - b'0'));
                    }
                    n
                };
                let ord = take_num(&mut ia).cmp(&take_num(&mut ib));
                if ord != std::cmp::Ordering::Equal {
                    return ord;
                }
            }
            (Some(ca), Some(cb)) => {
                ia.next();
                ib.next();
                let ord = ca.to_ascii_lowercase().cmp(&cb.to_ascii_lowercase());
                if ord != std::cmp::Ordering::Equal {
                    return ord;
                }
            }
        }
    }
}

#[cfg(test)]
mod natural_cmp_tests {
    use super::natural_cmp;
    use std::cmp::Ordering;

    #[test]
    fn natural_cmp_orders_numeric_suffixes_naturally() {
        assert_eq!(natural_cmp("Custom Drum Map 2", "Custom Drum Map 10"), Ordering::Less);
        assert_eq!(natural_cmp("drum-hitclap2.wav", "drum-hitclap11.wav"), Ordering::Less);
        assert_eq!(natural_cmp("Map 10", "map 2"), Ordering::Greater);
        assert_eq!(natural_cmp("Snare", "snare"), Ordering::Equal);
    }
}

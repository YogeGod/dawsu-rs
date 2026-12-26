//! The cue (Responsibility 9): a plain playback instruction. It holds no lane, hit, note or
//! map (invariant 9), so the audio engine can play it knowing only this crate.

use crate::{SampleIdentity, SongTime};

/// Play `sample` at `time` with the final `gain`, looping until `loop_end` if set.
#[derive(Debug, Clone, PartialEq)]
pub struct Cue {
    time: SongTime,
    sample: SampleIdentity,
    gain: f64,
    loop_end: Option<SongTime>,
    sides: [f32; 2],
}

impl Cue {
    pub fn new(time: SongTime, sample: SampleIdentity, gain: f64, loop_end: Option<SongTime>) -> Cue {
        Cue { time, sample, gain, loop_end, sides: [1.0, 1.0] }
    }

    /// The gain of the left and the right side, on top of [`Cue::gain`].
    pub fn with_sides(mut self, sides: [f32; 2]) -> Self {
        self.sides = sides;
        self
    }

    pub fn sides(&self) -> [f32; 2] {
        self.sides
    }

    pub fn time(&self) -> SongTime {
        self.time
    }

    pub fn sample(&self) -> &SampleIdentity {
        &self.sample
    }

    pub fn gain(&self) -> f64 {
        self.gain
    }

    pub fn loop_end(&self) -> Option<SongTime> {
        self.loop_end
    }
}

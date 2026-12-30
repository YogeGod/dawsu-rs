//! Finds the beat of a song from its sound alone: samples in, red lines out.
//!
//! All times are sound time, in milliseconds from the first sample.

mod analysis;
pub mod meter;
pub mod retime;
pub mod sheet;

use analysis::Audio;
use serde::{Deserialize, Serialize};

/// The error of [`analyze`] when the caller asked it to stop. Every other error is a refusal.
pub const CANCELLED: &str = "Cancelled";

/// One red line. The first line also counts backwards. Each line starts a new bar unless `omit_first_bar`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub time_ms: f64,
    /// Length of one beat, always positive.
    pub beat_ms: f64,
    /// Beats per bar.
    pub meter: u8,
    pub omit_first_bar: bool,
}

impl Line {
    pub fn new(time_ms: f64, beat_ms: f64, meter: u8) -> Self {
        Self { time_ms, beat_ms, meter, omit_first_bar: false }
    }

    pub fn bpm(&self) -> f64 {
        60_000.0 / self.beat_ms
    }
}

/// The start of a sound, usually a drum.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Attack {
    pub time_ms: f64,
    pub strength: f64,
}

/// Frequency range with the strongest rise at a sound's start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttackBand {
    Low,
    Mid,
    High,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AttackColor {
    pub band: AttackBand,
    /// Display emphasis from 0 to 1.
    pub intensity: f32,
}

/// How close the call was between `start_ms` and `end_ms`: what the best answer loses there with
/// another count, and with the same count on another beat. These are not probabilities.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Margin {
    pub start_ms: f64,
    pub end_ms: f64,
    pub count: f64,
    pub phase: f64,
}

/// What [`analyze`] found. `lines` is empty when the song has no beat it can follow.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Analysis {
    pub lines: Vec<Line>,
    pub attacks: Vec<Attack>,
    /// Original mix, one per attack in the same order.
    pub attack_colors: Vec<AttackColor>,
    pub margins: Vec<Margin>,
    /// The pulse before the count and the bars were decided.
    pub pulse: Vec<Line>,
}

/// Times a song. `samples` holds interleaved frames of `channels` values.
///
/// `progress` gets rising values from 0 to 1. Without a beat the answer is `Ok` with empty lines.
///
/// # Errors
/// [`CANCELLED`] once `cancel` returns true, otherwise a sentence that says why the sound was refused.
pub fn analyze(samples: &[f32], channels: usize, rate: u32, cancel: &dyn Fn() -> bool, progress: &dyn Fn(f32)) -> Result<Analysis, String> {
    if channels == 0 || !samples.len().is_multiple_of(channels) {
        return Err("The sound has incomplete frames.".to_owned());
    }
    if samples.is_empty() {
        return Err("The song contains no sound.".to_owned());
    }
    if !(8_000..=384_000).contains(&rate) {
        return Err(format!("A sample rate of {rate} Hz is not supported."));
    }
    if !samples.iter().all(|x| x.is_finite()) {
        return Err("The sound contains broken values.".to_owned());
    }
    analysis::run(Audio { samples, channels, rate }, cancel, progress)
}

#[cfg(test)]
mod tests;

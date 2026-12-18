//! The Song row's vertical waveform zoom (R-SONG-WAVE-CUBASE): an amplitude gain from 0.25x to
//! 8x, so a very loud song can be zoomed out and a quiet one zoomed in. Saved per map in the
//! session settings (`wave_gain`). A listening aid only: it never changes the audio or the hits.

use crate::Application;

/// The smallest vertical zoom (a quarter of the height).
pub const MIN: f32 = 0.25;
/// The largest vertical zoom.
pub const MAX: f32 = 8.0;
/// One wheel notch or one button step multiplies the zoom by this (four notches double it).
pub const STEP: f32 = 1.189_207_1;

/// The zoom kept within 0.25x to 8x; a non-finite value is 1x.
pub fn clamp(gain: f32) -> f32 {
    if gain.is_finite() { gain.clamp(MIN, MAX) } else { 1.0 }
}

/// The zoom after `notches` steps (positive: taller, negative: flatter), clamped. A zoom within
/// 1 % of 1x snaps to exactly 1x, so stepping back always lands on the default.
pub fn stepped(gain: f32, notches: i32) -> f32 {
    let next = clamp(clamp(gain) * STEP.powi(notches));
    if (next - 1.0).abs() < 0.01 { 1.0 } else { next }
}

/// What the session settings save: nothing at the default 1x, so older projects stay unchanged.
pub(crate) fn saved(gain: f32) -> Option<f32> {
    let gain = clamp(gain);
    ((gain - 1.0).abs() > f32::EPSILON).then_some(gain)
}

/// The zoom as a short label, for example `2.0x` or `0.50x`.
pub fn label(gain: f32) -> String {
    let gain = clamp(gain);
    if gain < 1.0 { format!("{gain:.2}x") } else { format!("{gain:.1}x") }
}

impl Application {
    /// The Song row's vertical waveform zoom (1x by default).
    pub fn wave_gain(&self) -> f32 {
        self.editor_view.wave_gain
    }

    /// Sets the vertical waveform zoom, clamped to 0.25x-8x. It is saved with the map's session.
    pub fn set_wave_gain(&mut self, gain: f32) {
        let gain = clamp(gain);
        if (gain - self.editor_view.wave_gain).abs() > f32::EPSILON {
            self.editor_view.wave_gain = gain;
            self.bump_view_revision();
        }
    }

    /// Steps the vertical waveform zoom by `notches` (Ctrl+Alt+wheel, or the - and + buttons).
    pub fn step_wave_gain(&mut self, notches: i32) {
        self.set_wave_gain(stepped(self.editor_view.wave_gain, notches));
    }
}

#[cfg(test)]
mod tests;

//! A trigger shortens the source itself, independent of transport speed and ring limits.
use crate::ScheduledSound;

/// Only complete source frames before the trigger fit.
pub fn frames(after_ms: f64, rate: u32) -> usize {
    (after_ms * f64::from(rate) / 1000.).floor() as usize
}

/// Linear 12 ms release, compressed into the available interval for very short hits.
pub fn gain(frame: usize, end: usize, rate: u32) -> f32 {
    let fade = ((u64::from(rate) * 12 + 500) / 1000) as usize;
    let span = fade.min(end).saturating_sub(1).max(1);
    end.saturating_sub(frame.saturating_add(1)).min(span) as f32 / span as f32
}

impl ScheduledSound {
    /// Source length after the authored edit. Song-time ring eviction is separate.
    pub fn source_frames(&self) -> usize {
        let natural = self.clip.samples.len() / self.clip.channels.max(1);
        self.shape.choke_frames.unwrap_or(natural).min(natural)
    }

    pub(crate) fn sample(&self, frame: f64, side: usize) -> f32 {
        let Some(end) = self.shape.choke_frames.filter(|&end| end < self.clip.samples.len() / self.clip.channels.max(1)) else {
            return self.clip.sample(frame, side);
        };
        // Apply the release to both source taps before resampling, exactly like a baked WAV.
        self.clip.sample_with(frame, side, |i, x| if x.is_finite() { x * gain(i, end, self.clip.sample_rate) } else { 0. })
    }
}

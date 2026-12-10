//! Phase D2 pitch-transpose and pitch-preserving time-stretch stage.

use crate::resample::SampleEditError;
use dawsu_audio::{AudioClip, pitch_time_stretch_clip};

/// Maximum duration allowed after time stretching or layering (seconds).
pub const MAX_STRETCHED_DURATION_SECS: f64 = 60.0;

/// Applies independent pitch shift (`semitones + cents / 100`) and time stretch (`stretch_ratio`).
/// Identity bypasses without allocating or touching samples when pitch == 0 and stretch == 1.0.
pub fn apply_pitch_and_time(clip: AudioClip, semitones: f32, cents: f32, stretch_ratio: f32) -> Result<AudioClip, SampleEditError> {
    let total_semitones = (semitones + cents / 100.0).clamp(-24.0, 24.0);
    let ratio = stretch_ratio.clamp(0.25, 4.0);
    if total_semitones.abs() < 1e-4 && (ratio - 1.0).abs() < 1e-4 {
        return Ok(clip);
    }
    pitch_time_stretch_clip(&clip, total_semitones, ratio, MAX_STRETCHED_DURATION_SECS).map_err(SampleEditError::ProcessingFailed)
}

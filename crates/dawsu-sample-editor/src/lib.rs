//! Pure-Rust offline hitsound DSP engine for dawsu!'s built-in Sample Editor.

pub mod cleanup;
pub mod dynamics;
pub mod eq;
pub mod hit_tail;
#[cfg(test)]
#[path = "../../../tests/crates/dawsu-sample-editor/unit/hit_tail_tests.rs"]
mod hit_tail_tests;
pub mod layer;
pub mod pitch_time;
pub mod recipe;
pub mod resample;
pub mod waveform;

pub use cleanup::{
    OSU_SAFE_TRUE_PEAK_DB, PreFxSample, RenderedSample, SampleMetrics, db_to_linear, finalize_post_fx, linear_to_db, render_pre_fx, render_sample,
    render_sample_with_layer,
};
pub use dynamics::CompressorMetrics;
pub use eq::evaluate_eq_response_db;
pub use layer::LayerBlendResult;
pub use pitch_time::MAX_STRETCHED_DURATION_SECS;
pub use recipe::{EqBand, EqBandKind, FadeCurve, FilterSlope, LayerBRecipe, NormalizeMode, SampleEditRecipe, default_eq_bands};
pub use resample::{MAX_DURATION_SECS, MAX_OUTPUT_SAMPLE_RATE, PreparedClip, SampleEditError, resample_kaiser_sinc, sanitize_and_prepare};
pub use waveform::{WaveformSummary, build_waveform_summary};

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-sample-editor/unit/lib.rs"]
mod tests;

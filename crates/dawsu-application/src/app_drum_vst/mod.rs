mod bounce;
mod live;

pub use bounce::DrumVstBounceOutcome;
pub(crate) use bounce::{DrumVstProcessedSample, build_drum_vst_preview_json, decode_and_process_drum_outputs, reuse_matching_slots};

/// Filename prefix for editable virtual VST3 drum kit lanes (not written to disk until Bounce).
pub const VST_DRUM_LANE_PREFIX: &str = "vst-drum-";

#[cfg(test)]
#[path = "../../../../tests/crates/dawsu-application/unit/app_drum_vst/mod.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "../../../../tests/crates/dawsu-application/unit/app_drum_vst/mod_osu_name_tests.rs"]
mod osu_name_tests;

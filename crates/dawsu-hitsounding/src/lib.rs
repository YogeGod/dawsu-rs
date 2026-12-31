//! The Hitsound domain: the hitsound rules, lanes, hits and moments,
//! decompile, compile and the cue list.

pub mod choke;
pub mod cleanup;
pub mod colors;
pub mod compile;
mod compile_green;
pub mod compile_merges;
mod compile_skin;
pub mod copy;
pub mod cues;
pub mod decompile;
pub mod drum_kit;
pub mod drums;
mod drums_cradle;
mod drums_io;
mod drums_kind;
mod drums_kits;
mod drums_piece;
mod drums_render;
mod drums_row_defaults;
pub mod feedback_targets;
pub mod generate;
mod green_line_text;
pub mod hs;
pub mod index_packing;
pub mod integrity;
pub mod lazer;
pub mod listen;
pub mod mania_import;
pub mod model;
pub mod playfield;
pub mod ranking_criteria;
pub mod reanchor;
pub mod rules;
pub mod slider_end_mute;
pub mod sound_sets;
#[cfg(test)]
#[path = "../../../tests/crates/dawsu-hitsounding/unit/test_hits.rs"]
mod test_hits;
pub mod tick_render;
pub mod verify;
pub mod volume_envelope;
pub mod volume_group;
pub mod volume_raster;

pub use compile::{Compiled, Placement, ProblemKind, SaveProblem, compile, compile_in_range};
pub use compile_merges::{SetMergeGroup, SetMergeInfo, detect_set_merges};
pub use cues::{cue_list, cue_list_filtered, tagged_cues};
pub use decompile::{Decompiled, decompile};
pub use model::{BodyState, Hitsounds, Lane, LaneSource, Moment, MomentId, ObjectId, Place, SliderBody};
pub use reanchor::{PlaceKind, ReanchorReport, place_kind};
pub use verify::{VerificationMismatch, verify_compiled_osu, verify_envelope_preserved};

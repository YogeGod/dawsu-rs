//! Output encoding, offline mixdown, index allocation, `.osu` diffing, read-back verification,
//! and isolated Hitsound-only folder export.

mod hitsound_only;
pub mod mix_index;
pub mod mixdown;
pub mod options;
pub mod osu_diff;
pub mod rc_master;
pub mod verify;
mod vorbis;

pub use hitsound_only::{HitsoundOnlyExportResult, write_hitsound_only_directory};
pub use mixdown::MixFormat;
pub use options::{ExportChoices, ExportOptions, ExportWriteMode, OwnChoices, PreviewOrigin, SingleSampleFormat, Stale};
pub use vorbis::{encode_mix_ogg, encode_vorbis_ogg};

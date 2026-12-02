//! Output encoding and isolated Hitsound-only folder export.

mod hitsound_only;
mod vorbis;

pub use hitsound_only::{HitsoundOnlyExportResult, write_hitsound_only_directory};
pub use vorbis::{encode_mix_ogg, encode_vorbis_ogg};

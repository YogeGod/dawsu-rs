//! Audio-file metadata indexing, caching, and search for the Media Pool.

mod index;
pub mod query;

pub use index::{
    AudioCodec, AudioFileMetadata, MAX_MEDIA_POOL_FILES, MediaPoolCache,
    MediaPoolIndex, MediaPoolSnapshot, MediaSampleEntry, normalize_root_key, resolve_media_path,
};

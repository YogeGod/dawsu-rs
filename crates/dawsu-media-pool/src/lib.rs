//! Audio-file metadata indexing, caching, and search for the Media Pool.

mod index;
pub mod query;
pub mod thumbs;
pub mod tree;
mod watch;
pub mod wave;

pub use index::{
    AudioCodec, AudioFileMetadata, MAX_MEDIA_POOL_FILES, MediaPoolCache, MediaPoolIndex, MediaPoolSnapshot, MediaSampleEntry, normalize_root_key,
    resolve_media_path,
};
pub use watch::{FolderWatch, MAX_WATCHED_FOLDERS, folder_fingerprint};

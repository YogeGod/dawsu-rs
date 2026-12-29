//! The sample browser's waveform data, thumbnails and folder tree from `dawsu-media-pool`, for the
//! UI (which may not use that crate directly).

pub use dawsu_media_pool::thumbs::{MAX_THUMB_QUEUE, SampleThumb, THUMB_MAX_SECONDS, ThumbCache};
pub use dawsu_media_pool::tree::{FolderNode, folder_tree, folder_tree_with};
pub use dawsu_media_pool::wave::{AttackTimes, LEAD_SILENCE_LINEAR, PREVIEW_COLUMNS, THUMB_COLUMNS, WaveColumns, WavePixel, attack_times};
pub use dawsu_media_pool::{MAX_MEDIA_POOL_FILES, normalize_root_key};

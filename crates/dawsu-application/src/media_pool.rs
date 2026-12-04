//! Resolves Media Pool locations and import requests for the current editor session.

use crate::Application;
use dawsu_media_pool::normalize_root_key;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub use dawsu_media_pool::{
    AudioCodec, AudioFileMetadata, FolderWatch, MAX_MEDIA_POOL_FILES, MediaPoolCache,
    MediaPoolIndex, MediaPoolSnapshot, MediaSampleEntry, resolve_media_path,
};

/// Maximum persisted user custom media folders in [`crate::Preferences`].
pub const MAX_CUSTOM_MEDIA_FOLDERS: usize = 16;
/// What importing a FLAC does (P2-04 S6): osu! does not play FLAC, so it becomes a WAV file.
pub const FLAC_IMPORT_NOTICE: &str = "FLAC is converted to a WAV file on import (osu! does not play FLAC).";

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MediaLocation {
    #[default]
    Mapset,
    HitsoundLibrary,
    Custom {
        path: PathBuf,
    },
}

/// Resolves an allowlisted media root from `app`'s open mapset, configured hitsound library, or
/// persisted custom media folders.
pub fn resolve_location_root(
    app: &Application,
    location: &MediaLocation,
) -> Result<PathBuf, String> {
    match location {
        MediaLocation::Mapset => app
            .document()
            .and_then(|d| d.path.parent().map(Path::to_path_buf))
            .ok_or_else(|| "Open a difficulty first.".into()),
        MediaLocation::HitsoundLibrary => app
            .preferences()
            .hitsound_library
            .clone()
            .ok_or_else(|| "Choose a hitsound library folder first.".into()),
        MediaLocation::Custom { path } => {
            let wanted = normalize_root_key(path);
            app.preferences()
                .custom_media_folders
                .iter()
                .find(|candidate| normalize_root_key(candidate) == wanted)
                .cloned()
                .ok_or_else(|| {
                    "That custom media folder is no longer configured. Choose the sample again."
                        .into()
                })
        }
    }
}

/// Resolves a sample for `Select` (assign to lane), `+ Import` (add lane), or drag-and-drop:
/// verifies root allowlist, canonical containment, and osu! hitsound format (`WAV`/`OGG`/`MP3`).
pub fn resolve_importable_sample(
    app: &Application,
    location: &MediaLocation,
    rel_path: &str,
) -> Result<PathBuf, String> {
    let root = resolve_location_root(app, location)?;
    let canonical = resolve_media_path(&root, rel_path)?;
    // FLAC (and MP3 from outside the map) is converted to WAV on import (`stage_sample_source`).
    AudioCodec::from_path(&canonical).ok_or_else(|| "Choose a WAV, OGG, MP3 or FLAC sample.".to_string())?;
    Ok(canonical)
}

/// Resolves an allowlisted custom or library root matching `root_path` (used when validating
/// `SampleDrag` payloads whose `library == true`).
pub fn resolve_library_or_custom_location(
    app: &Application,
    root_path: &Path,
) -> Result<MediaLocation, String> {
    let wanted = normalize_root_key(root_path);
    if app
        .preferences()
        .hitsound_library
        .as_deref()
        .is_some_and(|lib| normalize_root_key(lib) == wanted)
    {
        return Ok(MediaLocation::HitsoundLibrary);
    }
    if let Some(found) = app
        .preferences()
        .custom_media_folders
        .iter()
        .find(|dir| normalize_root_key(dir) == wanted)
    {
        return Ok(MediaLocation::Custom {
            path: found.clone(),
        });
    }
    Err("The media folder changed. Choose the sample again.".into())
}

/// Deduplicates and caps persisted custom media folders to [`MAX_CUSTOM_MEDIA_FOLDERS`].
pub fn normalize_custom_folders(folders: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for folder in folders {
        if folder.as_os_str().is_empty() {
            continue;
        }
        let key = normalize_root_key(&folder);
        if seen.insert(key) {
            out.push(folder);
            if out.len() >= MAX_CUSTOM_MEDIA_FOLDERS {
                break;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_wav(path: &Path, rate: u32, channels: u16, frames: usize) {
        let samples = vec![0.25f32; frames * usize::from(channels)];
        let bytes = crate::sample_checks::encode_pcm16_wav(&samples, rate, usize::from(channels))
            .unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    #[test]
    fn path_containment_and_flac_import_gate_enforce_safety() {
        let scratch = dawsu_test_support::Scratch::new("media-pool-safety");
        let lib = scratch.path("lib");
        let outside = scratch.path("outside");
        std::fs::create_dir_all(&lib).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        write_wav(&lib.join("ok.wav"), 44_100, 1, 441);
        write_wav(&outside.join("secret.wav"), 44_100, 1, 441);
        std::fs::write(lib.join("loop.flac"), b"fLaC").unwrap();

        assert!(resolve_media_path(&lib, "ok.wav").is_ok());
        assert!(resolve_media_path(&lib, "loop.flac").is_ok());
        assert!(resolve_media_path(&lib, "../outside/secret.wav").is_err());
        assert!(resolve_media_path(&lib, "").is_err());

        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.update_preferences(|p| p.hitsound_library = Some(lib.clone()));
        assert!(resolve_importable_sample(&app, &MediaLocation::HitsoundLibrary, "ok.wav").is_ok());
        // FLAC resolves; the import converts it to WAV (P2-04 S6).
        assert!(resolve_importable_sample(&app, &MediaLocation::HitsoundLibrary, "loop.flac").is_ok());
        assert!(
            resolve_importable_sample(
                &app,
                &MediaLocation::Custom {
                    path: outside.clone()
                },
                "secret.wav"
            )
            .is_err(),
            "unconfigured custom folder must be rejected"
        );
    }

    #[test]
    fn probes_and_indexes_real_ogg_vorbis_with_lossy_bit_depth_none() {
        let scratch = dawsu_test_support::Scratch::new("media-pool-ogg");
        let lib = scratch.path("lib");
        let cache_dir = scratch.path("cache");
        std::fs::create_dir_all(&lib).unwrap();
        let stereo: Vec<f32> = (0..(44_100 / 2) * 2)
            .map(|i| (i as f32 * 0.03).sin() * 0.4)
            .collect();
        let ogg_bytes = crate::bounce_plan::encode_vorbis_ogg(&stereo, 44_100).unwrap();
        std::fs::write(lib.join("snare_room.ogg"), ogg_bytes).unwrap();

        let idx = MediaPoolIndex::scan_with_cache(&lib, &cache_dir, 100, None).unwrap();
        let entry = idx.entry("snare_room.ogg").expect("ogg should be indexed");
        assert_eq!(entry.codec, AudioCodec::Ogg);
        assert_eq!(entry.sample_rate, 44_100);
        assert_eq!(entry.channels, 2);
        assert_eq!(entry.bit_depth, None);
        assert!(
            (entry.duration_ms - 500.0).abs() < 40.0,
            "expected ~500 ms OGG duration, got {}",
            entry.duration_ms
        );
    }
}

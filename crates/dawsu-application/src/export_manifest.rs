//! Export ownership manifest, automatic stale-file clean-up, opt-in `take_over_samples`,
//! and `SingleSampleFormat` pass-through.
//!
//! All manifest state is stored under `<data_root>/export-manifests/` (never inside the osu!
//! mapset folder, keeping the mapset 100% clean of non-gameplay files per Ranking Criteria).

use crate::project::path_digest;
use dawsu_foundation::digest::sha256_hex;
use dawsu_hitsounding::index_packing::CustomIndexPool;
use dawsu_hitsounding::tick_render::SliderEditHistory;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

pub const MANIFEST_VERSION: u32 = 1;

/// Where Export writes output files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportWriteMode {
    /// Write straight into the mapset's `.osu` difficulties with automatic backups (default).
    #[default]
    Direct,
    /// Write an isolated folder containing the song, generated samples, and hitsound-only `.osu`
    /// difficulties without touching the real mapset folder at all.
    HitsoundOnly,
}

/// How unchanged single custom samples are written compared to newly mixed samples.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SingleSampleFormat {
    /// Keep unchanged single `.wav`/`.ogg` source files byte-identical (pass-through).
    #[default]
    Source,
    /// Re-encode single samples using the chosen `MixFormat` (16-bit WAV, 32-bit float, or Ogg).
    MatchMixFormat,
}

/// Persistent ownership record for one mapset's direct exports.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportOwnershipManifest {
    pub version: u32,
    /// Map of lowercase sample filename -> SHA-256 hex digest of the file dawsu! wrote.
    #[serde(default)]
    pub owned_samples: BTreeMap<String, String>,
    /// Previously injected slider tick / body edits so repeat exports can restore them cleanly.
    #[serde(default)]
    pub slider_history: SliderEditHistory,
    /// Mapset-wide 12-slot custom sample index schema persisted across exports.
    #[serde(default)]
    pub index_pool: CustomIndexPool,
}

/// Summary of stale files moved out of the mapset during automatic clean-up.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StaleCleanupReport {
    pub moved_to_removed: Vec<String>,
    pub skipped_modified: Vec<String>,
    pub skipped_retained: Vec<String>,
}

pub use dawsu_export::HitsoundOnlyExportResult;

pub fn manifest_path(data_root: &Path, mapset_root: &Path) -> PathBuf {
    let canonical = mapset_root
        .canonicalize()
        .unwrap_or_else(|_| mapset_root.to_path_buf());
    data_root
        .join("export-manifests")
        .join(format!("manifest-{}.json", path_digest(&canonical)))
}

pub fn load_manifest(data_root: &Path, mapset_root: &Path) -> ExportOwnershipManifest {
    let path = manifest_path(data_root, mapset_root);
    let Ok(bytes) = fs::read(&path) else {
        return ExportOwnershipManifest {
            version: MANIFEST_VERSION,
            ..Default::default()
        };
    };
    serde_json::from_slice(&bytes).unwrap_or_else(|_| ExportOwnershipManifest {
        version: MANIFEST_VERSION,
        ..Default::default()
    })
}

pub fn save_manifest(
    data_root: &Path,
    mapset_root: &Path,
    manifest: &ExportOwnershipManifest,
) -> Result<(), String> {
    let path = manifest_path(data_root, mapset_root);
    let Some(parent) = path.parent() else {
        return Err("Invalid export manifest path.".into());
    };
    fs::create_dir_all(parent).map_err(|e| format!("Could not create export manifest folder: {e}"))?;
    let mut stamped = manifest.clone();
    stamped.version = MANIFEST_VERSION;
    let bytes = serde_json::to_vec_pretty(&stamped)
        .map_err(|e| format!("Could not encode export manifest: {e}"))?;
    dawsu_foundation::safe_write::write_new(&path, &bytes)
        .map_err(|e| format!("Could not replace export manifest: {e}"))
}

/// Automatically moves stale dawsu!-owned custom sample files out of `mapset_root` into
/// `<data_root>/removed-samples/<mapset-hash>/` so repeat exports leave zero unused files.
///
/// Safety guarantees:
/// - Never touches files not listed in `manifest.owned_samples` unless `take_over_samples` is
///   explicitly opted in AND the file is in `takeover_candidates` (in which case a backup is
///   saved under `backups_root` first).
/// - Never touches a previously owned file whose bytes were modified externally by the mapper
///   (unless `take_over_samples` is true).
/// - Never removes any filename in `retained_names` (active export targets, undo history, or
///   crash recovery references).
pub struct CleanupRoots<'a> {
    pub mapset_root: &'a Path,
    pub data_root: &'a Path,
    pub backups_root: &'a Path,
}

pub fn cleanup_stale_samples(
    roots: &CleanupRoots<'_>,
    manifest: &mut ExportOwnershipManifest,
    active_samples: &BTreeSet<String>,
    retained_names: &BTreeSet<String>,
    take_over_samples: bool,
    takeover_candidates: &BTreeSet<String>,
) -> Result<StaleCleanupReport, String> {
    let CleanupRoots { mapset_root, data_root, backups_root } = *roots;
    let mut report = StaleCleanupReport::default();
    let canonical = mapset_root
        .canonicalize()
        .unwrap_or_else(|_| mapset_root.to_path_buf());
    let removed_dir = data_root
        .join("removed-samples")
        .join(path_digest(&canonical));

    let active_lower: BTreeSet<String> = active_samples
        .iter()
        .map(|s| s.to_ascii_lowercase())
        .collect();
    let retained_lower: BTreeSet<String> = retained_names
        .iter()
        .map(|s| s.to_ascii_lowercase())
        .collect();

    let previously_owned: Vec<(String, String)> = manifest
        .owned_samples
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();

    for (name_lower, recorded_digest) in previously_owned {
        if active_lower.contains(&name_lower) {
            continue;
        }
        if retained_lower.contains(&name_lower) {
            report.skipped_retained.push(name_lower);
            continue;
        }
        let Some(disk_path) = find_case_insensitive_file(mapset_root, &name_lower) else {
            manifest.owned_samples.remove(&name_lower);
            continue;
        };
        let Ok(disk_bytes) = fs::read(&disk_path) else {
            continue;
        };
        let disk_digest = sha256_hex(&disk_bytes);
        if disk_digest != recorded_digest && !take_over_samples {
            report.skipped_modified.push(name_lower);
            continue;
        }
        if disk_digest != recorded_digest && take_over_samples {
            backup_sample_file(&disk_path, backups_root);
        }
        move_to_removed(&disk_path, &removed_dir)?;
        manifest.owned_samples.remove(&name_lower);
        report.moved_to_removed.push(name_lower);
    }

    if take_over_samples {
        for candidate in takeover_candidates {
            let lower = candidate.to_ascii_lowercase();
            if active_lower.contains(&lower)
                || retained_lower.contains(&lower)
                || manifest.owned_samples.contains_key(&lower)
            {
                continue;
            }
            if let Some(disk_path) = find_case_insensitive_file(mapset_root, &lower) {
                backup_sample_file(&disk_path, backups_root);
                move_to_removed(&disk_path, &removed_dir)?;
                report.moved_to_removed.push(lower);
            }
        }
    }

    Ok(report)
}

/// Copies an unchanged single sample file straight through when `SingleSampleFormat::Source` is
/// selected and the file is already a valid `.wav` or `.ogg` file.
pub fn passthrough_single_sample(path: &Path, single_format: SingleSampleFormat) -> Option<(String, Vec<u8>)> {
    if single_format != SingleSampleFormat::Source {
        return None;
    }
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if ext != "wav" && ext != "ogg" {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    if bytes.is_empty() {
        return None;
    }
    Some((ext, bytes))
}

fn find_case_insensitive_file(dir: &Path, target_lower: &str) -> Option<PathBuf> {
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let name = entry.file_name();
        if name.to_string_lossy().to_ascii_lowercase() == target_lower {
            let path = entry.path();
            if path.is_file() {
                return Some(path);
            }
        }
    }
    None
}

fn backup_sample_file(src: &Path, backups_root: &Path) {
    let dest_dir = backups_root.join("takeover-samples");
    if fs::create_dir_all(&dest_dir).is_ok()
        && let Some(name) = src.file_name()
    {
        let _ = fs::copy(src, dest_dir.join(name));
    }
}

fn move_to_removed(src: &Path, removed_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(removed_dir)
        .map_err(|e| format!("Could not create removed-samples folder: {e}"))?;
    let file_name = src
        .file_name()
        .ok_or("Missing filename for stale sample removal.")?;
    let dest = removed_dir.join(file_name);
    match dawsu_foundation::safe_write::rename_waiting(src, &dest) {
        Ok(()) => Ok(()),
        Err(err) => {
            // Cross-device move (e.g. mapset on D: -> %LOCALAPPDATA% on C:): write atomically, then remove source.
            let bytes = fs::read(src).map_err(|e| {
                format!("Could not move stale sample ({err}) or read it for copy: {e}")
            })?;
            dawsu_foundation::safe_write::write_new(&dest, &bytes)
                .map_err(|e| format!("Could not archive stale sample: {e}"))?;
            fs::remove_file(src).map_err(|e| format!("Could not remove stale sample: {e}"))?;
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_test_support::Scratch;

    #[test]
    fn cleanup_moves_stale_owned_samples_and_spares_modified_or_retained_files() {
        let scratch = Scratch::new("export-manifest-cleanup");
        let mapset = scratch.path("mapset");
        let data = scratch.path("data");
        let backups = scratch.path("backups");
        fs::create_dir_all(&mapset).unwrap();

        let stale_bytes = b"RIFFstale".to_vec();
        let kept_bytes = b"RIFFkept".to_vec();
        let modified_bytes = b"RIFFmapper-edited".to_vec();
        let retained_bytes = b"RIFFundo".to_vec();
        fs::write(mapset.join("dawsu-mix-stale.wav"), &stale_bytes).unwrap();
        fs::write(mapset.join("dawsu-mix-kept.wav"), &kept_bytes).unwrap();
        fs::write(mapset.join("dawsu-mix-edited.wav"), &modified_bytes).unwrap();
        fs::write(mapset.join("dawsu-mix-undo.wav"), &retained_bytes).unwrap();

        let mut manifest = ExportOwnershipManifest {
            version: MANIFEST_VERSION,
            owned_samples: BTreeMap::from([
                ("dawsu-mix-stale.wav".into(), sha256_hex(&stale_bytes)),
                ("dawsu-mix-kept.wav".into(), sha256_hex(&kept_bytes)),
                ("dawsu-mix-edited.wav".into(), sha256_hex(b"original-bytes")),
                ("dawsu-mix-undo.wav".into(), sha256_hex(&retained_bytes)),
            ]),
            ..Default::default()
        };

        let active = BTreeSet::from(["dawsu-mix-kept.wav".to_string()]);
        let retained = BTreeSet::from(["dawsu-mix-undo.wav".to_string()]);
        let report = cleanup_stale_samples(
            &CleanupRoots {
                mapset_root: &mapset,
                data_root: &data,
                backups_root: &backups,
            },
            &mut manifest,
            &active,
            &retained,
            false,
            &BTreeSet::new(),
        )
        .unwrap();

        assert_eq!(report.moved_to_removed, vec!["dawsu-mix-stale.wav"]);
        assert_eq!(report.skipped_modified, vec!["dawsu-mix-edited.wav"]);
        assert_eq!(report.skipped_retained, vec!["dawsu-mix-undo.wav"]);
        assert!(!mapset.join("dawsu-mix-stale.wav").exists());
        assert!(mapset.join("dawsu-mix-kept.wav").exists());
        assert!(mapset.join("dawsu-mix-edited.wav").exists());
        assert!(mapset.join("dawsu-mix-undo.wav").exists());
    }

    #[test]
    fn passthrough_preserves_wav_and_ogg_sources_only_in_source_mode() {
        let scratch = Scratch::new("passthrough");
        let ogg = scratch.path("clap.ogg");
        fs::write(&ogg, b"OggS1234").unwrap();
        assert_eq!(
            passthrough_single_sample(&ogg, SingleSampleFormat::Source),
            Some(("ogg".into(), b"OggS1234".to_vec()))
        );
        assert_eq!(
            passthrough_single_sample(&ogg, SingleSampleFormat::MatchMixFormat),
            None
        );
    }

    fn temporaries(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .filter(|n| n.ends_with(".tmp"))
            .collect();
        names.sort();
        names
    }

    fn manifest_owning(name: &str) -> ExportOwnershipManifest {
        ExportOwnershipManifest {
            version: MANIFEST_VERSION,
            owned_samples: BTreeMap::from([(name.to_string(), "00".to_string())]),
            ..Default::default()
        }
    }

    #[test]
    fn save_manifest_overwrites_existing_file_and_leaves_no_temporaries() {
        let scratch = Scratch::new("export-manifest-overwrite");
        let mapset = scratch.path("mapset");
        let data = scratch.path("data");
        fs::create_dir_all(&mapset).unwrap();
        save_manifest(&data, &mapset, &manifest_owning("dawsu-mix-a.wav")).unwrap();
        let updated = manifest_owning("dawsu-mix-b.wav");
        save_manifest(&data, &mapset, &updated).unwrap();
        assert_eq!(load_manifest(&data, &mapset), updated);
        assert!(temporaries(&data.join("export-manifests")).is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn save_manifest_waits_out_a_brief_windows_share_lock() {
        use std::os::windows::fs::OpenOptionsExt;
        let scratch = Scratch::new("export-manifest-brief-lock");
        let mapset = scratch.path("mapset");
        let data = scratch.path("data");
        fs::create_dir_all(&mapset).unwrap();
        save_manifest(&data, &mapset, &manifest_owning("dawsu-mix-a.wav")).unwrap();
        let path = manifest_path(&data, &mapset);
        let holder = fs::OpenOptions::new().read(true).share_mode(1).open(&path).unwrap();
        let release = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(150));
            drop(holder);
        });
        let updated = manifest_owning("dawsu-mix-b.wav");
        let result = save_manifest(&data, &mapset, &updated);
        release.join().unwrap();
        result.unwrap();
        assert_eq!(load_manifest(&data, &mapset), updated);
        assert!(temporaries(&data.join("export-manifests")).is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn save_manifest_keeps_live_file_when_windows_share_lock_persists() {
        use std::os::windows::fs::OpenOptionsExt;
        let scratch = Scratch::new("export-manifest-held-lock");
        let mapset = scratch.path("mapset");
        let data = scratch.path("data");
        fs::create_dir_all(&mapset).unwrap();
        save_manifest(&data, &mapset, &manifest_owning("dawsu-mix-a.wav")).unwrap();
        let path = manifest_path(&data, &mapset);
        let original = fs::read(&path).unwrap();
        let holder = fs::OpenOptions::new().read(true).share_mode(1).open(&path).unwrap();
        let result = save_manifest(&data, &mapset, &manifest_owning("dawsu-mix-b.wav"));
        drop(holder);
        assert!(result.is_err());
        assert_eq!(fs::read(&path).unwrap(), original);
        assert!(temporaries(&data.join("export-manifests")).is_empty());
    }
}

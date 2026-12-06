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
    /// Why the clean-up stopped or did not run. The files in `moved_to_removed` still moved.
    pub error: Option<String>,
}

/// What a Direct export's clean-up will move out of the mapset, worked out at preview time
/// without moving anything (lowercase file names).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StaleCleanupPlan {
    /// Stale dawsu! mixes ("Archive stale dawsu! mixes").
    pub stale_mixes: Vec<String>,
    /// The mapper's unused samples, backed up first ("Archive unused mapper samples").
    pub mapper_samples: Vec<String>,
}

/// One file the clean-up moves: its lowercase name, where it is, whether it is backed up
/// first, and whether dawsu! owns it.
struct Move {
    name: String,
    path: PathBuf,
    backup: bool,
    owned: bool,
}

/// The clean-up's decisions, made without changing any file.
#[derive(Default)]
struct Decisions {
    moves: Vec<Move>,
    /// Owned names whose file is gone: forgotten in the manifest.
    forget: Vec<String>,
    skipped_modified: Vec<String>,
    skipped_retained: Vec<String>,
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
) -> StaleCleanupReport {
    let CleanupRoots { mapset_root, data_root, backups_root } = *roots;
    let decisions = decide(
        mapset_root,
        manifest,
        active_samples,
        retained_names,
        take_over_samples,
        takeover_candidates,
    );
    let mut report = StaleCleanupReport {
        skipped_modified: decisions.skipped_modified,
        skipped_retained: decisions.skipped_retained,
        ..Default::default()
    };
    for name in &decisions.forget {
        manifest.owned_samples.remove(name);
    }
    let canonical = mapset_root
        .canonicalize()
        .unwrap_or_else(|_| mapset_root.to_path_buf());
    let removed_dir = data_root
        .join("removed-samples")
        .join(path_digest(&canonical));
    for step in decisions.moves {
        if step.backup {
            backup_sample_file(&step.path, backups_root);
        }
        if let Err(error) = move_to_removed(&step.path, &removed_dir) {
            report.error = Some(error);
            break;
        }
        if step.owned {
            manifest.owned_samples.remove(&step.name);
        }
        report.moved_to_removed.push(step.name);
    }
    report
}

/// What `cleanup_stale_samples` would move with the same inputs, without moving anything.
pub fn plan_stale_cleanup(
    mapset_root: &Path,
    manifest: &ExportOwnershipManifest,
    active_samples: &BTreeSet<String>,
    retained_names: &BTreeSet<String>,
    take_over_samples: bool,
    takeover_candidates: &BTreeSet<String>,
) -> StaleCleanupPlan {
    let decisions = decide(
        mapset_root,
        manifest,
        active_samples,
        retained_names,
        take_over_samples,
        takeover_candidates,
    );
    let mut plan = StaleCleanupPlan::default();
    for step in decisions.moves {
        if step.owned {
            plan.stale_mixes.push(step.name);
        } else {
            plan.mapper_samples.push(step.name);
        }
    }
    plan
}

/// The clean-up rules (see `CleanupRoots`), read-only: only reads the files it may move.
fn decide(
    mapset_root: &Path,
    manifest: &ExportOwnershipManifest,
    active_samples: &BTreeSet<String>,
    retained_names: &BTreeSet<String>,
    take_over_samples: bool,
    takeover_candidates: &BTreeSet<String>,
) -> Decisions {
    let mut decisions = Decisions::default();
    let active_lower: BTreeSet<String> = active_samples
        .iter()
        .map(|s| s.to_ascii_lowercase())
        .collect();
    let retained_lower: BTreeSet<String> = retained_names
        .iter()
        .map(|s| s.to_ascii_lowercase())
        .collect();

    for (name_lower, recorded_digest) in &manifest.owned_samples {
        if active_lower.contains(name_lower) {
            continue;
        }
        if retained_lower.contains(name_lower) {
            decisions.skipped_retained.push(name_lower.clone());
            continue;
        }
        let Some(disk_path) = find_case_insensitive_file(mapset_root, name_lower) else {
            decisions.forget.push(name_lower.clone());
            continue;
        };
        let Ok(disk_bytes) = fs::read(&disk_path) else {
            continue;
        };
        let modified = sha256_hex(&disk_bytes) != *recorded_digest;
        if modified && !take_over_samples {
            decisions.skipped_modified.push(name_lower.clone());
            continue;
        }
        decisions.moves.push(Move {
            name: name_lower.clone(),
            path: disk_path,
            backup: modified,
            owned: true,
        });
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
                decisions.moves.push(Move {
                    name: lower,
                    path: disk_path,
                    backup: true,
                    owned: false,
                });
            }
        }
    }
    decisions
}

/// The mapper's own samples Archive unused mapper samples may move: files at the top of the
/// mapset folder named as an osu! hitsound sample (`soft-hitclap3.wav`). Never the song, a
/// storyboard or skin sound, or a file in a subfolder. The clean-up still keeps any that a
/// difficulty, storyboard or recovery copy plays (`folder_keeps`).
pub(crate) fn takeover_candidates(files: &[String]) -> BTreeSet<String> {
    files
        .iter()
        .filter(|name| !name.contains(['/', '\\']))
        .filter(|name| {
            matches!(
                dawsu_hitsounding::rules::read_sample_file_name(name),
                Some(dawsu_foundation::SampleIdentity::Standard { .. })
            )
        })
        .map(|name| name.to_ascii_lowercase())
        .collect()
}

/// Adds to `retained` every name the mapset plays: names the difficulties and storyboards
/// use, standard samples whose index they use, and recovery copies' samples. `planned` (file
/// name, text) stands in for the files the write changes, so a preview sees the written map.
/// Returns the folder's files; `None` when the folder could not be checked, and then nothing
/// may be cleaned up.
// The whole folder, as `commit_pending_manifest` read it before (subfolder storyboards too).
#[allow(clippy::disallowed_methods)]
pub(crate) fn folder_keeps(
    data_root: &Path,
    mapset_root: &Path,
    planned: &[(String, &dawsu_osu_format::OsuFile)],
    retained: &mut BTreeSet<String>,
) -> Option<Vec<String>> {
    let mut files = dawsu_osu_format::list_folder(mapset_root).ok()?;
    for (name, _) in planned {
        if !files.iter().any(|f| f.eq_ignore_ascii_case(name)) {
            files.push(name.clone());
        }
    }
    let on_disk: Vec<String> = files
        .iter()
        .filter(|f| !planned.iter().any(|(name, _)| f.eq_ignore_ascii_case(name)))
        .cloned()
        .collect();
    let mut read = crate::layers::read_beatmap_files(mapset_root, &on_disk).ok()?;
    for (name, file) in planned {
        read.push((
            name.clone(),
            dawsu_osu_format::Read {
                file: (*file).clone(),
                warnings: Vec::new(),
            },
        ));
    }
    let (used_indexes, used_names) =
        crate::layers::reservations_in(read.iter().map(|(name, read)| (name.as_str(), read))).ok()?;
    let copies = crate::recovery::copies_play(data_root, mapset_root).ok()?;
    retained.extend(used_names);
    for sample in &copies {
        if let dawsu_foundation::SampleIdentity::File(name) = sample {
            retained.insert(name.to_ascii_lowercase());
        }
    }
    for file in &files {
        let base = file.rsplit(['/', '\\']).next().unwrap_or(file);
        if crate::sweep::in_a_copy(&copies, base)
            || matches!(
                dawsu_hitsounding::rules::read_sample_file_name(base),
                Some(dawsu_foundation::SampleIdentity::Standard { index, .. })
                    if used_indexes.contains(&index.get())
            )
        {
            retained.insert(base.to_ascii_lowercase());
        }
    }
    Some(files)
}

/// What the Direct write of `plan` will archive, worked out in the preview with the same rules
/// as the write (`folder_keeps` on the planned text, then `plan_stale_cleanup`). `keeps` are the
/// open difficulty's names; held default copies count as written, as the write may add them.
pub(crate) fn preview_cleanup(
    data_root: &Path,
    plan: &crate::output::WritePlan,
    held: &[crate::mixes::StagedMix],
    manifest: &ExportOwnershipManifest,
    mut keeps: BTreeSet<String>,
    take_over_samples: bool,
) -> StaleCleanupPlan {
    let Some(root) = plan.source.parent() else {
        return StaleCleanupPlan::default();
    };
    let name = |path: &Path| path.file_name().map(|n| n.to_string_lossy().into_owned());
    let active: BTreeSet<String> = plan
        .mixes
        .iter()
        .chain(&plan.pending)
        .chain(held)
        .filter_map(|m| name(&m.path))
        .map(|n| n.to_ascii_lowercase())
        .collect();
    let planned: Vec<(String, &dawsu_osu_format::OsuFile)> = plan
        .files
        .iter()
        .filter_map(|f| Some((name(&f.path)?, &f.file)))
        .collect();
    let Some(files) = folder_keeps(data_root, root, &planned, &mut keeps) else {
        return StaleCleanupPlan::default();
    };
    plan_stale_cleanup(root, manifest, &active, &keeps, take_over_samples, &takeover_candidates(&files))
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
        );

        assert_eq!(report.error, None);
        assert_eq!(report.moved_to_removed, vec!["dawsu-mix-stale.wav"]);
        assert_eq!(report.skipped_modified, vec!["dawsu-mix-edited.wav"]);
        assert_eq!(report.skipped_retained, vec!["dawsu-mix-undo.wav"]);
        assert!(!mapset.join("dawsu-mix-stale.wav").exists());
        assert!(mapset.join("dawsu-mix-kept.wav").exists());
        assert!(mapset.join("dawsu-mix-edited.wav").exists());
        assert!(mapset.join("dawsu-mix-undo.wav").exists());
    }

    /// The preview's list is what the write then moves: the stale owned mix and, with Archive
    /// unused mapper samples, the unused mapper sample, and nothing moves while planning.
    #[test]
    fn the_planned_list_names_exactly_what_the_cleanup_moves() {
        let scratch = Scratch::new("export-manifest-plan");
        let mapset = scratch.path("mapset");
        let data = scratch.path("data");
        let backups = scratch.path("backups");
        fs::create_dir_all(&mapset).unwrap();
        let stale = b"RIFFstale".to_vec();
        fs::write(mapset.join("dawsu-mix-stale.wav"), &stale).unwrap();
        fs::write(mapset.join("soft-hitclap7.wav"), b"RIFFmapper").unwrap();
        fs::write(mapset.join("soft-hitclap2.wav"), b"RIFFplayed").unwrap();
        let owned = || ExportOwnershipManifest {
            version: MANIFEST_VERSION,
            owned_samples: BTreeMap::from([("dawsu-mix-stale.wav".into(), sha256_hex(&stale))]),
            ..Default::default()
        };
        let candidates = BTreeSet::from(["soft-hitclap7.wav".to_string(), "soft-hitclap2.wav".to_string()]);
        let retained = BTreeSet::from(["soft-hitclap2.wav".to_string()]);
        let none = BTreeSet::new();

        let without = plan_stale_cleanup(&mapset, &owned(), &none, &retained, false, &candidates);
        assert_eq!(without.stale_mixes, vec!["dawsu-mix-stale.wav"]);
        assert!(without.mapper_samples.is_empty(), "mapper samples only with the opt-in");
        let plan = plan_stale_cleanup(&mapset, &owned(), &none, &retained, true, &candidates);
        assert_eq!(plan.mapper_samples, vec!["soft-hitclap7.wav"]);
        assert!(mapset.join("dawsu-mix-stale.wav").is_file() && mapset.join("soft-hitclap7.wav").is_file());

        let mut manifest = owned();
        let roots = CleanupRoots { mapset_root: &mapset, data_root: &data, backups_root: &backups };
        let report = cleanup_stale_samples(&roots, &mut manifest, &none, &retained, true, &candidates);
        let mut planned = plan.stale_mixes.clone();
        planned.extend(plan.mapper_samples.clone());
        assert_eq!(report.moved_to_removed, planned);
        assert_eq!(report.error, None);
        assert!(backups.join("takeover-samples").join("soft-hitclap7.wav").is_file(), "backed up first");
        assert!(mapset.join("soft-hitclap2.wav").is_file());
    }

    /// The preview sees the written map: a mix the target names on disk but not in the planned
    /// text is not kept, so the review lists it as the write will move it.
    #[test]
    fn folder_keeps_reads_the_planned_text_in_place_of_the_file_on_disk() {
        let scratch = Scratch::new("export-manifest-folder-keeps");
        let mapset = scratch.path("mapset");
        let data = scratch.path("data");
        fs::create_dir_all(&mapset).unwrap();
        let map = |events: &str| {
            format!("osu file format v14\n\n[General]\nMode:0\n\n[Events]\n{events}\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n")
        };
        fs::write(mapset.join("Target.osu"), map("Sample,1000,0,\"dawsu-mix-old.wav\",80")).unwrap();
        fs::write(mapset.join("dawsu-mix-old.wav"), b"RIFFold").unwrap();

        let mut on_disk = BTreeSet::new();
        folder_keeps(&data, &mapset, &[], &mut on_disk).unwrap();
        assert!(on_disk.contains("dawsu-mix-old.wav"), "{on_disk:?}");

        let planned = dawsu_osu_format::OsuFile::read(map("").into_bytes()).file;
        let mut written = BTreeSet::new();
        folder_keeps(&data, &mapset, &[("Target.osu".into(), &planned)], &mut written).unwrap();
        assert!(!written.contains("dawsu-mix-old.wav"), "{written:?}");
    }

    /// Only top-level files named as osu! hitsound samples are takeover candidates: never the
    /// song, a storyboard or skin sound, or a file in a subfolder.
    #[test]
    fn takeover_candidates_are_only_top_level_hitsound_samples() {
        let files = [
            "audio.ogg",
            "soft-hitclap3.wav",
            "Normal-HitNormal.wav",
            "sb/soft-hitclap4.wav",
            "sb\\drum-hitfinish5.wav",
            "combobreak.wav",
            "taiko-normal-hitclap.wav",
            "boom.wav",
            "map.osu",
        ]
        .map(String::from);
        assert_eq!(
            takeover_candidates(&files),
            BTreeSet::from(["normal-hitnormal.wav".to_string(), "soft-hitclap3.wav".to_string()])
        );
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

//! Export ownership manifest, automatic stale-file clean-up, opt-in `take_over_samples`,
//! and `SingleSampleFormat` pass-through.
//!
//! All manifest state is stored under `<data_root>/export-manifests/` (never inside the osu!
//! mapset folder, keeping the mapset 100% clean of non-gameplay files per Ranking Criteria).

use crate::project::path_digest;
use crate::project_file::rename_row;
use crate::sweep::HiddenRows;
use dawsu_foundation::digest::sha256_hex;
use dawsu_hitsounding::index_packing::CustomIndexPool;
use dawsu_hitsounding::tick_render::SliderEditHistory;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

mod archive;
use archive::{Stays, archive};

pub const MANIFEST_VERSION: u32 = 1;

pub use dawsu_export::{ExportWriteMode, SingleSampleFormat};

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
    /// Why the clean-up stopped or did not run. The files in `moved_to_removed` still moved.
    pub error: Option<String>,
}

impl StaleCleanupReport {
    /// One status line: what moved and why it stopped. None when nothing moved and nothing failed.
    pub fn summary(&self) -> Option<String> {
        let moved = &self.moved_to_removed;
        let names = moved.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
        let moved = match moved.len() {
            0 => None,
            1..=3 => Some(format!("Export archived {names} to removed-samples.")),
            n => Some(format!("Export archived {names} and {} more to removed-samples.", n - 3)),
        };
        match (moved, &self.error) {
            (Some(moved), Some(error)) => Some(format!("{moved} Then it stopped: {error}")),
            (Some(moved), None) => Some(moved),
            (None, Some(error)) => Some(format!("Export's clean-up stopped: {error}")),
            (None, None) => None,
        }
    }
}

/// What a Direct export's clean-up will move out of the mapset, worked out at preview time
/// without moving anything (lowercase file names).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StaleCleanupPlan {
    /// Stale dawsu! mixes ("Archive stale dawsu! mixes").
    pub stale_mixes: Vec<String>,
    /// The mapper's unused samples, backed up first ("Archive unused mapper samples").
    pub mapper_samples: Vec<String>,
    /// dawsu! mixes kept because the mapper changed their bytes.
    pub skipped_modified: Vec<String>,
    /// dawsu! mixes kept because something still plays them.
    pub skipped_retained: Vec<String>,
}

/// One file the clean-up moves: its lowercase name, where it is, the bytes it was checked with,
/// whether it is backed up first, and whether dawsu! owns it.
struct Move {
    name: String,
    path: PathBuf,
    sha256: String,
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
    path_as_is(data_root, &mapset_root.canonicalize().unwrap_or_else(|_| mapset_root.to_path_buf()))
}

/// [`manifest_path`] of a folder that is canonical, or gone.
pub(crate) fn path_as_is(data_root: &Path, folder: &Path) -> PathBuf {
    data_root.join("export-manifests").join(format!("manifest-{}.json", path_digest(folder)))
}

/// The file `bytes` with the slider ticks of one difficulty under its new file name. `None` when it
/// has none.
pub(crate) fn rename_difficulty(bytes: &[u8], old: &str, new: &str) -> Option<Vec<u8>> {
    let mut manifest: ExportOwnershipManifest = serde_json::from_slice(bytes).ok()?;
    let rows = &mut manifest.slider_history.tick_times_by_diff;
    let old = rows.keys().find(|name| name.eq_ignore_ascii_case(old))?.clone();
    if manifest.version <= MANIFEST_VERSION && rename_row(rows, &old, new) { serde_json::to_vec_pretty(&manifest).ok() } else { None }
}

/// The file `bytes` without the slider ticks of one difficulty. `None` when it has none.
pub(crate) fn without_difficulty(bytes: &[u8], name: &str) -> Result<Option<Vec<u8>>, String> {
    let mut manifest: ExportOwnershipManifest = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    if manifest.version > MANIFEST_VERSION {
        return Err(format!("Unsupported version {}.", manifest.version));
    }
    let rows = &mut manifest.slider_history.tick_times_by_diff;
    let before = rows.len();
    rows.retain(|row, _| !row.eq_ignore_ascii_case(name));
    if rows.len() == before { Ok(None) } else { serde_json::to_vec_pretty(&manifest).map(Some).map_err(|e| e.to_string()) }
}

/// The record as Export reads it. A damaged one fails the test.
#[cfg(test)]
pub(crate) fn load_manifest(data_root: &Path, mapset_root: &Path) -> ExportOwnershipManifest {
    crate::export::transaction::strict(data_root, mapset_root).unwrap()
}

pub fn save_manifest(data_root: &Path, mapset_root: &Path, manifest: &ExportOwnershipManifest) -> Result<(), String> {
    let path = manifest_path(data_root, mapset_root);
    let Some(parent) = path.parent() else {
        return Err("Invalid export manifest path.".into());
    };
    fs::create_dir_all(parent).map_err(|e| format!("Could not create export manifest folder: {e}"))?;
    let mut stamped = manifest.clone();
    stamped.version = MANIFEST_VERSION;
    let bytes = serde_json::to_vec_pretty(&stamped).map_err(|e| format!("Could not encode export manifest: {e}"))?;
    dawsu_foundation::safe_write::write_new(&path, &bytes).map_err(|e| format!("Could not replace export manifest: {e}"))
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

/// The clean-up's error when a difficulty changed or another session opened the mapset after
/// the keep rules were read.
pub(crate) const MAP_CHANGED: &str = "A difficulty changed or another dawsu! session opened the mapset, so the rest was not archived.";

/// The clean-up's result when the mapset's files could not be checked after the write.
pub(crate) const CLEANUP_UNCHECKED: &str = "Could not check which samples the mapset plays, so nothing was archived.";

/// What the clean-up after a Direct write needs, handed to its worker (`run_commit_cleanup`).
pub(crate) struct CommitCleanup {
    pub(crate) stamp: String,
    pub(crate) data_root: PathBuf,
    pub(crate) mapset_root: PathBuf,
    pub(crate) backups: PathBuf,
    /// The manifest with the write's entries; the worker saves it after the clean-up.
    pub(crate) manifest: ExportOwnershipManifest,
    pub(crate) active: BTreeSet<String>,
    pub(crate) retained: BTreeSet<String>,
    pub(crate) take_over_samples: bool,
    pub(crate) keep: KeepContext,
}

/// The clean-up after a Direct write, off the editor thread: it reads every difficulty and
/// storyboard, the sibling projects and the recovery copies. As the sweep, the keep rules are
/// read once, and a difficulty change or another session opening the mapset before a move
/// stops it. Then saves the manifest. Never runs while the sweep moves files (`moves_turn`).
pub(crate) fn run_commit_cleanup(mut job: CommitCleanup) -> StaleCleanupReport {
    let root = job.mapset_root.as_path();
    let failed = |error: &str| StaleCleanupReport { error: Some(error.into()), ..Default::default() };
    let Ok(_lock) = crate::original_snapshot::lock(&job.data_root, root) else { return failed(CLEANUP_UNCHECKED) };
    let _turn = crate::sweep::moves_turn();
    // A file a stopped clean-up left aside is not gone: it goes back before the folder is read.
    crate::sweep::put_back_stopped_moves(root);
    if crate::export::transaction::fingerprint(&job.data_root, root).as_ref() != Ok(&job.stamp) {
        return failed(MAP_CHANGED);
    }
    let mut ownership = match crate::pending::ownership::Ownership::read(&job.data_root, root) {
        Ok(o) => o,
        Err(e) => return failed(&e),
    };
    let Some(stamps) = crate::sweep::read_stamps(root) else { return failed(CLEANUP_UNCHECKED) };
    let checked = folder_keeps(&job.data_root, root, &[], &mut job.retained).and_then(|files| {
        let candidates = if job.take_over_samples { takeover_candidates(&files) } else { BTreeSet::new() };
        released_by_sweep_rules(&job.data_root, root, candidates, true, &job.keep)
    });
    if let Err(error) = keep_project_named(&job.data_root, root, &job.manifest, &job.keep, &mut job.retained) {
        return failed(&format!("{CLEANUP_UNCHECKED} {error}"));
    }
    let before = job.manifest.owned_samples.clone();
    let Ok(canonical) = root.canonicalize() else { return failed(CLEANUP_UNCHECKED) };
    let marker = job.data_root.join("mapset-locks").join(crate::pending::mapset_key(&canonical)).with_extension("journal");
    let Ok(bytes) = serde_json::to_vec(&("cleanup", root, &job.backups, &ownership.manifest, &ownership.entries)) else { return failed(CLEANUP_UNCHECKED) };
    if let Err(e) = dawsu_foundation::safe_write::create(&marker, &bytes) {
        return failed(&format!("Export saved. Cannot journal cleanup: {e}"));
    }
    let report = if job.keep.others_live() {
        failed(MAP_CHANGED)
    } else if let Some(candidates) = checked {
        cleanup_stale_samples(
            &CleanupRoots { mapset_root: root, data_root: &job.data_root, backups_root: &job.backups },
            &mut job.manifest,
            &job.active,
            &job.retained,
            job.take_over_samples,
            &candidates,
            &|| !job.keep.others_live() && crate::sweep::read_stamps(root).as_ref() == Some(&stamps),
        )
    } else {
        failed(CLEANUP_UNCHECKED)
    };
    // The commit already saved the write's entries. Only the entries the clean-up dropped are
    // taken out of the record on disk, so one written meanwhile stays; none dropped, no save.
    let mut dropped: Vec<String> = before.keys().filter(|name| !job.manifest.owned_samples.contains_key(*name)).cloned().collect();
    dropped.extend(report.moved_to_removed.iter().cloned());
    let mut report = report;
    let persisted = (|| -> Result<(), String> {
        if !dropped.is_empty() {
            ownership.forget(&dropped);
            ownership.save(&job.data_root, root)?;
        }
        // All is recorded: a marker that another program holds waits for the next look.
        let _ = dawsu_foundation::safe_write::remove_waiting(&marker);
        Ok(())
    })();
    if let Err(error) = persisted {
        let note = format!("Export saved. Cleanup incomplete: {error}. Recovery record: {}", marker.display());
        report.error = Some(report.error.map_or(note.clone(), |first| format!("{first} {note}")));
    }
    report
}

/// `still_current` is asked before each move; false stops the clean-up with `MAP_CHANGED`.
pub fn cleanup_stale_samples(
    roots: &CleanupRoots<'_>,
    manifest: &mut ExportOwnershipManifest,
    active_samples: &BTreeSet<String>,
    retained_names: &BTreeSet<String>,
    take_over_samples: bool,
    takeover_candidates: &BTreeSet<String>,
    still_current: &dyn Fn() -> bool,
) -> StaleCleanupReport {
    let CleanupRoots { mapset_root, data_root, backups_root } = *roots;
    let decisions = decide(mapset_root, manifest, active_samples, retained_names, take_over_samples, takeover_candidates);
    let mut report = StaleCleanupReport::default();
    for name in &decisions.forget {
        manifest.owned_samples.remove(name);
    }
    let canonical = mapset_root.canonicalize().unwrap_or_else(|_| mapset_root.to_path_buf());
    let digest = path_digest(&canonical);
    let removed_dir = data_root.join("removed-samples").join(&digest);
    if decisions.moves.is_empty() {
        return report;
    }
    // The size cap never runs while files arrive (`pending::cap_removed_samples`).
    let _lock = match crate::pending::removed_samples_lock(data_root) {
        Ok(lock) => lock,
        Err(error) => {
            report.error = Some(format!("Could not lock the removed-samples folder: {error}"));
            return report;
        }
    };
    for step in decisions.moves {
        crate::sweep::before_move(&step.path);
        // What the keep rules read may be out of date now (as the sweep's `clean_up`).
        if !still_current() {
            report.error = Some(MAP_CHANGED.into());
            break;
        }
        match archive(&step, &backups_root.join("takeover-samples").join(&digest), &removed_dir) {
            Ok(()) => {}
            Err(Stays::One(error)) => {
                report.error.get_or_insert(error);
                continue;
            }
            Err(Stays::Rest(error)) => {
                report.error = Some(error);
                break;
            }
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
    let decisions = decide(mapset_root, manifest, active_samples, retained_names, take_over_samples, takeover_candidates);
    let mut plan = StaleCleanupPlan { skipped_modified: decisions.skipped_modified, skipped_retained: decisions.skipped_retained, ..Default::default() };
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
    let active_lower: BTreeSet<String> = active_samples.iter().map(|s| s.to_ascii_lowercase()).collect();
    let retained_lower: BTreeSet<String> = retained_names.iter().map(|s| s.to_ascii_lowercase()).collect();

    for (name_lower, recorded_digest) in &manifest.owned_samples {
        if active_lower.contains(name_lower) {
            continue;
        }
        if retained_lower.contains(name_lower) {
            decisions.skipped_retained.push(name_lower.clone());
            continue;
        }
        let disk_path = match find_case_insensitive_file(mapset_root, name_lower) {
            Ok(Some(path)) => path,
            // Gone, unless a stopped clean-up left it aside.
            Ok(None) => {
                let aside = crate::sweep::moving_name(Path::new(name_lower)).map(|name| name.to_string_lossy().into_owned());
                if aside.is_some_and(|aside| matches!(find_case_insensitive_file(mapset_root, &aside), Ok(None))) {
                    decisions.forget.push(name_lower.clone());
                }
                continue;
            }
            // Not known, so it stays dawsu!'s.
            Err(_) => continue,
        };
        let Ok(disk_bytes) = fs::read(&disk_path) else {
            continue;
        };
        let sha256 = sha256_hex(&disk_bytes);
        let modified = sha256 != *recorded_digest;
        if modified && !take_over_samples {
            decisions.skipped_modified.push(name_lower.clone());
            continue;
        }
        decisions.moves.push(Move { name: name_lower.clone(), path: disk_path, sha256, backup: modified, owned: true });
    }

    if take_over_samples {
        for candidate in takeover_candidates {
            let lower = candidate.to_ascii_lowercase();
            if active_lower.contains(&lower) || retained_lower.contains(&lower) || manifest.owned_samples.contains_key(&lower) {
                continue;
            }
            if let Ok(Some(path)) = find_case_insensitive_file(mapset_root, &lower)
                && let Ok(bytes) = fs::read(&path)
            {
                decisions.moves.push(Move { name: lower, path, sha256: sha256_hex(&bytes), backup: true, owned: false });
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
        .filter(|name| matches!(dawsu_hitsounding::rules::read_sample_file_name(name), Some(dawsu_foundation::SampleIdentity::Standard { .. })))
        .map(|name| name.to_ascii_lowercase())
        .collect()
}

/// Adds to `retained` every name the mapset plays: names the difficulties and storyboards
/// use, standard samples whose index they use, and recovery copies' samples. `planned` (file
/// name, text) stands in for the files the write changes, so a preview sees the written map.
/// Returns the folder's files; `None` when the folder could not be checked, and then nothing
/// may be cleaned up.
// The whole folder: storyboards in subfolders count too.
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
    let on_disk: Vec<String> = files.iter().filter(|f| !planned.iter().any(|(name, _)| f.eq_ignore_ascii_case(name))).cloned().collect();
    let mut read = crate::layers::read_beatmap_files(mapset_root, &on_disk).ok()?;
    crate::sweep::records_can_be_listed(data_root).ok()?;
    for (name, file) in planned {
        read.push((name.clone(), dawsu_osu_format::Read { file: (*file).clone(), warnings: Vec::new() }));
    }
    if let Some(dir) = crate::original_snapshot::undo_source(data_root, mapset_root) {
        let saved = dawsu_osu_format::list_folder(&dir).ok()?;
        read.extend(crate::layers::read_beatmap_files(&dir, &saved).ok()?);
    }
    let (used_indexes, used_names) = crate::layers::reservations_in(read.iter().map(|(name, read)| (name.as_str(), read))).ok()?;
    let copies = crate::recovery::copies_play(data_root, mapset_root).ok()?;
    for sample in &copies {
        if let dawsu_foundation::SampleIdentity::File(name) = sample {
            retained.insert(name.to_ascii_lowercase());
        }
    }
    for file in &files {
        let base = file.rsplit(['/', '\\']).next().unwrap_or(file);
        // A sample named without its extension ("soft-hitclap9") plays `soft-hitclap9.wav`
        // (osu!lazer looks the name up with each sample extension).
        let stem = base.rsplit_once('.').map_or(base, |(stem, _)| stem).to_ascii_lowercase();
        if used_names.contains(&stem)
            || crate::sweep::in_a_copy(&copies, base)
            || matches!(
                dawsu_hitsounding::rules::read_sample_file_name(base),
                Some(dawsu_foundation::SampleIdentity::Standard { index, .. })
                    if used_indexes.contains(&index.get())
            )
        {
            retained.insert(base.to_ascii_lowercase());
        }
    }
    retained.extend(used_names);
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
    keep: &KeepContext,
) -> StaleCleanupPlan {
    let Some(root) = plan.source.parent() else {
        return StaleCleanupPlan::default();
    };
    let name = |path: &Path| path.file_name().map(|n| n.to_string_lossy().into_owned());
    let active: BTreeSet<String> = plan.mixes.iter().chain(&plan.pending).chain(held).filter_map(|m| name(&m.path)).map(|n| n.to_ascii_lowercase()).collect();
    let planned: Vec<(String, &dawsu_osu_format::OsuFile)> = plan.files.iter().filter_map(|f| Some((name(&f.path)?, &f.file))).collect();
    if keep.others_live() {
        return StaleCleanupPlan::default();
    }
    let Some(files) = folder_keeps(data_root, root, &planned, &mut keeps) else {
        return StaleCleanupPlan::default();
    };
    if keep_project_named(data_root, root, manifest, keep, &mut keeps).is_err() {
        return StaleCleanupPlan::default();
    }
    let candidates = if take_over_samples {
        // The folder's names are the unwritten map's; `folder_keeps` read the planned text.
        let Some(released) = released_by_sweep_rules(data_root, root, takeover_candidates(&files), false, keep) else {
            return StaleCleanupPlan::default();
        };
        released
    } else {
        BTreeSet::new()
    };
    plan_stale_cleanup(root, manifest, &active, &keeps, take_over_samples, &candidates)
}

/// What the sweep's keep rules need besides the folder: the project folder, the open
/// difficulty, and this session's hold on the mapset.
#[derive(Clone, Debug, Default)]
pub(crate) struct KeepContext {
    pub(crate) project_root: Option<PathBuf>,
    pub(crate) open: PathBuf,
    pub(crate) presence: Option<std::sync::Arc<crate::pending::Presence>>,
}

impl KeepContext {
    /// Another dawsu! session has the mapset open: nothing is archived.
    pub(crate) fn others_live(&self) -> bool {
        self.presence.as_deref().is_some_and(crate::pending::Presence::others_live)
    }
}

/// Adds to `retained` the dawsu! mixes `manifest` owns that another difficulty's dawsu! project
/// names, as the sweep keeps them. While the difficulty is open its own project does not count. An
/// error: a project could not be read, and then nothing may be cleaned up.
pub(crate) fn keep_project_named(
    data: &Path,
    root: &Path,
    manifest: &ExportOwnershipManifest,
    keep: &KeepContext,
    retained: &mut BTreeSet<String>,
) -> Result<(), String> {
    if manifest.owned_samples.is_empty() {
        return Ok(());
    }
    let projects = crate::sweep::project_texts(keep.project_root.as_deref(), data, root, Some(&keep.open), HiddenRows::OnlyImported)?;
    let (used, other_mode_indexes) = (BTreeSet::new(), BTreeSet::new());
    let rules = crate::sweep::KeepRules { used: &used, other_mode_indexes: &other_mode_indexes, projects: &projects, own_project: None, copies: &[] };
    retained.extend(manifest.owned_samples.keys().filter(|name| crate::sweep::is_kept_by_rules(name, name, &rules, false, false)).cloned());
    Ok(())
}

/// The takeover candidates the sweep's keep rules (`sweep::is_kept_by_rules`) let go: not named
/// by another difficulty's dawsu! project, not an index a taiko, catch or mania difficulty may
/// use, and, with `after_write`, not a name the mapset's standard difficulties play. While the
/// difficulty is open its own project does not count, as in the sweep. None: a difficulty could
/// not be read, and then no mapper sample moves.
pub(crate) fn released_by_sweep_rules(
    data: &Path,
    root: &Path,
    candidates: BTreeSet<String>,
    after_write: bool,
    keep: &KeepContext,
) -> Option<BTreeSet<String>> {
    if candidates.is_empty() {
        return Some(candidates);
    }
    let (disk_used, other_mode_indexes) = crate::sweep::sweep_uses(data, root).ok()?;
    let used = if after_write { disk_used } else { BTreeSet::new() };
    let projects = crate::sweep::project_texts(keep.project_root.as_deref(), data, root, Some(&keep.open), HiddenRows::All).ok()?;
    let rules = crate::sweep::KeepRules { used: &used, other_mode_indexes: &other_mode_indexes, projects: &projects, own_project: None, copies: &[] };
    Some(candidates.into_iter().filter(|name| !crate::sweep::is_kept_by_rules(name, name, &rules, false, false)).collect())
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

/// The file `target_lower` at the top of `dir`. None: the whole folder was read and has no such file.
fn find_case_insensitive_file(dir: &Path, target_lower: &str) -> std::io::Result<Option<PathBuf>> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_name().to_string_lossy().to_ascii_lowercase() == target_lower && entry.file_type()?.is_file() {
            return Ok(Some(entry.path()));
        }
    }
    Ok(None)
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/export_manifest.rs"]
mod tests;

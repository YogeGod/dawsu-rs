//! Export ownership manifest, automatic stale-file clean-up, opt-in `take_over_samples`,
//! and `SingleSampleFormat` pass-through.
//!
//! All manifest state is stored under `<data_root>/export-manifests/` (never inside the osu!
//! mapset folder, keeping the mapset 100% clean of non-gameplay files per Ranking Criteria).

use crate::project::path_digest;
use crate::project_file::rename_row;
use dawsu_foundation::digest::sha256_hex;
use dawsu_hitsounding::index_packing::CustomIndexPool;
use dawsu_hitsounding::tick_render::SliderEditHistory;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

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
    pub skipped_modified: Vec<String>,
    pub skipped_retained: Vec<String>,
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

pub fn load_manifest(data_root: &Path, mapset_root: &Path) -> ExportOwnershipManifest {
    let path = manifest_path(data_root, mapset_root);
    let Ok(bytes) = fs::read(&path) else {
        return ExportOwnershipManifest { version: MANIFEST_VERSION, ..Default::default() };
    };
    serde_json::from_slice(&bytes).unwrap_or_else(|_| ExportOwnershipManifest { version: MANIFEST_VERSION, ..Default::default() })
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
    if crate::export::transaction::fingerprint(&job.data_root, root).as_ref() != Ok(&job.stamp) {
        return failed(MAP_CHANGED);
    }
    let mut ownership = match crate::pending::ownership::Ownership::read(&job.data_root, root) {
        Ok(o) => o,
        Err(e) => return failed(&e),
    };
    let stamps = crate::sweep::map_stamps(root);
    let checked = folder_keeps(&job.data_root, root, &[], &mut job.retained).and_then(|files| {
        let candidates = if job.take_over_samples { takeover_candidates(&files) } else { BTreeSet::new() };
        released_by_sweep_rules(&job.data_root, root, candidates, true, &job.keep)
    });
    keep_project_named(&job.data_root, root, &job.manifest, &job.keep, &mut job.retained);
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
            &|| !job.keep.others_live() && crate::sweep::map_stamps(root) == stamps,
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
    let mut report = StaleCleanupReport { skipped_modified: decisions.skipped_modified, skipped_retained: decisions.skipped_retained, ..Default::default() };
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
        if step.backup
            && let Err(error) = backup_sample_file(&step.path, &backups_root.join("takeover-samples").join(&digest))
        {
            // No backup, no move: the file stays in the mapset.
            report.error.get_or_insert(error);
            continue;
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
        decisions.moves.push(Move { name: name_lower.clone(), path: disk_path, backup: modified, owned: true });
    }

    if take_over_samples {
        for candidate in takeover_candidates {
            let lower = candidate.to_ascii_lowercase();
            if active_lower.contains(&lower) || retained_lower.contains(&lower) || manifest.owned_samples.contains_key(&lower) {
                continue;
            }
            if let Some(disk_path) = find_case_insensitive_file(mapset_root, &lower) {
                decisions.moves.push(Move { name: lower, path: disk_path, backup: true, owned: false });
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
    let on_disk: Vec<String> = files.iter().filter(|f| !planned.iter().any(|(name, _)| f.eq_ignore_ascii_case(name))).cloned().collect();
    let mut read = crate::layers::read_beatmap_files(mapset_root, &on_disk).ok()?;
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
    keep_project_named(data_root, root, manifest, keep, &mut keeps);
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
/// names, as the sweep keeps them. While the difficulty is open its own project does not count.
pub(crate) fn keep_project_named(data: &Path, root: &Path, manifest: &ExportOwnershipManifest, keep: &KeepContext, retained: &mut BTreeSet<String>) {
    if manifest.owned_samples.is_empty() {
        return;
    }
    let projects = crate::sweep::project_texts(keep.project_root.as_deref(), data, root, Some(&keep.open));
    let (used, other_mode_indexes) = (BTreeSet::new(), BTreeSet::new());
    let rules = crate::sweep::KeepRules { used: &used, other_mode_indexes: &other_mode_indexes, projects: &projects, own_project: None, copies: &[] };
    retained.extend(manifest.owned_samples.keys().filter(|name| crate::sweep::is_kept_by_rules(name, name, &rules, false, false)).cloned());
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
    let projects = crate::sweep::project_texts(keep.project_root.as_deref(), data, root, Some(&keep.open));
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

/// A path in `dir` for `src`'s file name that no file holds yet: `name.wav`, then
/// `name-2.wav`, `name-3.wav`, … so an earlier copy is never overwritten.
fn free_path(dir: &Path, src: &Path) -> Result<PathBuf, String> {
    let name = src.file_name().ok_or("Missing filename for stale sample removal.")?;
    let first = dir.join(name);
    if !first.exists() {
        return Ok(first);
    }
    let stem = src.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = src.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (2..10_000)
        .map(|n| dir.join(format!("{stem}-{n}{ext}")))
        .find(|path| !path.exists())
        .ok_or_else(|| format!("No free name for {} in {}.", name.to_string_lossy(), dir.display()))
}

/// Copies the mapper's file into this mapset's takeover backup folder, next to any earlier
/// backup, never over one. An error means the file must stay in the mapset.
fn backup_sample_file(src: &Path, dest_dir: &Path) -> Result<(), String> {
    let fail = |e: &dyn std::fmt::Display| format!("Could not back up {} before archiving it: {e}", src.display());
    fs::create_dir_all(dest_dir).map_err(|e| fail(&e))?;
    let dest = free_path(dest_dir, src)?;
    dawsu_foundation::safe_write::copy_new(src, &dest).map_err(|e| fail(&e))
}

/// Moves `src` into `removed_dir` under a free name (`free_path`) and dates it today, so the
/// removed-samples 30-day cap counts from this archive, not from when the file was made.
fn move_to_removed(src: &Path, removed_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(removed_dir).map_err(|e| format!("Could not create removed-samples folder: {e}"))?;
    let dest = free_path(removed_dir, src)?;
    if let Err(err) = dawsu_foundation::safe_write::rename_waiting(src, &dest) {
        // Cross-device move (e.g. mapset on D: -> %LOCALAPPDATA% on C:): write atomically, then remove source.
        let bytes = fs::read(src).map_err(|e| format!("Could not move stale sample ({err}) or read it for copy: {e}"))?;
        dawsu_foundation::safe_write::create(&dest, &bytes).map_err(|e| format!("Could not archive stale sample: {e}"))?;
        fs::remove_file(src).map_err(|e| format!("Could not remove stale sample: {e}"))?;
    }
    if let Err(error) = date_today(&dest) {
        // An undated file would go at the next 30-day cap: it goes back to the mapset.
        return Err(match dawsu_foundation::safe_write::rename_waiting(&dest, src) {
            Ok(()) => error,
            Err(back) => format!("{error} It stays in {} ({back}).", dest.display()),
        });
    }
    Ok(())
}

/// Gives an archived file today's date; a read-only file is made writable first.
fn date_today(path: &Path) -> Result<(), String> {
    let fail = |e: &dyn std::fmt::Display| format!("Could not date the archived {} today: {e}", path.display());
    let mut permissions = fs::metadata(path).map_err(|e| fail(&e))?.permissions();
    if permissions.readonly() {
        owner_writable(&mut permissions);
        fs::set_permissions(path, permissions).map_err(|e| fail(&e))?;
    }
    fs::File::options().write(true).open(path).and_then(|file| file.set_modified(std::time::SystemTime::now())).map_err(|e| fail(&e))
}

#[cfg(unix)]
fn owner_writable(permissions: &mut fs::Permissions) {
    use std::os::unix::fs::PermissionsExt;
    permissions.set_mode(permissions.mode() | 0o200);
}

// Windows: clears the read-only attribute of dawsu!'s own archived copy, nothing more.
#[cfg(not(unix))]
#[allow(clippy::permissions_set_readonly_false)]
fn owner_writable(permissions: &mut fs::Permissions) {
    permissions.set_readonly(false);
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
        let plan = plan_stale_cleanup(&mapset, &manifest, &active, &retained, false, &BTreeSet::new());
        assert_eq!(plan.skipped_modified, vec!["dawsu-mix-edited.wav"], "the review counts what it keeps");
        assert_eq!(plan.skipped_retained, vec!["dawsu-mix-undo.wav"]);
        let report = cleanup_stale_samples(
            &CleanupRoots { mapset_root: &mapset, data_root: &data, backups_root: &backups },
            &mut manifest,
            &active,
            &retained,
            false,
            &BTreeSet::new(),
            &|| true,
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
        let report = cleanup_stale_samples(&roots, &mut manifest, &none, &retained, true, &candidates, &|| true);
        let mut planned = plan.stale_mixes.clone();
        planned.extend(plan.mapper_samples.clone());
        assert_eq!(report.moved_to_removed, planned);
        assert_eq!(report.error, None);
        assert!(backups.join("takeover-samples").join(path_digest(&mapset.canonicalize().unwrap())).join("soft-hitclap7.wav").is_file(), "backed up first");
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
            format!(
                "osu file format v14\n\n[General]\nMode:0\n\n[Events]\n{events}\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n"
            )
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

        // A sample named without its extension still plays the file.
        fs::write(mapset.join("Target.osu"), map("Sample,1000,0,\"soft-hitclap9\",80")).unwrap();
        fs::write(mapset.join("soft-hitclap9.wav"), b"RIFFmapper").unwrap();
        let mut bare = BTreeSet::new();
        folder_keeps(&data, &mapset, &[], &mut bare).unwrap();
        assert!(bare.contains("soft-hitclap9.wav"), "{bare:?}");
    }

    fn cleanup_one(mapset: &Path, data: &Path, backups: &Path, name: &str) -> StaleCleanupReport {
        let roots = CleanupRoots { mapset_root: mapset, data_root: data, backups_root: backups };
        let none = BTreeSet::new();
        let mut manifest = ExportOwnershipManifest::default();
        cleanup_stale_samples(&roots, &mut manifest, &none, &none, true, &BTreeSet::from([name.to_string()]), &|| true)
    }

    /// An archived mapper sample is dated today, so the 30-day cap of removed-samples (run at
    /// every mapset open) does not delete an old file at once; a repeat archive of the same name
    /// keeps the earlier copy, and the backup too.
    #[test]
    fn archived_files_are_dated_today_and_never_overwrite_an_earlier_copy() {
        let scratch = Scratch::new("export-manifest-redate");
        let mapset = scratch.path("mapset");
        let data = scratch.path("data");
        let backups = scratch.path("backups");
        fs::create_dir_all(&mapset).unwrap();
        let sample = mapset.join("soft-hitclap9.wav");
        fs::write(&sample, b"RIFFfirst").unwrap();
        let sixty_days = std::time::Duration::from_secs(60 * 24 * 3600);
        fs::File::options().write(true).open(&sample).unwrap().set_modified(std::time::SystemTime::now() - sixty_days).unwrap();

        let report = cleanup_one(&mapset, &data, &backups, "soft-hitclap9.wav");
        assert_eq!((report.moved_to_removed.len(), report.error), (1, None));
        let removed = data.join("removed-samples").join(path_digest(&mapset.canonicalize().unwrap()));
        let cap = std::time::Duration::from_secs(crate::pending::REMOVED_SAMPLES_DAYS * 24 * 3600);
        crate::pending::cap_removed_samples(&data, cap, crate::pending::REMOVED_SAMPLES_BYTES);
        assert!(removed.join("soft-hitclap9.wav").is_file(), "a 60-day-old file archived today survives the cap");

        fs::write(&sample, b"RIFFsecond").unwrap();
        let again = cleanup_one(&mapset, &data, &backups, "soft-hitclap9.wav");
        assert_eq!(again.error, None);
        assert_eq!(fs::read(removed.join("soft-hitclap9.wav")).unwrap(), b"RIFFfirst");
        assert_eq!(fs::read(removed.join("soft-hitclap9-2.wav")).unwrap(), b"RIFFsecond");
        let backed = backups.join("takeover-samples").join(path_digest(&mapset.canonicalize().unwrap()));
        assert_eq!(fs::read(backed.join("soft-hitclap9.wav")).unwrap(), b"RIFFfirst");
        assert_eq!(fs::read(backed.join("soft-hitclap9-2.wav")).unwrap(), b"RIFFsecond");
    }

    /// A read-only mapper sample is archived dated today too, so the 30-day cap keeps it.
    #[test]
    fn a_read_only_file_is_archived_dated_today() {
        let scratch = Scratch::new("export-manifest-read-only");
        let mapset = scratch.path("mapset");
        let data = scratch.path("data");
        let backups = scratch.path("backups");
        fs::create_dir_all(&mapset).unwrap();
        let sample = mapset.join("soft-hitclap9.wav");
        fs::write(&sample, b"RIFFold").unwrap();
        fs::File::options()
            .write(true)
            .open(&sample)
            .unwrap()
            .set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(60 * 24 * 3600))
            .unwrap();
        let set_read_only = |path: &Path, on: bool| {
            let mut permissions = fs::metadata(path).unwrap().permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            permissions.set_readonly(on);
            fs::set_permissions(path, permissions).unwrap();
        };
        set_read_only(&sample, true);

        let report = cleanup_one(&mapset, &data, &backups, "soft-hitclap9.wav");
        let digest = path_digest(&mapset.canonicalize().unwrap());
        let archived = data.join("removed-samples").join(&digest).join("soft-hitclap9.wav");
        let cap = std::time::Duration::from_secs(crate::pending::REMOVED_SAMPLES_DAYS * 24 * 3600);
        crate::pending::cap_removed_samples(&data, cap, crate::pending::REMOVED_SAMPLES_BYTES);
        // Leaves nothing read-only behind, so the scratch folder can go.
        for path in [&sample, &archived, &backups.join("takeover-samples").join(&digest).join("soft-hitclap9.wav")] {
            if path.is_file() {
                set_read_only(path, false);
            }
        }
        assert_eq!((report.moved_to_removed.len(), report.error), (1, None));
        assert!(archived.is_file(), "a read-only 60-day-old file archived today survives the cap");
    }

    /// No backup, no move: the mapper's file stays in the mapset and the report says why.
    #[test]
    fn a_failed_backup_keeps_the_file_in_the_mapset() {
        let scratch = Scratch::new("export-manifest-backup-fails");
        let mapset = scratch.path("mapset");
        let data = scratch.path("data");
        let backups = scratch.path("backups");
        fs::create_dir_all(&mapset).unwrap();
        fs::write(&backups, b"a file where the backup folder should be").unwrap();
        fs::write(mapset.join("soft-hitclap9.wav"), b"RIFFmapper").unwrap();

        let report = cleanup_one(&mapset, &data, &backups, "soft-hitclap9.wav");
        assert!(report.moved_to_removed.is_empty());
        assert!(report.error.as_deref().is_some_and(|e| e.contains("Could not back up")), "{:?}", report.error);
        assert!(mapset.join("soft-hitclap9.wav").is_file());
    }

    /// R-UX-EXPORT-M6 review: a clean-up stopped part way reports the files it moved and why it
    /// stopped, and the rest stay in the mapset.
    #[test]
    fn a_cleanup_stopped_part_way_reports_the_moved_files_and_keeps_the_rest() {
        let scratch = Scratch::new("export-manifest-stopped-part-way");
        let mapset = scratch.path("mapset");
        let data = scratch.path("data");
        let backups = scratch.path("backups");
        fs::create_dir_all(&mapset).unwrap();
        let names = ["soft-hitclap8.wav", "soft-hitclap9.wav"];
        for name in names {
            fs::write(mapset.join(name), b"RIFFmapper").unwrap();
        }
        let roots = CleanupRoots { mapset_root: &mapset, data_root: &data, backups_root: &backups };
        let none = BTreeSet::new();
        let mut manifest = ExportOwnershipManifest::default();
        let candidates: BTreeSet<String> = names.iter().map(|n| n.to_string()).collect();
        // The map changes after the first move.
        let asked = std::cell::Cell::new(0);
        let report = cleanup_stale_samples(&roots, &mut manifest, &none, &none, true, &candidates, &|| {
            asked.set(asked.get() + 1);
            asked.get() == 1
        });
        assert_eq!(report.moved_to_removed.len(), 1, "{report:?}");
        assert_eq!(report.error.as_deref(), Some(MAP_CHANGED));
        let moved = &report.moved_to_removed[0];
        let kept: Vec<&str> = names.iter().copied().filter(|n| n != moved).collect();
        assert!(!mapset.join(moved).exists(), "the first file moved");
        assert!(mapset.join(kept[0]).is_file(), "the file after the stop stays in the mapset");
        let removed = data.join("removed-samples").join(path_digest(&mapset.canonicalize().unwrap()));
        assert!(removed.join(moved).is_file(), "the moved file is in removed-samples");
    }

    const SWEEP_MAP: &str =
        "osu file format v14\n\n[General]\nMode:MODE\n\n[TimingPoints]\n0,500,4,1,INDEX,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";

    /// The sweep's keep rules hold a mapper sample: one a sibling difficulty's dawsu! project
    /// names, one whose index a mania difficulty may use. The open difficulty's own project
    /// does not count while it is open, as in the sweep.
    #[test]
    fn mapper_samples_follow_the_sweeps_keep_rules() {
        let scratch = Scratch::new("export-manifest-sweep-rules");
        let mapset = scratch.path("mapset");
        let projects = scratch.path("projects");
        fs::create_dir_all(&mapset).unwrap();
        let open = mapset.join("Open.osu");
        let sibling = mapset.join("Sibling.osu");
        fs::write(&open, SWEEP_MAP.replace("MODE", "0").replace("INDEX", "0")).unwrap();
        fs::write(&sibling, SWEEP_MAP.replace("MODE", "0").replace("INDEX", "0")).unwrap();
        fs::write(mapset.join("Mania.osu"), SWEEP_MAP.replace("MODE", "3").replace("INDEX", "7")).unwrap();
        for (path, name) in [(&sibling, "soft-hitclap9"), (&open, "soft-hitclap6")] {
            let mut project = crate::project::Project::load(&projects, None, path).unwrap();
            let mut settings = project.settings.clone();
            settings.hidden_lanes = Some(BTreeSet::from([name.to_string()]));
            project.save(settings).unwrap();
        }
        let keep = KeepContext { project_root: Some(projects), open, presence: None };
        let candidates: BTreeSet<String> = ["soft-hitclap9.wav", "soft-hitclap7.wav", "soft-hitclap6.wav", "soft-hitclap5.wav"].map(String::from).into();

        let released = released_by_sweep_rules(&mapset, &mapset, candidates, true, &keep).unwrap();
        assert_eq!(released, BTreeSet::from(["soft-hitclap5.wav".to_string(), "soft-hitclap6.wav".to_string()]));
    }

    /// Another live dawsu! session on the mapset: the preview lists nothing to archive.
    #[test]
    fn another_live_session_keeps_every_file() {
        let scratch = Scratch::new("export-manifest-others-live");
        let mapset = scratch.path("mapset");
        let data = scratch.path("data");
        fs::create_dir_all(&mapset).unwrap();
        let mine = crate::pending::Presence::enter(&data, &mapset).unwrap();
        let keep = KeepContext { presence: Some(std::sync::Arc::new(mine)), ..Default::default() };
        assert!(!keep.others_live());
        let _other = crate::pending::Presence::enter(&data, &mapset).unwrap();
        assert!(keep.others_live(), "the other session's hold counts");
    }

    /// A difficulty that changes after the keep rules were read stops the clean-up before its
    /// next move, as the sweep's map-stamp recheck does.
    #[test]
    fn a_difficulty_change_after_the_keep_rules_were_read_stops_the_move() {
        let scratch = Scratch::new("export-manifest-stamps");
        let mapset = scratch.path("mapset");
        let data = scratch.path("data");
        let backups = scratch.path("backups");
        fs::create_dir_all(&mapset).unwrap();
        let target = mapset.join("Target.osu");
        fs::write(&target, SWEEP_MAP.replace("MODE", "0").replace("INDEX", "0")).unwrap();
        fs::write(mapset.join("soft-hitclap9.wav"), b"RIFFmapper").unwrap();
        let stamps = crate::sweep::map_stamps(&mapset);
        fs::write(&target, format!("{}// edited in osu!\n", SWEEP_MAP.replace("MODE", "0").replace("INDEX", "0"))).unwrap();

        let roots = CleanupRoots { mapset_root: &mapset, data_root: &data, backups_root: &backups };
        let none = BTreeSet::new();
        let candidates = BTreeSet::from(["soft-hitclap9.wav".to_string()]);
        let mut manifest = ExportOwnershipManifest::default();
        let still_current = || crate::sweep::map_stamps(&mapset) == stamps;
        let report = cleanup_stale_samples(&roots, &mut manifest, &none, &none, true, &candidates, &still_current);
        assert!(report.moved_to_removed.is_empty());
        assert_eq!(report.error.as_deref(), Some(MAP_CHANGED));
        assert!(mapset.join("soft-hitclap9.wav").is_file());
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
        assert_eq!(takeover_candidates(&files), BTreeSet::from(["normal-hitnormal.wav".to_string(), "soft-hitclap3.wav".to_string()]));
    }

    #[test]
    fn passthrough_preserves_wav_and_ogg_sources_only_in_source_mode() {
        let scratch = Scratch::new("passthrough");
        let ogg = scratch.path("clap.ogg");
        fs::write(&ogg, b"OggS1234").unwrap();
        assert_eq!(passthrough_single_sample(&ogg, SingleSampleFormat::Source), Some(("ogg".into(), b"OggS1234".to_vec())));
        assert_eq!(passthrough_single_sample(&ogg, SingleSampleFormat::MatchMixFormat), None);
    }

    fn temporaries(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> =
            fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).filter(|n| n.ends_with(".tmp")).collect();
        names.sort();
        names
    }

    fn manifest_owning(name: &str) -> ExportOwnershipManifest {
        ExportOwnershipManifest { version: MANIFEST_VERSION, owned_samples: BTreeMap::from([(name.to_string(), "00".to_string())]), ..Default::default() }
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

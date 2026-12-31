//! Immutable first-open snapshots of a mapset's `.osu` files so the mapper
//! can revert the whole mapset to its original state after saving edits.

pub(crate) mod created;
mod delete;
mod jobs;
#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/original_snapshot/process_tests.rs"]
mod process_tests;
pub(crate) mod recovery_set;
use crate::pending::mapset_key;
use dawsu_foundation::digest::sha256_hex;
pub use delete::{DeletePreview, DeletedDifficulty};
pub(crate) use jobs::{Completion, RestoreState};
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// The name of a mapset's folder, for the mapper.
pub(crate) fn folder_name(folder: &Path) -> String {
    let folder = folder.canonicalize().unwrap_or_else(|_| folder.to_path_buf());
    folder.file_name().map_or_else(|| dawsu_foundation::display_path(&folder), |name| name.to_string_lossy().into_owned())
}

/// Why nothing is written to a mapset where a write was cut off ([`crate::export::transaction::settle`]).
pub(crate) fn interrupted(folder: &Path) -> String {
    format!("{INTERRUPTED}. Writing to {} was cut off. Open that map in dawsu! to sort it out.", folder_name(folder))
}

pub(crate) const INTERRUPTED: &str = "Interrupted mapset change";

pub(crate) fn lock(data: &Path, folder: &Path) -> Result<std::fs::File, String> {
    let (file, marker) = acquire_for_save(data, folder)?;
    if marker.try_exists().map_err(err)? {
        return Err(interrupted(folder));
    }
    Ok(file)
}

// Only Save can validate a previous Save journal. Other writers use lock.
pub(crate) fn acquire_for_save(data: &Path, folder: &Path) -> Result<(std::fs::File, PathBuf), String> {
    let dir = data.join("mapset-locks");
    std::fs::create_dir_all(&dir).map_err(err)?;
    let path = dir.join(mapset_key(&folder.canonicalize().map_err(err)?));
    let file = std::fs::OpenOptions::new().create(true).truncate(false).read(true).write(true).open(&path).map_err(err)?;
    file.lock().map_err(err)?;
    Ok((file, path.with_extension("journal")))
}

pub(crate) fn writer(data: &Path, folder: &Path) -> Result<std::fs::File, String> {
    let guard = lock(data, folder)?;
    capture_locked(data, folder)?;
    Ok(guard)
}

use dawsu_foundation::safe_write;
use dawsu_osu_format::OsuFile;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// The list of the original files, written last: without it a snapshot counts as not there.
pub(crate) const META_FILE: &str = "snapshot-meta.json";
const PRE_REVERT_META_FILE: &str = "pre-revert-meta.json";
const PRE_REVERT_PREFIX: &str = "pre-revert-";

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct BeatmapIds {
    beatmap_id: Option<String>,
    beatmap_set_id: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct SnapshotMeta {
    created_unix_ms: u64,
    snapshot_date: String,
    files: BTreeMap<String, BeatmapIds>,
    #[serde(default)]
    hashes: BTreeMap<String, String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PreRevertMeta {
    #[serde(default)]
    inventory: Option<recovery_set::Inventory>,
    mapset_key: String,
    created_unix_ms: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotPreview {
    pub snapshot_date: String,
    pub existing_files: Vec<String>,
    pub deleted_files: Vec<String>,
    pub can_undo_revert: bool,
    pub legacy: bool,
    pub set_aside: Vec<String>,
    pub active: Option<String>,
    pub reopen: Option<String>,
    fingerprint: String,
}

fn canonical_mapset_key(mapset_folder: &Path) -> String {
    let key_path = mapset_folder.canonicalize().unwrap_or_else(|_| mapset_folder.to_path_buf());
    mapset_key(&key_path)
}

pub(crate) fn snapshot_dir(data_root: &Path, mapset_folder: &Path) -> PathBuf {
    data_root.join("original-snapshots").join(canonical_mapset_key(mapset_folder))
}

fn now_unix_ms() -> u128 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis()
}

fn format_unix_date(unix_ms: u64) -> String {
    let days = (unix_ms / 86_400_000) as i64;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = y + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}")
}

fn read_beatmap_ids(bytes: &[u8]) -> BeatmapIds {
    let file = OsuFile::from_bytes(bytes.to_vec());
    let clean = |key: &str| file.value("Metadata", key).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
    BeatmapIds { beatmap_id: clean("BeatmapID"), beatmap_set_id: clean("BeatmapSetID") }
}

/// The id of an uploaded map. osu! writes 0 or -1 before the upload.
fn real_id(id: &Option<String>) -> Option<&str> {
    id.as_deref().filter(|id| !matches!(*id, "0" | "-1"))
}

/// `bytes`, with the ids of `current` that osu! gave the map after the snapshot, which had `first`:
/// without them osu! would take the map for a new one and upload it a second time.
fn with_uploaded_ids(bytes: Vec<u8>, current: &[u8], first: &BeatmapIds) -> Result<Vec<u8>, String> {
    let (old, now) = (read_beatmap_ids(&bytes), read_beatmap_ids(current));
    let ids = [
        ("BeatmapID", [&first.beatmap_id, &old.beatmap_id], &now.beatmap_id),
        ("BeatmapSetID", [&first.beatmap_set_id, &old.beatmap_set_id], &now.beatmap_set_id),
    ];
    let missing = ids.into_iter().filter(|(_, had, _)| had.iter().all(|id| real_id(id).is_none()));
    let missing: Vec<_> = missing.filter_map(|(key, _, now)| Some((key, real_id(now)?))).collect();
    if missing.is_empty() {
        return Ok(bytes);
    }
    let mut file = OsuFile::from_bytes(bytes);
    for (key, id) in missing {
        file.set_value("Metadata", key, id).map_err(|e| format!("Keeping {key}: {e:?}"))?;
    }
    Ok(file.bytes_to_write())
}

fn osu_entries(folder: &Path) -> Result<Vec<(String, PathBuf)>, String> {
    recovery_set::directory(folder)?;
    let entries = std::fs::read_dir(folder).map_err(|e| format!("Reading {}: {e}", folder.display()))?;
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry.map_err(err)?;
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("osu"))
            && let Some(name) = path.file_name().and_then(|n| n.to_str())
        {
            recovery_set::regular(&path)?;
            files.push((name.to_owned(), path));
        }
    }
    let mut names = BTreeSet::new();
    if files.iter().any(|(name, _)| !names.insert(name.to_ascii_lowercase())) {
        return Err("Ambiguous difficulty filenames differing only by case.".into());
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(files)
}

fn find_matching_name<'a>(names: impl IntoIterator<Item = &'a str>, target: &str) -> Option<&'a str> {
    let mut ci_match = None;
    for candidate in names {
        if candidate == target {
            return Some(candidate);
        }
        if ci_match.is_none() && candidate.eq_ignore_ascii_case(target) {
            ci_match = Some(candidate);
        }
    }
    ci_match
}

fn find_entry<'a, T>(files: &'a BTreeMap<String, T>, name: &str) -> Option<&'a T> {
    if let Some(exact) = files.get(name) {
        return Some(exact);
    }
    files.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v)
}

fn meta_from_osu_entries(entries: &[(String, PathBuf)], unix_ms: u64) -> Result<SnapshotMeta, String> {
    let mut files = BTreeMap::new();
    for (name, path) in entries {
        let bytes = std::fs::read(path).map_err(|e| format!("Reading snapshot {name}: {e}"))?;
        files.insert(name.clone(), read_beatmap_ids(&bytes));
    }
    Ok(SnapshotMeta { created_unix_ms: unix_ms, snapshot_date: format_unix_date(unix_ms), hashes: Default::default(), files })
}

fn verified_meta(dir: &Path, originals: &[(String, PathBuf)]) -> Result<SnapshotMeta, String> {
    let meta: SnapshotMeta = serde_json::from_slice(&std::fs::read(dir.join(META_FILE)).map_err(err)?).map_err(err)?;
    if originals.len() != meta.files.len() {
        return Err("Incomplete original snapshot".into());
    }
    for (name, path) in originals {
        if find_entry(&meta.files, name).is_none()
            || (!meta.hashes.is_empty() && find_entry(&meta.hashes, name) != Some(&sha256_hex(&std::fs::read(path).map_err(err)?)))
        {
            return Err(format!("Damaged original snapshot: {name}"));
        }
    }
    Ok(meta)
}

fn verify_mapset_identity(meta: &SnapshotMeta, current_files: &[(String, Vec<u8>)]) -> Result<(), String> {
    let mismatch = || format!("This mapset looks like a different download than the one dawsu! saved on {}.", meta.snapshot_date);
    let mut uploads: BTreeSet<String> = meta.files.values().filter_map(|ids| real_id(&ids.beatmap_set_id)).map(str::to_owned).collect();
    for (cur_name, cur_bytes) in current_files {
        let cur_ids = read_beatmap_ids(cur_bytes);
        let snap_entry = find_entry(&meta.files, cur_name);
        if let Some(cur_set_id) = cur_ids.beatmap_set_id.as_deref() {
            let matches = match snap_entry.and_then(|snap| real_id(&snap.beatmap_set_id)) {
                Some(id) => id == cur_set_id,
                // It was not uploaded then. Now it has the id of the others, or the first one that any of them has.
                None => real_id(&cur_ids.beatmap_set_id).is_none_or(|id| uploads.is_empty() || uploads.contains(id)),
            };
            if !matches {
                return Err(mismatch());
            }
            uploads.extend(real_id(&cur_ids.beatmap_set_id).map(str::to_owned));
        }
        if let Some(cur_id) = cur_ids.beatmap_id.as_deref()
            && let Some(snap) = snap_entry
            && real_id(&snap.beatmap_id).is_some_and(|id| id != cur_id)
        {
            return Err(mismatch());
        }
    }
    Ok(())
}

/// Maximum `.osu` files in a single folder to auto-snapshot (prevents copying thousands of
/// unrelated beatmaps if a user opens a loose `.osu` inside a giant folder).
const MAX_MAPSET_OSU_FILES: usize = 64;

/// Captures an immutable first-open snapshot of every `.osu` file in `mapset_folder`
/// under `data_root/original-snapshots/<key>/` along with `snapshot-meta.json`.
/// If a snapshot already exists with `.osu` files, it is left untouched and returns `Ok(false)`.
pub(crate) fn capture_once(data_root: &Path, mapset_folder: &Path) -> Result<bool, String> {
    // Published originals are immutable. Reopening must not wait behind a
    // detached sample sweep just to read them. Writers still reserve the mapset.
    if has_snapshot(data_root, mapset_folder) {
        return Ok(false);
    }
    let _guard = lock(data_root, mapset_folder)?;
    capture_locked(data_root, mapset_folder)
}
pub(crate) fn capture_locked(data: &Path, folder: &Path) -> Result<bool, String> {
    let dir = snapshot_dir(data, folder);
    if dir.join(META_FILE).try_exists().map_err(err)? {
        verified_meta(&dir, &osu_entries(&dir)?)?;
        return Ok(false);
    }
    let files = osu_entries(folder)?;
    if files.len() > MAX_MAPSET_OSU_FILES {
        return Err("Too many difficulties to back up safely.".into());
    }
    std::fs::create_dir_all(&dir).map_err(err)?;
    recovery_set::directory(&dir)?;
    let mut meta = meta_from_osu_entries(&files, now_unix_ms() as u64)?;
    for (name, path) in &files {
        let bytes = std::fs::read(path).map_err(err)?;
        let dest = dir.join(name);
        if !dest.try_exists().map_err(err)? {
            safe_write::create(&dest, &bytes).map_err(err)?;
        }
        recovery_set::regular(&dest)?;
        if std::fs::read(dest).map_err(err)? != bytes {
            return Err(format!("Incomplete snapshot differs: {name}"));
        }
        meta.hashes.insert(name.clone(), sha256_hex(&bytes));
    }
    if osu_entries(&dir)?.len() != files.len() || osu_entries(folder)? != files {
        return Err("Snapshot file list changed".into());
    }
    for (name, path) in &files {
        if find_entry(&meta.hashes, name) != Some(&sha256_hex(&std::fs::read(path).map_err(err)?)) {
            return Err(format!("Changed while capturing {name}"));
        }
    }
    safe_write::create(&dir.join(META_FILE), &serde_json::to_vec(&meta).map_err(err)?).map_err(err)?;
    Ok(true)
}
fn has_snapshot(data: &Path, folder: &Path) -> bool {
    let dir = snapshot_dir(data, folder);
    osu_entries(&dir).and_then(|files| verified_meta(&dir, &files)).is_ok()
}

fn find_pre_revert_backups(data_root: &Path, mapset_folder: &Path) -> Vec<(u128, PathBuf)> {
    let key = canonical_mapset_key(mapset_folder);
    let backups_root = data_root.join("backups");
    let Ok(entries) = std::fs::read_dir(&backups_root) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else { continue };
        let Some(suffix) = name_str.strip_prefix(PRE_REVERT_PREFIX) else {
            continue;
        };
        let Ok(ts) = suffix.parse::<u128>() else {
            continue;
        };
        let Ok(meta_bytes) = std::fs::read(path.join(PRE_REVERT_META_FILE)) else {
            continue;
        };
        let Ok(meta) = serde_json::from_slice::<PreRevertMeta>(&meta_bytes) else {
            continue;
        };
        if meta.mapset_key != key {
            continue;
        }
        if osu_entries(&path).is_ok_and(|files| !files.is_empty()) {
            found.push((ts, path));
        }
    }
    found.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    // Undo is single-use. Never fall through to an older backup after consuming it.
    if found.last().is_some_and(|(_, dir)| dir.join("undone").try_exists().unwrap_or(true)) {
        found.clear();
    }
    found
}

/// Returns true if an unconsumed `pre-revert-*` backup exists for `mapset_folder`.
pub(crate) fn has_pre_revert_backup(data_root: &Path, mapset_folder: &Path) -> bool {
    !find_pre_revert_backups(data_root, mapset_folder).is_empty()
}

pub(crate) fn undo_legacy(data: &Path, folder: &Path) -> Option<bool> {
    let dir = undo_source(data, folder)?;
    let meta: PreRevertMeta = serde_json::from_slice(&std::fs::read(dir.join(PRE_REVERT_META_FILE)).ok()?).ok()?;
    Some(meta.inventory.is_none())
}
pub(crate) fn undo_source(data_root: &Path, folder: &Path) -> Option<PathBuf> {
    find_pre_revert_backups(data_root, folder).pop().map(|(_, path)| path)
}

/// Inspects the original snapshot against the current mapset folder without modifying anything.
pub(crate) fn preview(data_root: &Path, mapset_folder: &Path) -> Result<SnapshotPreview, String> {
    let dir = snapshot_dir(data_root, mapset_folder);
    let originals = osu_entries(&dir)?;
    if originals.is_empty() {
        return Err("No original snapshot is saved for this mapset.".into());
    }
    let meta = verified_meta(&dir, &originals)?;
    let current = osu_entries(mapset_folder)?;
    let current_names: Vec<&str> = current.iter().map(|(n, _)| n.as_str()).collect();
    let mut existing_files = Vec::new();
    let mut deleted_files = Vec::new();
    for (name, _) in originals {
        if find_matching_name(current_names.iter().copied(), &name).is_some() {
            existing_files.push(name);
        } else {
            deleted_files.push(name);
        }
    }
    let mut set_aside = Vec::new();
    let mut hashes = BTreeMap::new();
    let created = created_maps(data_root, mapset_folder)?;
    for (name, path) in current {
        let hash = sha256_hex(&std::fs::read(path).map_err(err)?);
        if find_entry(&meta.files, &name).is_none()
            && let Some(expected) = find_entry(&created, &name)
        {
            if expected != &hash {
                return Err(format!("Externally changed difficulty: {name}"));
            }
            set_aside.push(name.clone());
        }
        hashes.insert(name, hash);
    }
    let legacy = meta.hashes.is_empty();
    Ok(SnapshotPreview {
        legacy,
        set_aside,
        active: None,
        reopen: existing_files.first().cloned(),
        fingerprint: sha256_hex(&serde_json::to_vec(&hashes).map_err(err)?),
        snapshot_date: meta.snapshot_date,
        existing_files,
        deleted_files,
        can_undo_revert: has_pre_revert_backup(data_root, mapset_folder),
    })
}

fn create_unique_backup_dir(backups_root: &Path, prefix: &str) -> Result<(u128, PathBuf), String> {
    std::fs::create_dir_all(backups_root).map_err(|e| format!("Creating backup root folder: {e}"))?;
    let mut ts = now_unix_ms();
    loop {
        let dir = backups_root.join(format!("{prefix}{ts}"));
        match std::fs::create_dir(&dir) {
            Ok(()) => return Ok((ts, dir)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => ts += 1,
            Err(e) => return Err(format!("Creating backup folder: {e}")),
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn restore_from_dir(
    data_root: &Path,
    mapset_folder: &Path,
    source_dir: &Path,
    source_meta: &SnapshotMeta,
    include_deleted: &[String],
    active: Option<String>,
    remove: &[String],
    write_backup_meta: bool,
) -> Result<usize, String> {
    let sources = osu_entries(source_dir)?;
    if sources.is_empty() {
        return Err("No snapshot files are available to restore.".into());
    }

    let current_entries = osu_entries(mapset_folder)?;
    let mut current_files = Vec::with_capacity(current_entries.len());
    for (name, path) in &current_entries {
        let bytes = std::fs::read(path).map_err(|e| format!("Reading {name} before restore: {e}"))?;
        current_files.push((name.clone(), bytes));
    }

    verify_mapset_identity(source_meta, &current_files)?;

    let mut plan: Vec<(String, Vec<u8>, Option<Vec<u8>>)> = Vec::new();
    for (name, src_path) in sources {
        let existing = current_files
            .iter()
            .find(|(cur_name, _)| cur_name == &name)
            .or_else(|| current_files.iter().find(|(cur_name, _)| cur_name.eq_ignore_ascii_case(&name)));
        let (target_name, prev_bytes) = if let Some((cur_name, cur_bytes)) = existing {
            (cur_name.clone(), Some(cur_bytes.clone()))
        } else if !write_backup_meta || include_deleted.iter().any(|wanted| wanted.eq_ignore_ascii_case(&name)) {
            (name.clone(), None)
        } else {
            continue;
        };
        let orig_bytes = std::fs::read(&src_path).map_err(|e| format!("Reading snapshot {name}: {e}"))?;
        plan.push((target_name, orig_bytes, prev_bytes));
    }

    if plan.is_empty() && remove.is_empty() {
        return Ok(0);
    }

    let (_, backup_dir) = create_unique_backup_dir(&data_root.join("backups"), if write_backup_meta { PRE_REVERT_PREFIX } else { "pre-undo-revert-" })?;
    recovery_set::Restore {
        data: data_root,
        folder: mapset_folder,
        source: source_dir,
        backup: &backup_dir,
        current: &current_files,
        reverting: write_backup_meta,
        active,
    }
    .run(plan, remove)
}

fn created_maps(data: &Path, folder: &Path) -> Result<BTreeMap<String, String>, String> {
    let path = snapshot_dir(data, folder).join("created.json");
    recovery_set::optional(&path)?.map(|b| serde_json::from_slice(&b).map_err(err)).unwrap_or_else(|| Ok(Default::default()))
}

/// Test fixtures simulate an exclusive create or a write over dawsu!'s last version.
#[cfg(test)]
pub(crate) fn record_map(data: &Path, path: &Path, new: bool) -> Result<(), String> {
    let maps = created_maps(data, path.parent().unwrap())?;
    let previous = find_entry(&maps, path.file_name().unwrap().to_str().unwrap()).cloned().unwrap_or_default();
    created::Write { before: (!new).then_some(previous), after: sha256_hex(&std::fs::read(path).map_err(err)?) }.record(data, path)
}

/// Backs up current `.osu` files to `data_root/backups/pre-revert-<unix_ms>/` and
/// restores the original snapshot bytes into `mapset_folder` for existing `.osu` files
/// (plus any deleted `.osu` files explicitly listed in `include_deleted`).
#[cfg(test)]
pub(crate) fn restore_with_options(data_root: &Path, mapset_folder: &Path, include_deleted: &[String]) -> Result<usize, String> {
    let _guard = lock(data_root, mapset_folder)?;
    let dir = snapshot_dir(data_root, mapset_folder);
    let originals = osu_entries(&dir)?;
    if originals.is_empty() {
        return Err("No original snapshot is saved for this mapset.".into());
    }
    let meta = verified_meta(&dir, &originals)?;
    restore_from_dir(data_root, mapset_folder, &dir, &meta, include_deleted, None, &[], true)
}

/// Revert as the window does it, which also takes these difficulties of dawsu!'s out.
#[cfg(test)]
pub(crate) fn revert_setting_aside(data_root: &Path, mapset_folder: &Path, remove: &[String]) -> Result<usize, String> {
    let _guard = lock(data_root, mapset_folder)?;
    let dir = snapshot_dir(data_root, mapset_folder);
    let meta = verified_meta(&dir, &osu_entries(&dir)?)?;
    restore_from_dir(data_root, mapset_folder, &dir, &meta, &[], None, remove, true)
}

/// Convenience wrapper for `restore_with_options` that keeps deleted difficulties deleted.
#[cfg(test)]
pub(crate) fn restore(data_root: &Path, mapset_folder: &Path) -> Result<usize, String> {
    restore_with_options(data_root, mapset_folder, &[])
}

/// Restores existing `.osu` files from the newest `pre-revert-*` backup folder for
/// `mapset_folder` through the same safe restore path.
#[cfg(test)]
pub(crate) fn undo_revert(data_root: &Path, mapset_folder: &Path) -> Result<usize, String> {
    let _guard = lock(data_root, mapset_folder)?;
    let Some((ts, backup_dir)) = find_pre_revert_backups(data_root, mapset_folder).pop() else {
        return Err("No pre-revert backup is available for this mapset.".into());
    };
    let originals = osu_entries(&backup_dir)?;
    let meta = meta_from_osu_entries(&originals, ts as u64)?;
    restore_from_dir(data_root, mapset_folder, &backup_dir, &meta, &[], None, &[], false)
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/original_snapshot.rs"]
mod tests;

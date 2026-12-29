//! Immutable first-open snapshots of a mapset's `.osu` files so the mapper
//! can revert the whole mapset to its original state after saving edits.

pub(crate) mod created;
mod delete;
mod jobs;
#[cfg(test)]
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
pub(crate) fn record_map(data: &Path, path: &Path, new: bool) -> Result<(), String> {
    let folder = path.parent().ok_or("Missing mapset folder")?;
    let name = path.file_name().and_then(|n| n.to_str()).ok_or("Invalid difficulty name")?;
    let mut maps = created_maps(data, folder)?;
    let history = snapshot_dir(data, folder).join("after-revert.json");
    if let Some(b) = recovery_set::optional(&history)? {
        let mut state: recovery_set::Expected = serde_json::from_slice(&b).map_err(err)?;
        state.maps.retain(|n, _| !n.eq_ignore_ascii_case(name));
        state.maps.insert(name.to_owned(), Some(sha256_hex(&std::fs::read(path).map_err(err)?)));
        safe_write::write_new(&history, &serde_json::to_vec(&state).map_err(err)?).map_err(err)?;
    }
    recovery_set::update_records(data, folder)?;
    if new || find_entry(&maps, name).is_some() {
        maps.retain(|n, _| !n.eq_ignore_ascii_case(name));
        maps.insert(name.to_owned(), sha256_hex(&std::fs::read(path).map_err(err)?));
        safe_write::write_new(&snapshot_dir(data, folder).join("created.json"), &serde_json::to_vec(&maps).map_err(err)?).map_err(err)?;
    }
    Ok(())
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
mod tests {
    use super::*;
    use crate::tests::wait;
    use crate::{Application, Preferences, pending};
    use dawsu_foundation::digest::sha256_hex;
    use dawsu_test_support::Scratch;
    use std::time::{Duration, Instant};

    #[test]
    fn created_map_recreated_after_revert_restores_tracking() {
        let scratch = Scratch::new("undo-created");
        let data = scratch.path("data");
        let folder = scratch.path("maps");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("original.osu"), b"original").unwrap();
        capture_once(&data, &folder).unwrap();
        let path = folder.join("Hitsounds.osu");
        std::fs::write(&path, b"first").unwrap();
        record_map(&data, &path, true).unwrap();
        revert_setting_aside(&data, &folder, &["Hitsounds.osu".into()]).unwrap();
        std::fs::write(&path, b"second").unwrap();
        record_map(&data, &path, true).unwrap();
        undo_revert(&data, &folder).unwrap();
        assert_eq!(std::fs::read(path).unwrap(), b"first");
        assert_eq!(preview(&data, &folder).unwrap().set_aside, ["Hitsounds.osu"]);
    }

    #[test]
    fn case_renamed_created_map_remains_tracked() {
        let scratch = Scratch::new("undo-case");
        let data = scratch.path("data");
        let folder = scratch.path("maps");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("original.osu"), b"original").unwrap();
        capture_once(&data, &folder).unwrap();
        let path = folder.join("Hitsounds.osu");
        std::fs::write(&path, b"first").unwrap();
        record_map(&data, &path, true).unwrap();
        std::fs::rename(&path, folder.join("HITSOUNDS.osu")).unwrap();
        assert_eq!(preview(&data, &folder).unwrap().set_aside, ["HITSOUNDS.osu"]);
    }

    #[test]
    fn both_ownership_records_and_replaced_audio_round_trip() {
        let scratch = Scratch::new("restore-records");
        let data = scratch.path("data");
        let folder = scratch.path("maps");
        std::fs::create_dir_all(&folder).unwrap();
        let folder = folder.canonicalize().unwrap();
        let path = folder.join("diff.osu");
        std::fs::write(&path, b"original").unwrap();
        capture_once(&data, &folder).unwrap();
        std::fs::write(&path, b"edited").unwrap();
        let ledger = pending::Pending::for_mapset(&data, &folder).ledger().unwrap();
        let manifest = crate::export_manifest::manifest_path(&data, &folder);
        let write = |bytes: &[u8]| {
            std::fs::write(folder.join("Mix.wav"), bytes).unwrap();
            let sample = pending::PendingSample { name: "Mix.wav".into(), sha256: sha256_hex(bytes) };
            ledger.update(|list| *list = vec![sample]).unwrap();
            let mut direct = crate::ExportOwnershipManifest::default();
            direct.owned_samples.insert("Mix.wav".into(), sha256_hex(bytes));
            crate::export_manifest::save_manifest(&data, &folder, &direct).unwrap();
        };
        write(b"first");
        let before = std::fs::read(&manifest).unwrap();
        let pending_before = ledger.scoped(|p| Ok(std::fs::read(p).unwrap())).unwrap();
        restore(&data, &folder).unwrap();
        write(b"second");
        recovery_set::update_records(&data, &folder).unwrap();
        let current_manifest = std::fs::read(&manifest).unwrap();
        let current_ledger = ledger.scoped(|p| Ok(std::fs::read(p).unwrap())).unwrap();
        let mix = folder.join("Mix.wav");
        std::fs::write(&mix, b"outside edit").unwrap();
        assert!(undo_revert(&data, &folder).unwrap_err().contains("External sample change"));
        assert_eq!(std::fs::read(&mix).unwrap(), b"outside edit");
        assert_eq!(std::fs::read(&path).unwrap(), b"original");
        assert_eq!(std::fs::read(&manifest).unwrap(), current_manifest);
        assert_eq!(ledger.scoped(|p| Ok(std::fs::read(p).unwrap())).unwrap(), current_ledger);
        // Returning the file to its last known bytes must allow the same backup to be retried.
        std::fs::write(&mix, b"second").unwrap();
        undo_revert(&data, &folder).unwrap();
        assert!(!has_pre_revert_backup(&data, &folder));
        assert_eq!(std::fs::read(path).unwrap(), b"edited");
        assert_eq!(std::fs::read(&mix).unwrap(), b"first");
        assert_eq!(std::fs::read(manifest).unwrap(), before);
        assert_eq!(ledger.scoped(|p| Ok(std::fs::read(p).unwrap())).unwrap(), pending_before);
    }
    #[test]
    fn partial_snapshot_and_interrupted_transaction_are_not_ready() {
        let scratch = Scratch::new("partial-original");
        let data = scratch.path("data");
        let folder = scratch.path("map");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("a.osu"), b"current").unwrap();
        let dir = snapshot_dir(&data, &folder);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.osu"), b"different").unwrap();
        assert!(!has_snapshot(&data, &folder));
        assert!(writer(&data, &folder).is_err());
        let marker = data.join("mapset-locks").join(canonical_mapset_key(&folder)).with_extension("journal");
        std::fs::write(marker, b"incomplete").unwrap();
        assert!(lock(&data, &folder).is_err());
    }

    #[test]
    fn capture_once_is_immutable_and_restore_creates_pre_revert_backup() {
        let scratch = Scratch::new("orig-snap-immutable");
        let data_root = scratch.path("data");
        let mapset = scratch.path("mapset");
        std::fs::create_dir_all(&mapset).unwrap();

        let osu_a = mapset.join("DiffA.osu");
        let orig_bytes = b"osu file format v14\n[HitObjects]\n100,100,1000,1,0,0:0:0:0:\n";
        std::fs::write(&osu_a, orig_bytes).unwrap();

        assert!(!has_snapshot(&data_root, &mapset));
        assert!(capture_once(&data_root, &mapset).unwrap());
        assert!(has_snapshot(&data_root, &mapset));
        assert!(snapshot_dir(&data_root, &mapset).join(META_FILE).exists());

        // Modify the .osu file on disk; second capture_once must NOT overwrite the snapshot.
        let edited_bytes = b"osu file format v14\n[HitObjects]\n200,200,2000,1,2,0:0:0:80:\n";
        std::fs::write(&osu_a, edited_bytes).unwrap();
        assert!(!capture_once(&data_root, &mapset).unwrap());

        // Restore must back up edited_bytes to data/backups/pre-revert-* and restore orig_bytes.
        let count = restore(&data_root, &mapset).unwrap();
        assert_eq!(count, 1);
        assert_eq!(std::fs::read(&osu_a).unwrap(), orig_bytes);

        let backups_root = data_root.join("backups");
        let pre_revert_dirs: Vec<_> =
            std::fs::read_dir(&backups_root).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("pre-revert-")).collect();
        assert_eq!(pre_revert_dirs.len(), 1);
        let backed_up = pre_revert_dirs[0].path().join("DiffA.osu");
        assert_eq!(std::fs::read(&backed_up).unwrap(), edited_bytes);
    }

    #[test]
    fn deleted_diff_stays_deleted_unless_explicitly_included() {
        let scratch = Scratch::new("orig-snap-deleted-diff");
        let data_root = scratch.path("data");
        let mapset = scratch.path("mapset");
        std::fs::create_dir_all(&mapset).unwrap();

        let osu_a = mapset.join("Easy.osu");
        let osu_b = mapset.join("Hard.osu");
        let orig_a = b"osu file format v14\n[Metadata]\nBeatmapID:101\nBeatmapSetID:555\n[HitObjects]\n100,100,1000,1,0,0:0:0:0:\n";
        let orig_b = b"osu file format v14\n[Metadata]\nBeatmapID:102\nBeatmapSetID:555\n[HitObjects]\n200,200,2000,1,0,0:0:0:0:\n";
        std::fs::write(&osu_a, orig_a).unwrap();
        std::fs::write(&osu_b, orig_b).unwrap();

        assert!(capture_once(&data_root, &mapset).unwrap());

        let edited_a = b"osu file format v14\n[Metadata]\nBeatmapID:101\nBeatmapSetID:555\n[HitObjects]\n100,100,1000,1,2,0:0:0:90:\n";
        std::fs::write(&osu_a, edited_a).unwrap();
        std::fs::remove_file(&osu_b).unwrap();

        let info = preview(&data_root, &mapset).unwrap();
        assert_eq!(info.existing_files, vec!["Easy.osu"]);
        assert_eq!(info.deleted_files, vec!["Hard.osu"]);
        assert!(!info.can_undo_revert);

        // Default revert restores Easy.osu and leaves Hard.osu deleted.
        let count = restore(&data_root, &mapset).unwrap();
        assert_eq!(count, 1);
        assert_eq!(std::fs::read(&osu_a).unwrap(), orig_a);
        assert!(!osu_b.exists(), "deleted difficulty must stay deleted by default");

        // Opting in brings Hard.osu back as well.
        std::fs::write(&osu_a, edited_a).unwrap();
        let count = restore_with_options(&data_root, &mapset, &["Hard.osu".to_owned()]).unwrap();
        assert_eq!(count, 2);
        assert_eq!(std::fs::read(&osu_a).unwrap(), orig_a);
        assert_eq!(std::fs::read(&osu_b).unwrap(), orig_b);
    }

    #[test]
    fn different_beatmap_set_id_refuses_revert_and_writes_nothing() {
        let scratch = Scratch::new("orig-snap-mismatch-set-id");
        let data_root = scratch.path("data");
        let mapset = scratch.path("mapset");
        std::fs::create_dir_all(&mapset).unwrap();

        let osu_a = mapset.join("DiffA.osu");
        let orig = b"osu file format v14\n[Metadata]\nTitle:Song\nBeatmapID:1001\nBeatmapSetID:4200\n[HitObjects]\n100,100,1000,1,0,0:0:0:0:\n";
        std::fs::write(&osu_a, orig).unwrap();
        assert!(capture_once(&data_root, &mapset).unwrap());

        let date = preview(&data_root, &mapset).unwrap().snapshot_date;
        let other = b"osu file format v14\n[Metadata]\nTitle:Song\nBeatmapID:1001\nBeatmapSetID:9999\n[HitObjects]\n200,200,2000,1,8,0:0:0:0:\n";
        std::fs::write(&osu_a, other).unwrap();

        let err = restore(&data_root, &mapset).unwrap_err();
        assert_eq!(err, format!("This mapset looks like a different download than the one dawsu! saved on {date}."));
        assert_eq!(std::fs::read(&osu_a).unwrap(), other);
        assert!(!data_root.join("backups").exists(), "refused revert must create no backup");
    }

    #[test]
    fn a_map_uploaded_after_the_snapshot_can_be_reverted_and_keeps_its_ids() {
        let scratch = Scratch::new("orig-snap-uploaded");
        let data = scratch.path("data");
        let mapset = scratch.path("mapset");
        std::fs::create_dir_all(&mapset).unwrap();
        let osu = mapset.join("DiffA.osu");
        let text = |id: &str, set_id: &str, hit: &str| {
            format!("osu file format v14\r\n\r\n[Metadata]\r\nTitle:Song\r\nBeatmapID:{id}\r\nBeatmapSetID:{set_id}\r\n\r\n[HitObjects]\r\n{hit}\r\n")
        };
        let (old_hit, new_hit) = ("100,100,1000,1,0,0:0:0:0:", "100,100,1000,1,8,0:0:0:0:");
        std::fs::write(&osu, text("0", "-1", old_hit)).unwrap();
        assert!(capture_once(&data, &mapset).unwrap());
        let edited = text("1001", "4200", new_hit);
        std::fs::write(&osu, &edited).unwrap();

        assert_eq!(restore(&data, &mapset), Ok(1));
        assert_eq!(std::fs::read_to_string(&osu).unwrap(), text("1001", "4200", old_hit), "the old hits with the ids of the upload");
        assert_eq!(undo_revert(&data, &mapset), Ok(1));
        assert_eq!(std::fs::read_to_string(&osu).unwrap(), edited);
    }

    /// Writes difficulties that have nothing but a set id.
    fn with_set_ids(mapset: &Path, files: &[(&str, &str)]) {
        for (name, set_id) in files {
            std::fs::write(mapset.join(name), format!("osu file format v14\n\n[Metadata]\nBeatmapSetID:{set_id}\n")).unwrap();
        }
    }

    #[test]
    fn a_difficulty_of_another_upload_is_not_reverted() {
        let scratch = Scratch::new("orig-snap-other-upload");
        let (data, mapset) = (scratch.path("data"), scratch.path("mapset"));
        std::fs::create_dir_all(&mapset).unwrap();
        with_set_ids(&mapset, &[("A.osu", "4200"), ("B.osu", "-1")]);
        assert!(capture_once(&data, &mapset).unwrap());
        with_set_ids(&mapset, &[("B.osu", "9999")]);
        assert!(restore(&data, &mapset).unwrap_err().contains("different download"));
        with_set_ids(&mapset, &[("B.osu", "4200")]);
        assert_eq!(restore(&data, &mapset), Ok(2), "B was uploaded to the same mapset later");

        // Nothing was uploaded at the first opening.
        let (data, mapset) = (scratch.path("data-2"), scratch.path("mapset-2"));
        std::fs::create_dir_all(&mapset).unwrap();
        with_set_ids(&mapset, &[("A.osu", "-1"), ("B.osu", "-1")]);
        assert!(capture_once(&data, &mapset).unwrap());
        with_set_ids(&mapset, &[("A.osu", "4200"), ("B.osu", "9999")]);
        assert!(restore(&data, &mapset).unwrap_err().contains("different download"));
        with_set_ids(&mapset, &[("B.osu", "4200")]);
        assert_eq!(restore(&data, &mapset), Ok(2), "both were uploaded later, to one mapset");
    }

    #[test]
    fn undo_takes_out_a_difficulty_that_revert_brought_back_without_ids() {
        let scratch = Scratch::new("orig-snap-undo-brought-back");
        let (data, mapset) = (scratch.path("data"), scratch.path("mapset"));
        std::fs::create_dir_all(&mapset).unwrap();
        with_set_ids(&mapset, &[("A.osu", "-1"), ("B.osu", "-1")]);
        assert!(capture_once(&data, &mapset).unwrap());
        std::fs::remove_file(mapset.join("B.osu")).unwrap();
        with_set_ids(&mapset, &[("A.osu", "4200")]);
        assert_eq!(restore_with_options(&data, &mapset, &["B.osu".into()]), Ok(2));
        assert_eq!(undo_revert(&data, &mapset), Ok(1));
        assert!(!mapset.join("B.osu").exists());
    }

    #[test]
    fn undo_gives_the_file_back_as_it_was_but_for_the_ids_of_a_later_upload() {
        let (uploaded, not_yet) = ("BeatmapID:1001\nBeatmapSetID:4200\n", "BeatmapID:0\nBeatmapSetID:-1\n");
        let text = |ids: &str, hit: &str| format!("osu file format v14\n\n[Metadata]\nTitle:Song\n{ids}\n[HitObjects]\n{hit}\n");
        let (old_hit, new_hit) = ("100,100,1000,1,0,0:0:0:0:", "100,100,1000,1,8,0:0:0:0:");
        // The ids at the first opening, before Revert, after it, and after Undo.
        for (name, first, before, after, undone) in [("without-ids", uploaded, "", uploaded, ""), ("uploaded-since", not_yet, not_yet, uploaded, uploaded)] {
            let scratch = Scratch::new(&format!("orig-snap-undo-{name}"));
            let (data, mapset) = (scratch.path("data"), scratch.path("mapset"));
            std::fs::create_dir_all(&mapset).unwrap();
            let osu = mapset.join("DiffA.osu");
            std::fs::write(&osu, text(first, old_hit)).unwrap();
            assert!(capture_once(&data, &mapset).unwrap());
            // Its name has other capitals now, which Linux takes for another name.
            let osu = {
                std::fs::rename(&osu, mapset.join("diffa.osu")).unwrap();
                mapset.join("diffa.osu")
            };
            std::fs::write(&osu, text(before, new_hit)).unwrap();
            assert_eq!(restore(&data, &mapset), Ok(1));
            // As after an upload in osu! and a Save in dawsu!.
            std::fs::write(&osu, text(after, old_hit)).unwrap();
            record_map(&data, &osu, false).unwrap();
            // Undo works without the notes of the first snapshot.
            std::fs::write(snapshot_dir(&data, &mapset).join(META_FILE), "{").unwrap();
            assert_eq!(undo_revert(&data, &mapset), Ok(1));
            assert_eq!(std::fs::read_to_string(&osu).unwrap(), text(undone, new_hit), "{name}");
        }
    }

    #[test]
    fn undo_gives_a_file_without_ids_back_when_the_first_copy_is_gone() {
        let scratch = Scratch::new("orig-snap-undo-no-copy");
        let (data, mapset) = (scratch.path("data"), scratch.path("mapset"));
        std::fs::create_dir_all(&mapset).unwrap();
        with_set_ids(&mapset, &[("A.osu", "4200")]);
        assert!(capture_once(&data, &mapset).unwrap());
        let osu = mapset.join("A.osu");
        std::fs::write(&osu, "osu file format v14\n\n[Metadata]\nTitle:No ids\n").unwrap();
        assert_eq!(restore(&data, &mapset), Ok(1));
        std::fs::remove_file(snapshot_dir(&data, &mapset).join("A.osu")).unwrap();
        assert_eq!(undo_revert(&data, &mapset), Ok(1));
        assert_eq!(std::fs::read_to_string(&osu).unwrap(), "osu file format v14\n\n[Metadata]\nTitle:No ids\n");
    }

    #[test]
    fn undo_revert_restores_from_newest_pre_revert_backup() {
        let scratch = Scratch::new("orig-snap-undo-revert");
        let data_root = scratch.path("data");
        let mapset = scratch.path("mapset");
        let other_mapset = scratch.path("other-mapset");
        std::fs::create_dir_all(&mapset).unwrap();
        std::fs::create_dir_all(&other_mapset).unwrap();

        let osu_a = mapset.join("DiffA.osu");
        let orig = b"osu file format v14\n[Metadata]\nBeatmapID:10\nBeatmapSetID:77\n[HitObjects]\n100,100,1000,1,0,0:0:0:0:\n";
        let edit_1 = b"osu file format v14\n[Metadata]\nBeatmapID:10\nBeatmapSetID:77\n[HitObjects]\n100,100,1000,1,2,0:0:0:50:\n";
        let edit_2 = b"osu file format v14\n[Metadata]\nBeatmapID:10\nBeatmapSetID:77\n[HitObjects]\n100,100,1000,1,8,0:0:0:95:\n";
        std::fs::write(&osu_a, orig).unwrap();
        assert!(capture_once(&data_root, &mapset).unwrap());
        assert!(!has_pre_revert_backup(&data_root, &mapset));

        std::fs::write(&osu_a, edit_1).unwrap();
        assert_eq!(restore(&data_root, &mapset).unwrap(), 1);
        assert!(has_pre_revert_backup(&data_root, &mapset));
        assert!(!has_pre_revert_backup(&data_root, &other_mapset));

        std::fs::write(&osu_a, edit_2).unwrap();
        assert_eq!(restore(&data_root, &mapset).unwrap(), 1);
        assert_eq!(std::fs::read(&osu_a).unwrap(), orig);

        let restored = undo_revert(&data_root, &mapset).unwrap();
        assert_eq!(restored, 1);
        assert_eq!(std::fs::read(&osu_a).unwrap(), edit_2);
    }

    #[test]
    fn recovery_undo_revert_keeps_the_mix_audio() {
        let scratch = Scratch::new("revert-sweep-mix");
        let data_root = scratch.path("data");
        let folder = scratch.path("mapset");
        std::fs::create_dir_all(&folder).unwrap();
        let map = folder.join("DiffA.osu");
        let orig = "osu file format v14\r\n\r\n[General]\r\nMode: 0\r\n\r\n[Metadata]\r\nTitle:Sweep\r\nBeatmapID:50\r\nBeatmapSetID:60\r\n\r\n[TimingPoints]\r\n0,500,4,1,0,70,1,0\r\n\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n";
        std::fs::write(&map, orig).unwrap();

        let mut app = Application::create(Preferences::default(), false, None, None, false, data_root.clone());
        app.request_open(map.clone());
        let deadline = Instant::now() + Duration::from_secs(60);
        while app.jobs.busy || !app.has_original_snapshot() {
            app.poll();
            assert!(Instant::now() < deadline, "timed out waiting for open & snapshot");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.shell.error.is_none(), "{:?}", app.shell.error);

        let mix_bytes = b"RIFF\x24\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\0\0\0\0";
        let mix_sha = sha256_hex(mix_bytes);
        let mix_name = format!("dawsu-mix-{mix_sha}-0.wav");
        std::fs::write(folder.join(&mix_name), mix_bytes).unwrap();
        let ledger = app.document().unwrap().pending.ledger().unwrap();
        ledger.add(&[pending::PendingSample { name: mix_name.clone(), sha256: mix_sha }]).unwrap();
        let edited = format!(
            "osu file format v14\r\n\r\n[General]\r\nMode: 0\r\n\r\n[Metadata]\r\nTitle:Sweep\r\nBeatmapID:50\r\nBeatmapSetID:60\r\n\r\n[TimingPoints]\r\n0,500,4,1,0,70,1,0\r\n\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:{mix_name}\r\n"
        );
        std::fs::write(&map, &edited).unwrap();

        app.begin_preview_revert().unwrap();
        wait(&mut app);
        app.begin_revert_mapset(&[]).unwrap();
        wait(&mut app);
        assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
        assert_eq!(std::fs::read(folder.join(&mix_name)).unwrap(), mix_bytes);
        assert_eq!(ledger.entries().unwrap().len(), 1);
        std::fs::remove_file(folder.join(&mix_name)).unwrap();
        app.begin_undo_mapset_revert().unwrap();
        wait(&mut app);
        assert_eq!(std::fs::read(&map).unwrap(), edited.as_bytes());
        assert_eq!(std::fs::read(folder.join(&mix_name)).unwrap(), mix_bytes);
    }
}

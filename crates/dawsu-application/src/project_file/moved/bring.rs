//! Gives the records of a map that was renamed or moved the names of its new place.

use super::disk_is_there;
use super::find::{Plan, has_work};
use crate::original_snapshot::{META_FILE, acquire_for_save};
use crate::pending::{is_open_elsewhere, ownership::try_exclusive};
use crate::project::Project;
use crate::project_file::{DataRoots, stores};
use dawsu_foundation::safe_write::{self, BackupPolicy};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// Save keeps 20. The ones added here push none of them out.
const VERSIONS: usize = 22;

#[cfg(test)]
thread_local! {
    /// As a crash after this many records.
    pub(in crate::project_file) static STOP_AFTER: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

#[derive(Default)]
pub(super) struct Brought {
    /// The old and the new name of each difficulty whose work moved.
    pub(super) maps: Vec<(PathBuf, PathBuf)>,
    /// The old names that left something behind, because there was something at the new one.
    pub(super) kept: Vec<PathBuf>,
}

/// Does what `plan` says for the mapset that is in `folder` now. It can stop after each record:
/// the session of a difficulty comes last, so the next open finds the rest.
pub(super) fn bring(roots: &DataRoots<'_>, backups: &Path, plan: &Plan, folder: &Path) -> Result<Brought, String> {
    let _here = acquire_for_save(roots.data, folder, true)?;
    let _there = plan.folder.as_ref().map(|old| lock_old_place(roots, &old.folder)).transpose()?;
    // On a disk that is not connected, the map can still be there.
    let copies = plan.folder.as_ref().is_some_and(|old| !disk_is_there(&old.folder));
    let versions = BackupPolicy::new(backups, VERSIONS);
    if let Some(old) = &plan.folder {
        // The proof stays when the original files move first and this stops.
        for (from, to) in &plan.pairs {
            keep_version(from, to, &versions)?;
        }
        if old.whole {
            for (from, to) in stores::places_of_mapset(roots, &old.folder, folder) {
                carry(&from, &to, copies)?;
            }
        }
    }
    let mut brought = Brought::default();
    let mut left: Vec<&(PathBuf, PathBuf)> = plan.pairs.iter().collect();
    // A name that another difficulty still has is waited for. A circle of names stays as it is.
    while let Some(at) = left.iter().position(|(from, to)| has_work(roots, from) && !has_work(roots, to)) {
        let (from, to) = left.remove(at);
        // From now on this name is that difficulty, whatever the older versions say.
        keep_version(to, to, &versions)?;
        stores::rename_rows(roots, folder, from, to)?;
        let mut all = true;
        for (old, new) in stores::places_of_map(roots, from, to)? {
            all &= carry(&old, &new, copies)?;
        }
        if plan.folder.is_some()
            && let Some(old) = from.parent()
        {
            // The records of the last Exports have a folder of their own, which is empty after the last.
            let _ = fs::remove_dir(stores::last_exports(roots, old));
        }
        // The session itself is the last of these.
        for (old, new) in stores::places_of_session(roots, from, to) {
            carry(&old, &new, copies)?;
        }
        Project::set_map(roots.projects, to)?;
        if !all {
            brought.kept.push(from.clone());
        }
        brought.maps.push((from.clone(), to.clone()));
    }
    Ok(brought)
}

/// Holds the mapset at its old place, unless something else works on it.
fn lock_old_place(roots: &DataRoots<'_>, folder: &Path) -> Result<fs::File, String> {
    if stores::open_marks(roots, folder).iter().any(|marks| is_open_elsewhere(marks)) {
        return Err("it is open at its old place in another dawsu! window".into());
    }
    let [lock, _] = stores::lock_files(roots, folder);
    try_exclusive(&lock).map_err(|_| "dawsu! still works on it at its old place".into())
}

/// Keeps what `now` holds as the newest version of `name`.
fn keep_version(name: &Path, now: &Path, versions: &BackupPolicy) -> Result<(), String> {
    let bytes = fs::read(now).map_err(|e| e.to_string())?;
    let newest = safe_write::newest_backup(name, versions.folder()).and_then(|path| fs::read(path).ok());
    if newest.as_ref() == Some(&bytes) { Ok(()) } else { safe_write::keep_version(name, &bytes, versions).map_err(|e| e.to_string()) }
}

fn is_there(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.to_string()),
    }
}

/// Moves one record, a file or a folder. False when it stays because there is one at the new place.
fn carry(from: &Path, to: &Path, copies: bool) -> Result<bool, String> {
    if from == to || !is_there(from)? {
        return Ok(true);
    }
    if to.is_dir() {
        if from.join(META_FILE).is_file() && !to.join(META_FILE).exists() {
            // Original files without their list count as none: writing them down was cut off.
            fs::remove_dir_all(to).map_err(|e| e.to_string())?;
        } else {
            // One without anything in it is free.
            let _ = fs::remove_dir(to);
        }
    }
    if is_there(to)? {
        // A copy that was cut off goes on.
        return Ok(copies && from.is_file() && fs::read(from).is_ok_and(|bytes| fs::read(to).is_ok_and(|there| there == bytes)));
    }
    stop_here()?;
    fs::create_dir_all(to.parent().ok_or("A record has no folder.")?).map_err(|e| e.to_string())?;
    match (copies, from.is_dir()) {
        (false, _) => safe_write::rename_waiting(from, to).map_err(|e| e.to_string())?,
        (true, false) => safe_write::copy_new(from, to).map_err(|e| e.to_string())?,
        (true, true) => copy_folder(from, to)?,
    }
    Ok(true)
}

/// The list of the original files goes last: without it they count as not there.
fn copy_folder(from: &Path, to: &Path) -> Result<(), String> {
    fs::create_dir(to).map_err(|e| e.to_string())?;
    let mut files: Vec<PathBuf> =
        fs::read_dir(from).map_err(|e| e.to_string())?.map(|entry| entry.map(|entry| entry.path())).collect::<Result<_, _>>().map_err(|e| e.to_string())?;
    files.retain(|file| file.is_file());
    files.sort_by_key(|file| file.file_name().is_some_and(|name| name == META_FILE));
    for file in files {
        if file.file_name().is_some_and(|name| name == META_FILE) {
            stop_here()?;
        }
        safe_write::copy_new(&file, &to.join(file.file_name().unwrap_or_default())).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(not(test))]
fn stop_here() -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
fn stop_here() -> Result<(), String> {
    STOP_AFTER.with(|left| match left.get() {
        Some(0) => Err("Stopped".into()),
        now => {
            left.set(now.map(|n| n - 1));
            Ok(())
        }
    })
}

//! The answers to [`CutOff`], after a click. Everything is checked again under the locks. The marker
//! goes last, so an answer that is cut off itself can be given again.

use super::marker::{Kind, Now, Step};
use super::settle::{CutOff, CutOffKind, Found, Verdict};
use super::*;
use dawsu_foundation::safe_write::{BackupPolicy, WriteOutcome};

const KEPT_BACKUPS: usize = 20;
const CHANGED: &str = "The files changed since dawsu! asked, so nothing was written.";

#[cfg(test)]
thread_local! {
    /// As a crash after this many files. The step after the last file is the marker.
    pub(crate) static STOP_AFTER: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
fn stop_here() -> Result<(), String> {
    let left = STOP_AFTER.get();
    STOP_AFTER.set(left.and_then(|left| left.checked_sub(1)));
    if left == Some(0) { Err("Stopped".into()) } else { Ok(()) }
}

pub(crate) struct Restored {
    /// The files that are as before the write again, or gone again.
    pub(crate) files: Vec<PathBuf>,
    /// The difficulties that the write had made, which are gone again, and where a copy is.
    pub(crate) gone: Vec<(PathBuf, Option<PathBuf>)>,
    pub(crate) was_revert: bool,
}

fn asked(data: &Path, card: &CutOff) -> Result<Found, String> {
    Found::open(data, &card.folder)?.filter(|found| found.sha256 == card.marker).ok_or_else(|| CHANGED.into())
}

/// Puts the files back as they were before the write: the difficulties, then the sounds they play.
/// New sounds stay, and the normal clean-up takes them. A Revert goes back step by step.
pub(crate) fn put_back(data: &Path, card: &CutOff, backups: &Path) -> Result<Restored, String> {
    let mut found = asked(data, card)?;
    let changed = found.names(Now::Changed);
    if !changed.is_empty() {
        return Err(format!("{} changed after the write was cut off. Nothing was put back.", changed.join(", ")));
    }
    // Nothing is left to put back when an answer before this one stopped at the marker.
    if !matches!(found.verdict()?, Verdict::Unstarted | Verdict::Ask(CutOffKind::Half | CutOffKind::OnlySounds)) {
        return Err(CHANGED.into());
    }
    let was_revert = found.kind() == Kind::Revert;
    let mut files = Vec::new();
    {
        let mut steps = Vec::new();
        for (step, _) in found.steps().filter(|(step, now)| *now == Now::New && (was_revert || step.is_map() || step.before.is_some())) {
            steps.push((step, older_copy(step)?));
        }
        if was_revert {
            steps.reverse();
        } else {
            steps.sort_by_key(|(step, _)| !step.is_map());
        }
        let ledger = pending::Pending::for_mapset(data, &found.folder).ledger().ok_or("The list of dawsu!'s own sounds has no place.")?;
        let ledger_path = pending::ledger_path(data, &found.folder);
        let policy = BackupPolicy::new(backups, KEPT_BACKUPS);
        for (step, older) in &steps {
            #[cfg(test)]
            stop_here()?;
            let put = || restore(data, &found, step, older.as_deref(), &policy);
            if step.path == ledger_path {
                ledger.scoped(|_| put())?
            } else {
                put()?
            }
            files.push(step.path.clone());
        }
    }
    #[cfg(test)]
    stop_here()?;
    found.read_again()?;
    found.clear(data, false)?;
    let made = found.steps().filter(|(step, now)| *now == Now::Old && step.is_map() && step.before.is_none());
    let gone = made.map(|(step, _)| (step.path.clone(), created_copy(data, &found, step).filter(|copy| copy.is_file()))).collect();
    Ok(Restored { files, gone, was_revert })
}

/// Takes the files as they are now. The older copies stay in dawsu!'s data folder. Returns the sounds
/// that the write replaced, each with its older copy: saved hits can still need them.
pub(crate) fn keep(data: &Path, card: &CutOff) -> Result<Vec<(String, PathBuf)>, String> {
    let found = asked(data, card)?;
    // The saved hits need the old sound: without it every Save would stop.
    if found.verdict()? == Verdict::Ask(CutOffKind::OnlySounds) {
        return Err(CHANGED.into());
    }
    found.clear(data, true)?;
    let replaced = found.steps().filter(|(step, now)| *now == Now::New && !step.is_map() && found.kind() == Kind::Write);
    Ok(replaced.filter_map(|(step, _)| Some((step.name(), step.copy.clone()?))).collect())
}

/// The file as it was before the write. `None` when there was none.
fn older_copy(step: &Step) -> Result<Option<Vec<u8>>, String> {
    let Some(before) = &step.before else { return Ok(None) };
    let copy = step.copy.as_deref().map(optional).transpose()?.flatten();
    match copy.filter(|bytes| sha256_hex(bytes) == *before) {
        Some(bytes) => Ok(Some(bytes)),
        None => {
            let folder =
                step.copy.as_deref().and_then(Path::parent).map(|folder| format!(" The older copies are in {}.", dawsu_foundation::display_path(folder)));
            Err(format!("The older copy of {} is missing or damaged. Nothing was put back.{}", step.name(), folder.unwrap_or_default()))
        }
    }
}

fn restore(data: &Path, found: &Found, step: &Step, older: Option<&[u8]>, policy: &BackupPolicy) -> Result<(), String> {
    let changed = || format!("{} changed just now. Not every file was put back.", step.name());
    let now = optional(&step.path)?;
    if now.as_deref().map(sha256_hex) != step.after {
        return Err(changed());
    }
    match (now, older) {
        (None, Some(older)) => safe_write::create(&step.path, older).map_err(err),
        (Some(now), Some(older)) => match safe_write::replace(&step.path, &now, older, policy).map_err(err)? {
            WriteOutcome::Saved { .. } => Ok(()),
            WriteOutcome::ChangedOnDisk => Err(changed()),
        },
        (Some(now), None) => {
            // What a Revert made is in its backup already.
            if found.kind() == Kind::Write {
                keep_created(data, found, step, &now)?;
            }
            safe_write::remove_waiting(&step.path).map_err(err)
        }
        (None, None) => Ok(()),
    }
}

fn created_copy(data: &Path, found: &Found, step: &Step) -> Option<PathBuf> {
    let folder = found.copies().map_or_else(|| data.join("backups").join(format!("cut-off-{}", &found.sha256[..16])), Path::to_path_buf);
    Some(folder.join(format!("{}-{}", step.after.as_ref()?.get(..8)?, step.name())))
}

/// A difficulty that the write made goes, but not without a copy. One from an answer that was cut
/// off is used again.
fn keep_created(data: &Path, found: &Found, step: &Step, bytes: &[u8]) -> Result<(), String> {
    let copy = created_copy(data, found, step).ok_or("Missing backup folder")?;
    fs::create_dir_all(copy.parent().ok_or("Missing backup folder")?).map_err(err)?;
    if optional(&copy)?.as_deref() != Some(bytes) {
        safe_write::write_new(&copy, bytes).map_err(err)?;
    }
    Ok(())
}

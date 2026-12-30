//! Writes a [`Plan`] into osu!: all of it, or nothing. The journal holds every file as it was, so a
//! failure puts them back, and after a crash they are still there.

use super::{CANCELLED, Cancel, FileWrite, Plan, Request, is_difficulty};
use crate::export::{
    last_export,
    transaction::{
        self, Journal,
        settle::{self, Clear},
    },
};
use crate::original_snapshot::{
    self,
    recovery_set::{self, optional},
};
use crate::pending::{Ledger, Pending};
use crate::project::Project;
use crate::project_file::{keep_places, keysounds_lack_files, links, stores};
use dawsu_foundation::digest::sha256_hex;
use dawsu_foundation::safe_write::{self, BackupPolicy, WriteOutcome};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const KEPT_BACKUPS: usize = 20;

fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn changed(path: &Path) -> String {
    format!("{} changed since the check, so nothing was exported.", dawsu_foundation::display_path(path))
}

pub(crate) fn write(request: &Request<'_>, plan: &Plan, backups: &Path, cancel: Cancel<'_>, progress: &mut dyn FnMut(usize, usize)) -> Result<(), String> {
    let Request { folder, origin, roots, .. } = *request;
    if !plan.can_export() {
        return Err("There is nothing to export.".into());
    }
    settle::look(roots.data, folder, Clear::All)?;
    let _lock = original_snapshot::writer(roots.data, folder)?;
    let ledger = Pending::for_mapset(roots.data, folder).ledger().ok_or("The list of dawsu!'s own sounds has no place.")?;
    let mut journal = Journal::new(roots.data)?;
    journal.folder(roots.data, folder)?;
    journal.ledger(Some(&ledger))?;
    for (path, sha256) in &plan.stays {
        if optional(path)?.as_deref().map(sha256_hex).as_ref() != Some(sha256) {
            return Err(changed(path));
        }
    }
    for FileWrite { path, before, after } in &plan.writes {
        if optional(path)? != *before {
            return Err(changed(path));
        }
        journal.track(path, Some(sha256_hex(after)))?;
    }
    let mut records = vec![];
    for (_, map) in &plan.whole {
        records.extend(Project::files(roots.projects, map).into_iter().chain([stores::keysounds_path(&roots, map)]));
    }
    for map in exported_maps(plan) {
        records.push(last_export::path(roots.data, map)?);
    }
    records.push(links::path(roots.data, &origin.project_id)?);
    for record in &records {
        journal.track(record, None)?;
    }
    journal.arm()?;
    let mut done = 0;
    let written = (|| {
        let policy = BackupPolicy::new(backups, KEPT_BACKUPS);
        for file in &plan.writes {
            if cancel() {
                return Err(CANCELLED.to_owned());
            }
            put(file, &policy)?;
            done += 1;
            progress(done, plan.writes.len());
        }
        for (name, map) in &plan.whole {
            take_session(request, name, map)?;
        }
        take_last_exports(request, plan)?;
        update_lists(roots.data, folder, &ledger, plan)?;
        links::remember_export(roots.data, &origin.project_id, plan.exported.clone())
            .map_err(|e| format!("Writing down what was exported: {e}"))
            .and_then(|()| record_difficulties(roots.data, folder, plan))
    })();
    if let Some(stopped) = plan.writes.get(done) {
        // What this Export did not write is not put back: osu! can have saved it just now. The file
        // it stopped at can still hold the project's bytes, when only the last step of it failed.
        let arrived = optional(&stopped.path).is_ok_and(|now| now.as_deref() == Some(stopped.after.as_slice()));
        journal.skip_unwritten(records.len() + plan.writes.len() - done - usize::from(arrived));
    }
    journal.finish(written, None)
}

fn put(FileWrite { path, before, after }: &FileWrite, policy: &BackupPolicy) -> Result<(), String> {
    let Some(before) = before else {
        std::fs::create_dir_all(path.parent().ok_or("Missing mapset folder")?).map_err(text)?;
        return safe_write::create(path, after).map_err(text);
    };
    match safe_write::replace(path, before, after, policy).map_err(text)? {
        WriteOutcome::Saved { .. } => Ok(()),
        WriteOutcome::ChangedOnDisk => Err(changed(path)),
    }
}

/// A sound that dawsu! made there earlier stays on dawsu!'s own lists, with what it holds now.
/// Else Revert to original and Undo revert take it for a change from outside, and refuse.
fn update_lists(data: &Path, folder: &Path, ledger: &Ledger, plan: &Plan) -> Result<(), String> {
    let written: BTreeMap<String, String> = plan
        .writes
        .iter()
        .filter(|file| file.path.parent() == Some(folder))
        .filter_map(|file| Some((file.path.file_name()?.to_str()?.to_ascii_lowercase(), sha256_hex(&file.after))))
        .collect();
    ledger.update(|entries| {
        for entry in entries {
            if let Some(sha256) = written.get(&entry.name.to_ascii_lowercase()) {
                entry.sha256.clone_from(sha256);
            }
        }
    })?;
    let mut manifest = transaction::strict(data, folder)?;
    let mut listed = false;
    for (name, sha256) in &mut manifest.owned_samples {
        if let Some(now) = written.get(&name.to_ascii_lowercase()) {
            sha256.clone_from(now);
            listed = true;
        }
    }
    if listed { crate::export_manifest::save_manifest(data, folder, &manifest) } else { Ok(()) }
}

fn written_difficulties(plan: &Plan) -> impl Iterator<Item = &FileWrite> {
    plan.writes.iter().filter(|file| file.path.file_name().and_then(|name| name.to_str()).is_some_and(is_difficulty))
}

/// The difficulties in osu! that this Export writes, or finds to be the project's already.
fn exported_maps(plan: &Plan) -> BTreeSet<&Path> {
    plan.whole.iter().map(|(_, map)| map.as_path()).chain(written_difficulties(plan).map(|file| file.path.as_path())).collect()
}

/// What Export to other difficulties last wrote there comes along with a whole difficulty. For one
/// that only took the hitsounds, nothing is known any more: else that Export would take the
/// project's hits for changes of the mapper.
fn take_last_exports(request: &Request<'_>, plan: &Plan) -> Result<(), String> {
    let data = request.roots.data;
    for (name, map) in &plan.whole {
        if let Some(record) = stores::read(&last_export::path(data, &request.project.join(name))?)?
            && !last_export::is_current(data, map, &record)
        {
            last_export::save(data, map, &record)?;
        }
    }
    for FileWrite { path: map, .. } in written_difficulties(plan) {
        let whole = plan.whole.iter().find(|(_, whole)| whole == map);
        let ours = whole.map(|(name, _)| last_export::path(data, &request.project.join(name))).transpose()?;
        let there = last_export::path(data, map)?;
        if ours.is_none_or(|ours| !ours.is_file()) && there.is_file() {
            std::fs::remove_file(&there).map_err(|e| format!("Could not remove Export's old record: {e}"))?;
        }
    }
    Ok(())
}

/// For Revert to original, which also undoes an Export.
fn record_difficulties(data: &Path, folder: &Path, plan: &Plan) -> Result<(), String> {
    for file in written_difficulties(plan) {
        original_snapshot::created::Write::new(file.before.as_deref(), &file.after).record(data, &file.path)?;
    }
    // Also when only sounds were written.
    recovery_set::update_records(data, folder)
}

/// The map in osu! gets the lanes, mixer and keysounds of the difficulty `name` of the project, so
/// that opening it in dawsu! shows the same.
fn take_session(request: &Request<'_>, name: &str, map: &Path) -> Result<(), String> {
    let (roots, from) = (request.roots, request.project.join(name));
    let session = Project::load(roots.projects, roots.legacy, &from)?;
    if session.has_saved_file {
        let mut there = Project::load(roots.projects, None, map)?;
        let mut settings = session.settings;
        keep_places(&mut settings, &there.settings);
        there.save(settings)?;
    }
    let opened = request.open_keysounds.filter(|(open, _)| *open == name).map(|(_, path)| path.to_path_buf());
    let from: PathBuf = opened.unwrap_or_else(|| stores::keysounds_path(&roots, &from));
    let to = stores::keysounds_path(&roots, map);
    let after = stores::read(&from)?;
    let before = stores::read(&to)?;
    if after.is_some()
        && let Some(bytes) = &before
        && let Ok(json) = std::str::from_utf8(bytes)
        && dawsu_keysounding::KeysoundProject::from_json(json).is_err_and(|e| e.is_newer())
    {
        return Err(format!("The keysounds of {name} were saved by a newer dawsu!. Update dawsu! to export."));
    }
    match (after, before) {
        (None, _) => Ok(()),
        (Some(after), None) => stores::create(&to, &after),
        (Some(after), Some(before)) if after == before => Ok(()),
        // The keysounds there can still play what this project cannot find on this computer.
        (Some(after), Some(_)) if keysounds_lack_files(&after)? => Ok(()),
        (Some(after), before) => put(&FileWrite { path: to, before, after }, &BackupPolicy::new(roots.data.join("backups").join("keysounds"), KEPT_BACKUPS)),
    }
}

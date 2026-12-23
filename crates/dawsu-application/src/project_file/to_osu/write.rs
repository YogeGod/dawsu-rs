//! Writes a [`Plan`] into osu!: all of it, or nothing. The journal holds every file as it was, so a
//! failure puts them back, and after a crash they are still there.

use super::{CANCELLED, Cancel, FileWrite, Plan, Request, is_difficulty};
use crate::export::transaction::Journal;
use crate::original_snapshot::{self, recovery_set::optional};
use crate::project::Project;
use crate::project_file::{is_missing_file, links, stores};
use dawsu_foundation::digest::sha256_hex;
use dawsu_foundation::safe_write::{self, BackupPolicy, WriteOutcome};
use std::path::Path;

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
    let _lock = original_snapshot::writer(roots.data, folder)?;
    let mut journal = Journal::new(roots.data)?;
    journal.folder(roots.data, folder)?;
    for FileWrite { path, before, after } in &plan.writes {
        if optional(path)? != *before {
            return Err(changed(path));
        }
        journal.track(path, Some(sha256_hex(after)))?;
    }
    for (_, map) in &plan.whole {
        for record in Project::files(roots.projects, map).into_iter().chain([stores::keysounds_path(&roots, map)]) {
            journal.track(&record, None)?;
        }
    }
    journal.track(&links::path(roots.data, &origin.project_id)?, None)?;
    journal.arm()?;
    let written = (|| {
        let policy = BackupPolicy::new(backups, KEPT_BACKUPS);
        for (done, file) in plan.writes.iter().enumerate() {
            if cancel() {
                return Err(CANCELLED.to_owned());
            }
            put(file, &policy)?;
            progress(done + 1, plan.writes.len());
        }
        for (name, map) in &plan.whole {
            take_session(request, &request.project.join(name), map)?;
        }
        links::remember_export(roots.data, &origin.project_id, plan.exported.clone())
            .map_err(|e| format!("Writing down what was exported: {e}"))
            .and_then(|()| record_difficulties(roots.data, plan))
    })();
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

/// For Revert to original, which also undoes an Export.
fn record_difficulties(data: &Path, plan: &Plan) -> Result<(), String> {
    let difficulties = plan.writes.iter().filter(|file| file.path.file_name().and_then(|name| name.to_str()).is_some_and(is_difficulty));
    for file in difficulties {
        original_snapshot::record_map(data, &file.path, file.before.is_none())?;
    }
    Ok(())
}

/// The map in osu! gets the lanes, mixer and keysounds of the project, so that opening it in dawsu!
/// shows the same.
fn take_session(request: &Request<'_>, from: &Path, map: &Path) -> Result<(), String> {
    let roots = request.roots;
    let session = Project::load(roots.projects, roots.legacy, from)?;
    if session.has_saved_file {
        let mut settings = session.settings;
        // In a project this names a stem that this computer does not have.
        settings.drum_stem_path = settings.drum_stem_path.filter(|path| !is_missing_file(path));
        Project::load(roots.projects, None, map)?.save(settings)?;
    }
    let to = stores::keysounds_path(&roots, map);
    match (stores::read(&stores::keysounds_path(&roots, from))?, stores::read(&to)?) {
        (None, _) => Ok(()),
        (Some(after), None) => stores::create(&to, &after),
        (Some(after), Some(before)) if after == before => Ok(()),
        (Some(after), before) => put(&FileWrite { path: to, before, after }, &BackupPolicy::new(roots.data.join("backups").join("keysounds"), KEPT_BACKUPS)),
    }
}

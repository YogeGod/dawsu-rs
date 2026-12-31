//! Deletes a difficulty that dawsu! made itself, after a question. Its record has to name exactly the
//! file that is there. The `.osu` file and what dawsu! keeps about it go in one step that is undone
//! when any part fails. Copies of all of it stay in `backups/deleted-difficulties/`. No sound is touched.

use super::*;
use crate::export::transaction::settle;
use crate::mapset_overview::path_key;
use crate::project_file::{DataRoots, records_without_map, working};
use crate::{Application, JobResult, OpenSource, base_layer, desktop_services::is_osu_hs_diff, export_manifest, pending, recovery};
use std::sync::Arc;

const BACKUPS: &str = "deleted-difficulties";
const NOTE: &str = "deleted-difficulty.json";

/// What the question says. The delete runs only while all of it still holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeletePreview {
    /// The name of the `.osu` file.
    pub file: String,
    pub difficulty: String,
    pub folder: PathBuf,
    /// The project whose copy of the difficulty this is.
    pub project: Option<String>,
    /// The difficulties that stay.
    pub remaining: Vec<String>,
    /// It is the open difficulty.
    pub open: bool,
    /// The difficulty that opens instead.
    pub reopen: Option<String>,
    /// The folder that the backup goes in.
    pub backups: PathBuf,
    /// Of the file, its record and the names of the others.
    stamp: String,
}

/// A difficulty that was deleted, for the message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeletedDifficulty {
    pub difficulty: String,
    pub project: Option<String>,
    pub backup: PathBuf,
    pub(crate) path: PathBuf,
}

/// What the worker needs.
struct Job {
    data: PathBuf,
    projects: PathBuf,
    presence: Option<Arc<pending::Presence>>,
    target: PathBuf,
    open: bool,
    project: Option<String>,
}

struct Checked {
    view: DeletePreview,
    map: PathBuf,
    bytes: Vec<u8>,
    reopen: Option<PathBuf>,
    changes: Vec<recovery_set::Change>,
}

struct Remaining {
    path: PathBuf,
    label: String,
    is_map: bool,
    opens: bool,
    has_objects: bool,
}

/// The canonical mapset folder and the file name.
fn place(job: &Job) -> Result<(PathBuf, String), String> {
    let parent = job.target.parent().ok_or("Missing mapset folder")?;
    recovery_set::directory(parent)?;
    let folder = parent.canonicalize().map_err(err)?;
    if path_key(parent) != path_key(&folder) {
        return Err("The map folder moved or now points somewhere else. Reopen the map first.".into());
    }
    let name = job.target.file_name().and_then(|name| name.to_str()).ok_or("The difficulty has no usable file name.")?;
    Ok((folder, name.to_owned()))
}

fn label(file: &OsuFile, name: &str) -> String {
    file.value("Metadata", "Version").filter(|version| !version.is_empty()).unwrap_or_else(|| name.to_owned())
}

/// Why nothing proves that dawsu! made this file.
fn no_proof(data: &Path, folder: &Path, name: &str, hash: &str) -> String {
    match created_maps(data, folder) {
        Err(error) => format!("dawsu!'s list of the difficulties it made can't be read, so {name} stays. {error}"),
        Ok(made) => match made.get(name) {
            None => format!("dawsu! can't prove that it made {name}, so it stays. Delete it in osu! or in the map folder."),
            Some(known) if known != hash => format!("{name} changed outside dawsu! since dawsu! last wrote it, so it stays."),
            Some(_) => format!("{name} was in the map before dawsu! first opened it, or its first copy can't be read, so it stays."),
        },
    }
}

/// Reads everything under the mapset's lock, and changes nothing.
fn check(job: &Job, (folder, name): &(PathBuf, String)) -> Result<Checked, String> {
    let (data, project) = (&job.data, &job.project);
    let is_working = working::is_inside(data, folder);
    if is_working != project.is_some() {
        return Err("This difficulty is in the folder of another project. Open that project first.".into());
    }
    if job.presence.as_ref().is_none_or(|presence| presence.others_live()) {
        return Err("This map is also open in another dawsu! window. Close it there first.".into());
    }
    let entries = osu_entries(folder)?;
    let (_, map) = entries.iter().find(|(n, _)| n == name).ok_or_else(|| format!("{name} is not in the map folder any more."))?;
    let bytes = recovery_set::optional(map)?.ok_or_else(|| format!("{name} is not in the map folder any more."))?;
    let hash = sha256_hex(&bytes);
    let hashes = BTreeMap::from([(name.clone(), hash.clone())]);
    if !created::proven(data, folder, &hashes, is_working).contains_key(name) {
        return Err(no_proof(data, folder, name, &hash));
    }
    let is_target = |path: &Path| path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.eq_ignore_ascii_case(name));
    if recovery::mapset_copies(data, folder)?.iter().any(|copy| is_target(copy.source())) {
        return Err(format!("There is unsaved work on {name} from an earlier session. Restore or discard it on the start screen first."));
    }

    let created_path = created::path(data, folder);
    let created = recovery_set::optional(&created_path)?.ok_or("The list of dawsu!'s difficulties is gone.")?;
    let mut made: BTreeMap<String, String> = serde_json::from_slice(&created).map_err(err)?;

    let file = OsuFile::read(bytes.clone()).file;
    let has_objects = !file.hit_objects_shared().is_empty();
    let mut remaining = Vec::new();
    for (other, path) in entries.iter().filter(|(n, _)| n != name) {
        let bytes = recovery_set::optional(path)?.ok_or_else(|| format!("{other} just went away. Try again."))?;
        let file = OsuFile::read(bytes).file;
        let mode = file.general("Mode").and_then(|mode| mode.trim().parse::<u8>().ok()).unwrap_or(0);
        let is_map = file.format_version().is_some();
        remaining.push(Remaining {
            label: label(&file, other),
            is_map,
            opens: is_map && matches!(mode, 0 | 2),
            has_objects: !file.hit_objects_shared().is_empty(),
            path: path.clone(),
        });
    }
    let plays = |other: &Remaining| other.is_map && (other.has_objects || !has_objects);
    if !remaining.iter().any(plays) {
        return Err(format!("{name} is the last difficulty of this map with something to play, so it stays."));
    }
    // One of the mapper's own before another one that dawsu! made.
    let is_made = |other: &Remaining| other.path.file_name().and_then(|n| n.to_str()).is_some_and(|n| find_entry(&made, n).is_some());
    let next = remaining.iter().filter(|other| other.opens && plays(other)).min_by_key(|other| (is_made(other), !other.has_objects));
    if job.open && next.is_none() {
        return Err(format!("{name} is open, and dawsu! can't open any other difficulty of this map, so it stays."));
    }
    let next = next.filter(|_| job.open);

    let names: Vec<&String> = entries.iter().map(|(name, _)| name).collect();
    let view = DeletePreview {
        file: name.clone(),
        difficulty: label(&file, name),
        folder: folder.clone(),
        project: project.clone(),
        remaining: remaining.iter().map(|other| other.label.clone()).collect(),
        open: job.open,
        reopen: next.map(|next| next.label.clone()),
        backups: data.join("backups").join(BACKUPS),
        stamp: sha256_hex(&serde_json::to_vec(&(&hash, sha256_hex(&created), &names)).map_err(err)?),
    };

    let mut changes = records_without_map(&DataRoots { data, projects: &job.projects, legacy: None }, map)?;
    // Undo revert compares the files and the list of dawsu!'s sounds with what it noted.
    let history = snapshot_dir(data, folder).join("after-revert.json");
    if let Some(noted) = recovery_set::optional(&history)? {
        let manifest = export_manifest::manifest_path(data, folder);
        let manifest = changes.iter().find(|(path, ..)| *path == manifest);
        let after = recovery_set::note_deleted(&noted, name, manifest)?;
        changes.push((history, Some(noted), Some(after)));
    }
    made.retain(|n, _| !n.eq_ignore_ascii_case(name));
    changes.push((created_path, Some(created), Some(serde_json::to_vec(&made).map_err(err)?)));
    // Last: until everything else went well, the difficulty is not touched.
    changes.push((map.clone(), Some(bytes.clone()), None));
    let reopen = next.map(|next| next.path.clone());
    Ok(Checked { view, map: map.clone(), bytes, reopen, changes })
}

/// Which copy in the backup is which file, for whoever wants something back by hand.
fn note(checked: &Checked) -> Result<Vec<u8>, String> {
    let files = checked.changes.iter().enumerate().filter_map(|(n, (path, old, new))| {
        let sha256 = sha256_hex(old.as_ref()?);
        Some(serde_json::json!({
            "copy": format!("prior-{n}"), "path": dawsu_foundation::display_path(path), "sha256": sha256, "removed": new.is_none(),
        }))
    });
    let files: Vec<_> = files.collect();
    let view = &checked.view;
    let note = serde_json::json!({
        "version": 1, "deletedUnixMs": now_unix_ms() as u64, "file": view.file, "folder": dawsu_foundation::display_path(&view.folder),
        "project": view.project, "files": files,
    });
    serde_json::to_vec_pretty(&note).map_err(err)
}

/// Looks, or with a `confirmed` question deletes.
fn run(job: &Job, confirmed: Option<&DeletePreview>) -> Result<Completion, String> {
    let place = place(job)?;
    let folder = &place.0;
    settle::look(&job.data, folder, settle::Clear::All)?;
    let _guard = lock(&job.data, folder)?;
    let checked = check(job, &place)?;
    let Some(confirmed) = confirmed else { return Ok(Completion::Deletable(checked.view)) };
    if *confirmed != checked.view {
        return Err("The map changed since dawsu! asked, so nothing was deleted. Look at it again.".into());
    }
    let (_, backup) = create_unique_backup_dir(&checked.view.backups, "")?;
    recovery_set::copy(&backup.join(&checked.view.file), &checked.bytes)?;
    recovery_set::copy(&backup.join(NOTE), &note(&checked)?)?;
    let Checked { view, map, reopen, changes, .. } = checked;
    recovery_set::apply(&job.data, folder, &backup, changes)?;
    Ok(Completion::Deleted(DeletedDifficulty { difficulty: view.difficulty, project: view.project, backup, path: map }, reopen))
}

impl Application {
    fn queue_delete(&mut self, target: PathBuf, confirmed: Option<DeletePreview>) -> Result<(), String> {
        if self.is_busy() || self.is_mapset_busy() || self.is_stroke_open() || self.has_disk_write_in_flight() || self.has_pending_open() {
            return Err("Finish the current operation first.".into());
        }
        let document = self.doc_session.document.as_ref().ok_or("Open a difficulty first.")?;
        let (path, presence) = (document.path.clone(), document.presence.clone());
        if target.parent() != path.parent() {
            return Err("Open a difficulty of that map first.".into());
        }
        if crate::practice::is_practice_mapset_path(&path) {
            return Err("The practice map keeps its difficulties.".into());
        }
        let curves = self.volume_curves();
        if curves.is_dirty() || curves.is_writing() {
            return Err("The volume curves are still being saved. Try again in a moment.".into());
        }
        let open = path_key(&target) == path_key(&path);
        if open && (self.has_unsaved_map() || self.take_waits() || self.edit_disputed()) {
            return Err("This difficulty has unsaved changes. Save or undo them first.".into());
        }
        if confirmed.is_some() {
            self.project_save_starts()?;
            if open {
                // Include the latest session in the backup only after the mapper says yes.
                self.save_session()?;
            }
        }
        let job = Job {
            data: self.shell.data_root.clone(),
            projects: self.doc_session.project_root.clone().unwrap_or_else(|| self.shell.data_root.join("projects")),
            presence,
            target,
            open,
            project: self.project_name(),
        };
        let generation = self.doc_session.document_generation;
        let (tx, rx) = std::sync::mpsc::channel();
        self.jobs.jobs = Some(rx);
        self.jobs.busy = true;
        self.shell.status = if confirmed.is_some() { "Deleting the difficulty…" } else { "Checking the difficulty…" }.into();
        self.bump_view_revision();
        std::thread::spawn(move || {
            let result = run(&job, confirmed.as_ref());
            let _ = tx.send(JobResult::Restore(generation, path, Box::new(result)));
        });
        Ok(())
    }

    /// Checks on a worker whether the difficulty can be deleted, for [`Self::difficulty_to_delete`].
    pub fn preview_difficulty_delete(&mut self, path: PathBuf) -> Result<(), String> {
        self.doc_session.restore.to_delete = None;
        self.queue_delete(path, None)
    }

    /// The question before a delete, until it is answered.
    pub fn difficulty_to_delete(&self) -> Option<&DeletePreview> {
        self.doc_session.restore.to_delete.as_ref().map(|(_, view)| view)
    }

    pub fn dismiss_difficulty_delete(&mut self) {
        self.doc_session.restore.to_delete = None;
        self.shell.status = "Nothing was deleted".into();
        self.bump_view_revision();
    }

    /// Deletes the difficulty that [`Self::difficulty_to_delete`] asks about.
    pub fn delete_difficulty(&mut self) -> Result<(), String> {
        let (generation, view) = self.doc_session.restore.to_delete.take().ok_or("Look at the difficulty first.")?;
        self.bump_view_revision();
        if generation != self.doc_session.document_generation {
            return Err("Another difficulty was opened or saved since dawsu! asked. Look at it again.".into());
        }
        self.queue_delete(view.folder.join(&view.file), Some(view))
    }

    /// What was just deleted, once.
    pub fn take_deleted_difficulty(&mut self) -> Option<DeletedDifficulty> {
        self.doc_session.restore.deleted.take()
    }

    pub(super) fn ask_to_delete(&mut self, view: DeletePreview) {
        self.doc_session.restore.to_delete = Some((self.doc_session.document_generation, view));
        self.shell.status = "Review the delete".into();
    }

    pub(super) fn finish_delete(&mut self, done: DeletedDifficulty, reopen: Option<PathBuf>) {
        let gone = done.path.clone();
        // Nothing that was read or checked with the difficulty still counts.
        self.save_export.output_review = None;
        self.save_export.export.clear();
        self.save_export.pending_save_review = None;
        self.save_export.last_saves.forget(&gone);
        self.forget_volume_curve(&gone);
        self.invalidate_shared_base();
        self.mapset_overview_files_added();
        let recent = self.shell.preferences.recent.len();
        self.shell.preferences.recent.retain(|path| path_key(path) != path_key(&gone));
        if self.shell.preferences.recent.len() != recent {
            self.save_preferences();
        }
        self.shell.status = format!("Deleted [{}]", done.difficulty);
        self.doc_session.restore.deleted = Some(done);
        if let Some(reopen) = reopen {
            // The session of the difficulty that is gone is not saved again.
            self.doc_session.switch = None;
            self.doc_session.restore.reopening = true;
            self.start_open(OpenSource::Map(reopen), false);
            return;
        }
        if let Some(document) = &mut self.doc_session.document {
            let left: Vec<PathBuf> = document.difficulties.iter().filter(|path| path_key(path) != path_key(&gone)).cloned().collect();
            let hitsounds = left.iter().filter(|path| is_osu_hs_diff(path)).cloned().collect();
            document.set_difficulties(left, hitsounds);
            document.files.retain(|name| gone.file_name().is_none_or(|gone| !gone.eq_ignore_ascii_case(name.as_str())));
        }
        self.sync_shared_base_track();
        self.request_shared_base_scan(base_layer::DEFAULT_LENIENCY_MS);
    }
}

#[cfg(test)]
#[path = "../../../../tests/crates/dawsu-application/unit/original_snapshot/delete/tests.rs"]
mod tests;

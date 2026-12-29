use super::*;
use crate::export::transaction::settle;
use crate::{Application, JobResult, OpenSource};

#[derive(Default)]
pub(crate) struct RestoreState {
    pub(crate) created_path: Option<PathBuf>,
    preview: Option<SnapshotPreview>,
    pub(crate) fallback: Option<PathBuf>,
    pub(crate) reopening: bool,
    pub(crate) legacy: bool,
    /// The question before a delete, with the document generation it was asked in.
    pub(super) to_delete: Option<(u64, DeletePreview)>,
    pub(super) deleted: Option<DeletedDifficulty>,
}

impl RestoreState {
    /// Another difficulty opened. What was deleted for that is still to be told.
    pub(crate) fn start_over(&mut self) {
        let deleted = self.deleted.take();
        *self = Self { deleted, ..Self::default() };
    }
}
pub(crate) enum Completion {
    Preview(SnapshotPreview),
    Restored(usize, Option<PathBuf>, bool),
    Deletable(DeletePreview),
    /// With the difficulty to open instead.
    Deleted(DeletedDifficulty, Option<PathBuf>),
}
enum Request {
    Preview,
    Restore(Vec<String>, SnapshotPreview),
    Undo,
}

fn run(data: &Path, path: &Path, request: Request) -> Result<Completion, String> {
    let folder = path.parent().ok_or("Missing mapset folder")?;
    settle::look(data, folder, settle::Clear::All)?;
    let _guard = lock(data, folder)?;
    let active = path.file_name().and_then(|n| n.to_str()).map(str::to_owned);
    let mut desired = active.clone();
    let can_undo = matches!(request, Request::Restore(..));
    let count = match request {
        Request::Undo => {
            let (ts, dir) = find_pre_revert_backups(data, folder).pop().ok_or("No pre-revert backup available")?;
            let saved: PreRevertMeta = serde_json::from_slice(&std::fs::read(dir.join(PRE_REVERT_META_FILE)).map_err(err)?).map_err(err)?;
            desired = saved.inventory.and_then(|m| m.active).or(active);
            let meta = meta_from_osu_entries(&osu_entries(&dir)?, ts as u64)?;
            restore_from_dir(data, folder, &dir, &meta, &[], None, &[], false)?
        }
        other => {
            let mut view = preview(data, folder)?;
            view.active = active.clone();
            if !view.set_aside.iter().any(|name| active.as_ref().is_some_and(|n| name.eq_ignore_ascii_case(n))) && path.is_file() {
                view.reopen = active.clone();
            }
            let Request::Restore(include, confirmed) = other else { return Ok(Completion::Preview(view)) };
            if view != confirmed {
                return Err("The mapset changed. Review Revert again.".into());
            }
            let dir = snapshot_dir(data, folder);
            let meta = verified_meta(&dir, &osu_entries(&dir)?)?;
            restore_from_dir(data, folder, &dir, &meta, &include, active, &view.set_aside, true)?
        }
    };
    let files = osu_entries(folder)?;
    let originals = osu_entries(&snapshot_dir(data, folder)).unwrap_or_default();
    let target = files
        .iter()
        .find(|(n, _)| desired.as_ref().is_some_and(|name| n.eq_ignore_ascii_case(name)))
        .or_else(|| files.iter().find(|(n, _)| originals.iter().any(|(name, _)| name.eq_ignore_ascii_case(n))))
        .map(|(_, p)| p.clone());
    Ok(Completion::Restored(count, target, can_undo))
}
impl Application {
    fn queue_restore(&mut self, request: Request) -> Result<(), String> {
        if self.is_busy() || self.is_stroke_open() || self.has_disk_write_in_flight() {
            return Err("Finish the current operation first.".into());
        }
        let path = self
            .doc_session
            .document
            .as_ref()
            .map(|d| d.path.clone())
            .or_else(|| self.doc_session.restore.fallback.clone())
            .ok_or("Open a difficulty first.")?;
        let generation = self.doc_session.document_generation;
        let data = self.shell.data_root.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        self.jobs.jobs = Some(rx);
        self.jobs.busy = true;
        self.shell.status = match request {
            Request::Preview => "Checking backup…",
            Request::Restore(..) => "Reverting mapset…",
            Request::Undo => "Restoring backup…",
        }
        .into();
        self.bump_view_revision();
        std::thread::spawn(move || {
            let result = run(&data, &path, request);
            let _ = tx.send(JobResult::Restore(generation, path, Box::new(result)));
        });
        Ok(())
    }
    pub fn begin_preview_revert(&mut self) -> Result<(), String> {
        self.queue_restore(Request::Preview)
    }
    pub fn revert_preview(&self) -> Option<&SnapshotPreview> {
        self.doc_session.restore.preview.as_ref()
    }
    pub fn dismiss_revert_preview(&mut self) {
        self.doc_session.restore.preview = None;
        self.bump_view_revision();
    }
    pub fn begin_revert_mapset(&mut self, include: &[String]) -> Result<(), String> {
        let view = self.doc_session.restore.preview.clone().ok_or("Review the backup first.")?;
        self.queue_restore(Request::Restore(include.to_vec(), view))?;
        self.doc_session.restore.preview = None;
        Ok(())
    }
    pub fn undo_maps_only(&self) -> bool {
        self.doc_session.restore.legacy
    }
    pub fn begin_undo_mapset_revert(&mut self) -> Result<(), String> {
        if self.has_unsaved_map() {
            return Err("Save your edits before Undo revert.".into());
        }
        self.queue_restore(Request::Undo)
    }
    pub(crate) fn finish_restore(&mut self, path: PathBuf, result: Result<Completion, String>) {
        match result {
            Err(e) => {
                self.look_after_refusal(&e, path.parent().map(Path::to_path_buf));
                self.shell.error = Some(e);
                self.shell.status = "Mapset operation failed".into();
            }
            Ok(Completion::Preview(view)) => {
                self.doc_session.restore.preview = Some(view);
                self.shell.status = "Review the original snapshot".into();
            }
            Ok(Completion::Deletable(view)) => self.ask_to_delete(view),
            Ok(Completion::Deleted(done, reopen)) => self.finish_delete(done, reopen),
            Ok(Completion::Restored(count, target, can_undo)) => {
                self.shell.pending_open = None;
                self.doc_session.revert_requested = false;
                self.doc_session.restore.fallback = can_undo.then_some(path);
                self.doc_session.restore.legacy = false;
                if let Some(target) = target {
                    self.doc_session.restore.reopening = true;
                    self.start_open(OpenSource::Map(target), false);
                    self.jobs.sweep_after_open = true;
                    self.shell.status = format!("Restored {count} mapset files. Reopening…");
                } else {
                    self.restore_failed_open("No difficulty survived the restore.".into());
                }
            }
        }
        self.bump_view_revision();
    }
    pub(crate) fn restore_failed_open(&mut self, e: String) {
        self.doc_session.restore.reopening = false;
        self.jobs.sweep_after_open = false;
        self.close_without_waiting(false);
        self.doc_session.document_generation += 1;
        self.shell.status = "Returned to Start after restoring the mapset.".into();
        self.shell.error = Some(if self.doc_session.restore.fallback.is_some() { format!("{e} The backup is available through Undo revert.") } else { e });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::wait;
    use dawsu_test_support::Scratch;
    use std::fs;
    #[test]
    fn no_survivor_returns_to_start_without_sweep_and_undo_reopens_created_map() {
        let scratch = Scratch::new("revert-no-survivor");
        let data = scratch.path("data");
        let folder = scratch.path("maps");
        fs::create_dir_all(&folder).unwrap();
        let original = folder.join("A.osu");
        let bytes =
            b"osu file format v14\n[General]\nMode:0\n[Metadata]\nVersion:Hard\n[TimingPoints]\n0,500,4,1,0,70,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";
        fs::write(&original, bytes).unwrap();
        capture_once(&data, &folder).unwrap();
        let path = folder.join("[Hitsounds].osu");
        fs::write(&path, bytes).unwrap();
        record_map(&data, &path, true).unwrap();
        fs::remove_file(original).unwrap();
        let mut app = Application::headless_with_projects(data);
        app.request_open(path.clone());
        wait(&mut app);
        app.begin_preview_revert().unwrap();
        wait(&mut app);
        let generation = app.doc_session.document_generation;
        app.begin_revert_mapset(&[]).unwrap();
        wait(&mut app);
        assert_ne!(generation, app.doc_session.document_generation);
        assert!(!app.shell.status.contains("Reopening"));
        assert!(app.document().is_none() && app.jobs.sweep.is_none() && app.can_undo_revert(), "{:?}", app.shell.error);
        assert!(!path.exists());
        app.begin_undo_mapset_revert().unwrap();
        wait(&mut app);
        assert_eq!(app.document().unwrap().path, path.canonicalize().unwrap());
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
    #[test]
    fn active_created_map_is_set_aside_and_undo_reopens_it() {
        for name in ["[Hitsounds].osu", "[Keysounds].osu"] {
            let scratch = Scratch::new("active-created");
            let data = scratch.path("data");
            let folder = scratch.path("maps");
            fs::create_dir_all(&folder).unwrap();
            let original = folder.join("A.osu");
            fs::write(&original, b"original").unwrap();
            capture_once(&data, &folder).unwrap();
            let path = folder.join(name);
            fs::write(&path, b"created").unwrap();
            record_map(&data, &path, true).unwrap();
            let Completion::Preview(view) = run(&data, &path, Request::Preview).unwrap() else { panic!() };
            assert_eq!(view.set_aside, [name]);
            assert_eq!(view.reopen.as_deref(), Some("A.osu"));
            fs::write(&original, b"modified").unwrap();
            assert!(run(&data, &path, Request::Restore(vec![], view)).is_err());
            let Completion::Preview(view) = run(&data, &path, Request::Preview).unwrap() else { panic!() };
            assert!(matches!(run(&data,&path,Request::Restore(vec![],view)),Ok(Completion::Restored(_,Some(p),true)) if p==original));
            assert!(!path.exists());
            assert!(matches!(run(&data,&original,Request::Undo),Ok(Completion::Restored(_,Some(p),false)) if p==path));
            assert_eq!(fs::read(&path).unwrap(), b"created");
        }
    }
}

//! A kit can own hundreds of samples. Keep all reads, hashing and claim rollback
//! on the worker, including when a history jump stops midway or the editor closes.
use super::{Application, Samples, pending};
use dawsu_foundation::{SampleIdentity, Sound};
use dawsu_hitsounding::rules::standard_plays;
use dawsu_osu_format::FolderIndex;
use pending::{Pending, PendingFile};
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
};

pub(crate) struct KitRedo {
    rx: mpsc::Receiver<Result<(Pending, mpsc::Sender<()>), String>>,
    path: PathBuf,
    generation: u64,
    history: u64,
    position: usize,
    pending: u64,
    target: Option<usize>,
}

struct Claims {
    pending: Pending,
    added: Vec<PendingFile>,
}

impl Drop for Claims {
    fn drop(&mut self) {
        for file in &self.added {
            self.pending.release_matching(&file.name, &file.sha256);
        }
    }
}

impl Claims {
    fn check(&mut self, root: &Path, name: &str, digest: &str, added: Option<&PendingFile>) -> Result<(), String> {
        let disk = pending::slot_digest(root, name)?;
        let current = self.pending.get(name);
        let changed = || format!("{name} changed or is missing. Redo stopped.");
        if let Some(file) = current {
            // Even a matching disk file cannot vouch for the pending bytes that take priority.
            if file.sha256 != digest {
                return Err(changed());
            }
            file.kept_bytes()?;
            if disk.as_deref() == Some(digest) || disk.is_none() && !file.overwrite || file.recovered_before.as_ref() == Some(&disk) {
                return Ok(());
            }
            return Err(changed());
        }
        if disk.as_deref() == Some(digest) {
            return Ok(());
        }
        let file = added.filter(|_| disk.is_none()).ok_or_else(changed)?;
        // add creates an exclusive claim. Never adopt another window's matching claim
        // and then remove it if a later file fails validation.
        self.added.push(self.pending.add(name, &file.kept_bytes()?)?);
        Ok(())
    }

    fn prepare(&mut self, root: &Path, samples: Samples) -> Result<(), String> {
        for (name, digest) in samples.reused {
            self.check(root, &name, &digest, None)?;
        }
        for (file, _) in samples.added {
            self.check(root, &file.name, &file.sha256, Some(&file))?;
        }
        // A higher-priority extension can shadow an unchanged file. Resolve only
        // standard lanes, after restoring all pending files for this step.
        if !samples.standard.is_empty() {
            let names = pending::listing(root, &self.pending)?;
            let folder = FolderIndex::new(&names);
            for (id, expected) in samples.standard {
                if let SampleIdentity::Standard { set, sound: Sound::Hit(role), index } = id
                    && standard_plays(&folder, set, role, index.get() as i32) != expected
                {
                    return Err(format!("{} would play a different sound. Redo stopped.", crate::lane_name(&id)));
                }
            }
        }
        Ok(())
    }
}

impl Application {
    pub(crate) fn redo_with_layout(&mut self) -> Result<(), String> {
        self.redo_towards(None)
    }

    pub(crate) fn redo_towards(&mut self, target: Option<usize>) -> Result<(), String> {
        if self.start_kit_redo(target)? {
            return Ok(());
        }
        self.finish_redo()
    }

    fn start_kit_redo(&mut self, target: Option<usize>) -> Result<bool, String> {
        let doc = self.document().ok_or("Open a difficulty first")?;
        let history = &doc.composer.history;
        let position = history.position();
        let tail = history.steps().get(position).copied() == Some(dawsu_editor_composer::Composer::TAIL_STEP);
        if !history.can_redo() || !tail && history.steps().get(position).copied() != Some(crate::drum_view::LOAD_KIT) {
            return Ok(false);
        }
        if self.is_busy() || self.save_review_pending() {
            return Err("Finish the current job before redoing a Drum Kit.".into());
        }
        let key = history.evicted() + position as u64 + 1;
        let samples = doc.drum_history.get(&key).cloned().ok_or("Missing Drum Kit sample history.")?;
        let root = doc.path.parent().ok_or("Missing mapset folder.")?.to_owned();
        let mut claims = Claims { pending: doc.pending.clone(), added: Vec::new() };
        let undo = self.jobs.async_jobs.kit_undo.barrier()?;
        let (tx, rx) = mpsc::channel();
        let job = KitRedo {
            rx,
            path: doc.path.clone(),
            generation: self.document_generation(),
            history: history.version(),
            position,
            pending: doc.pending.revision(),
            target,
        };
        std::thread::Builder::new()
            .name("kit-redo".into())
            .spawn(move || {
                let result = undo.map(|done| done.recv()).transpose().map_err(|_| "Drum Kit claim worker stopped.".to_owned()).and_then(|_| {
                    if tail {
                        for (file, _) in &samples.added {
                            crate::hit_tail::files::check_slot(&root, &claims.pending, &file.name, Some(&file.sha256))?;
                        }
                    }
                    claims.prepare(&root, samples)
                });
                if result.is_ok() {
                    let (accept, reply) = mpsc::channel();
                    if tx.send(Ok((claims.pending.clone(), accept))).is_ok() && reply.recv().is_ok() {
                        claims.added.clear();
                        return;
                    }
                }
                drop(claims);
                let _ = tx.send(Err(result.err().unwrap_or_else(|| "The difficulty or history changed. Redo stopped.".into())));
            })
            .map_err(|e| e.to_string())?;
        self.jobs.async_jobs.kit_redo = Some(job);
        self.jobs.busy = true;
        self.bump_view_revision();
        Ok(true)
    }

    pub(crate) fn poll_kit_redo(&mut self) {
        let Some(job) = &self.jobs.async_jobs.kit_redo else { return };
        let result = match job.rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err("Drum Kit redo worker stopped.".into()),
        };
        let target = job.target;
        let prepared = match result {
            Ok((pending, accept)) => {
                if self.document_generation() != job.generation
                    || self.document().is_none_or(|doc| {
                        let h = &doc.composer.history;
                        doc.path != job.path
                            || doc.pending.revision() != job.pending
                            || h.version() != job.history
                            || h.position() != job.position
                            || !h.can_redo()
                            || !matches!(h.steps().get(job.position).copied(), Some(crate::drum_view::LOAD_KIT | dawsu_editor_composer::Composer::TAIL_STEP))
                    })
                {
                    // Dropping accept requests rollback. Stay busy until the worker confirms cleanup.
                    return;
                }
                Ok((pending, accept))
            }
            Err(error) => Err(error),
        };
        self.jobs.async_jobs.kit_redo = None;
        self.jobs.busy = false;
        let result = prepared.and_then(|(pending, accept)| {
            accept.send(()).map_err(|_| "Drum Kit redo worker stopped.")?;
            self.doc_session.document.as_mut().unwrap().pending = pending;
            self.finish_redo()
        });
        if let Err(error) = result {
            self.set_error(Some(error));
        } else {
            self.refresh_recovery_edit();
            self.sync_audio();
            if let Some(to) = target
                && self.document().is_some_and(|doc| doc.composer.history.position() < to)
            {
                self.go_to_history(to);
            }
        }
        self.bump_view_revision();
    }
}

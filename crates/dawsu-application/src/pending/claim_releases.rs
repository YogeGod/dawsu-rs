//! Serialize kit claim removal across history jumps. Only Redo's worker waits.
use super::{Pending, PendingFile, Presence, next_revision};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};

pub(super) fn release_claim(claim: &Path, digest: &str) {
    #[cfg(test)]
    super::CLAIM_READS.set(super::CLAIM_READS.get() + 1);
    if std::fs::read(claim).is_ok_and(|owner| owner == digest.as_bytes()) {
        let _ = std::fs::remove_file(claim);
    }
}

enum Work {
    Release(Vec<(PathBuf, String)>, Option<Arc<Presence>>, Arc<()>),
    Flush(mpsc::Sender<()>),
}

#[derive(Default)]
pub(crate) struct ClaimReleases {
    worker: Option<mpsc::Sender<Work>>,
    active: Arc<()>,
}

const STOPPED: &str = "The Drum Kit claim worker stopped.";

impl ClaimReleases {
    pub(crate) fn writing(&self) -> bool {
        Arc::strong_count(&self.active) > 1
    }

    pub(crate) fn enqueue(&mut self, pending: &mut Pending, files: Vec<&PendingFile>, presence: Option<Arc<Presence>>) -> Result<(), String> {
        if files.is_empty() {
            return Ok(());
        }
        let store = pending.store.as_ref().ok_or("Missing sample store.")?;
        let claims = files.iter().map(|file| (store.claims.join(file.name.to_ascii_lowercase()), file.sha256.clone())).collect();
        if self.worker.is_none() {
            let (tx, rx) = mpsc::channel();
            std::thread::Builder::new()
                .name("kit-undo".into())
                .spawn(move || {
                    for work in rx {
                        match work {
                            // Keep the mapset session live so reopening cannot reclaim these names mid-batch.
                            Work::Release(claims, _presence, _active) => {
                                for (path, digest) in claims {
                                    release_claim(&path, &digest);
                                }
                            }
                            Work::Flush(done) => {
                                let _ = done.send(());
                            }
                        }
                    }
                })
                .map_err(|e| e.to_string())?;
            self.worker = Some(tx);
        }
        self.worker.as_ref().unwrap().send(Work::Release(claims, presence, self.active.clone())).map_err(|_| STOPPED)?;
        let current = Arc::make_mut(&mut pending.files);
        for file in files {
            current.remove(&file.name.to_ascii_lowercase());
        }
        pending.revision = next_revision();
        Ok(())
    }

    pub(crate) fn barrier(&self) -> Result<Option<mpsc::Receiver<()>>, String> {
        let Some(worker) = &self.worker else { return Ok(None) };
        let (tx, rx) = mpsc::channel();
        worker.send(Work::Flush(tx)).map_err(|_| STOPPED)?;
        Ok(Some(rx))
    }
}

//! Behavioral reference: Mapset Verifier 7a4c18d by Naxesss and Mapset Verifier contributors (GPL-3.0).
use super::{Checks, Outcome};
use crate::Application;
use std::{
    path::Path,
    sync::{
        Arc,
        mpsc::{self, TryRecvError},
    },
};
pub(super) type Revision = (u64, u64, u64);
fn revision(app: &Application) -> Revision {
    (app.document_generation(), app.document().map_or(0, |d| d.composer.history.version()), app.beatmap_save_revision())
}
impl Checks {
    pub fn running(&self) -> bool {
        self.mv.is_some()
    }
    pub fn result(&self) -> Option<Arc<Outcome>> {
        self.result.clone()
    }
    pub fn stale(&self, app: &Application) -> bool {
        self.started.is_some_and(|r| r != revision(app))
    }
    pub fn verify(&mut self, app: &Application) {
        let Some(doc) = app.document() else { return };
        if self.running() || self.generation != Some(app.document_generation()) || self.report.as_ref().is_none_or(|r| r.practice) {
            return;
        }
        let Some(folder) = doc.path.parent().map(Path::to_owned) else { return };
        let (tx, rx) = mpsc::channel();
        self.started = Some(revision(app));
        self.mv = Some(rx);
        self.result = None;
        std::thread::spawn(move || {
            let plain = dawsu_foundation::path::plain_os_path(&folder);
            let _ = tx.send(dawsu_mv_client::verify(&plain, ([127, 0, 0, 1], 5005).into()));
        });
    }
    pub(super) fn poll_mv(&mut self) {
        if let Some(rx) = &self.mv {
            match rx.try_recv() {
                Ok(o) => {
                    self.result = Some(Arc::new(o));
                    self.mv = None
                }
                Err(TryRecvError::Disconnected) => {
                    self.mv = None;
                    self.result = Some(Arc::new(Outcome::Failed("Verifier worker stopped".into())))
                }
                Err(TryRecvError::Empty) => {}
            }
        }
    }
}
#[cfg(test)]
#[path = "../../../../tests/crates/dawsu-application/unit/rc_audit/mv_job.rs"]
mod tests;

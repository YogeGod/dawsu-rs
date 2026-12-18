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
mod tests {
    use super::*;
    #[test]
    fn practice_report_never_starts_a_verifier_job() {
        let scratch = dawsu_test_support::Scratch::new("rc-practice");
        let path = scratch.path("practice.osu");
        std::fs::write(&path, "osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,1,80,1,0\n[HitObjects]\n256,192,1000,1,0,1:0:1:0:\n").unwrap();
        let mut app = Application::headless();
        app.doc_session.document = Some(crate::Document::read(&path).unwrap());
        let mut checks = Checks {
            generation: Some(app.document_generation()),
            report: Some(Arc::new(crate::rc_audit::Report { practice: true, ..Default::default() })),
            ..Default::default()
        };
        checks.verify(&app);
        assert!(!checks.running());
        assert!(checks.started.is_none());
    }

    #[test]
    fn generation_and_history_guard() {
        let mut app = Application::headless();
        let (tx, rx) = mpsc::channel();
        let mut checks = Checks { generation: Some(app.document_generation()), mv: Some(rx), started: Some(revision(&app)), ..Default::default() };
        assert!(checks.running());
        assert!(!app.is_busy());
        app.doc_session.document_generation += 1;
        assert!(checks.stale(&app));
        assert!(checks.poll(&app).is_none());
        assert!(tx.send(Outcome::Offline).is_err());
        assert!(checks.result().is_none());
    }
}

//! Behavioral reference: Mapset Verifier 7a4c18d by Naxesss and Mapset Verifier contributors (GPL-3.0).
//! Read-only inspector jobs. File checks and Save simulation run away from egui.
use crate::{
    Application, ViewStateToken,
    document::{PrepareSaveInput, prepare_save},
};
pub use dawsu_hitsounding::ranking_criteria::{Finding, Level};
use dawsu_hitsounding::{Decompiled, decompile, ranking_criteria};
pub use dawsu_mv_client::Outcome;
use dawsu_osu_format::OsuFile;
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{self, Receiver, TryRecvError},
    },
    time::{Duration, Instant},
};

#[derive(Default, Debug)]
pub struct Report {
    pub findings: Vec<Finding>,
    pub counts: [usize; 3],
    pub practice: bool,
    pub version: String,
}
impl Report {
    fn finish(&mut self) {
        self.counts = [0; 3];
        for item in &self.findings {
            self.counts[item.level as usize] += 1
        }
    }
}
mod mv_job;
mod sample_health;
use mv_job::Revision;
use sample_health::{Cache, DiskState, disk_state, scan};
type Batch = (Arc<Report>, Cache, DiskState);
#[derive(Default)]
pub struct Checks {
    generation: Option<u64>,
    token: Option<ViewStateToken>,
    live: Option<Receiver<Batch>>,
    // Dropping the inspector or switching documents releases the worker's only owner.
    owner: Arc<()>,
    stopped: bool,
    cache: Cache,
    disk: DiskState,
    probe: Option<Receiver<DiskState>>,
    refresh: Option<Instant>,
    report: Option<Arc<Report>>,
    mv: Option<Receiver<Outcome>>,
    started: Option<Revision>,
    result: Option<Arc<Outcome>>,
}
impl Checks {
    pub fn stopped(&self) -> bool {
        self.stopped
    }

    pub fn retry(&mut self) {
        self.stopped = false;
        self.token = None;
    }

    pub fn checking(&self) -> bool {
        self.live.is_some() || self.probe.is_some()
    }
    pub fn live_rc_report(&self) -> Option<Arc<Report>> {
        self.report.clone()
    }
    pub fn poll(&mut self, app: &Application) -> Option<Arc<Report>> {
        let generation = app.document_generation();
        if self.generation != Some(generation) {
            *self = Self { generation: Some(generation), ..Default::default() }
        }
        let doc = app.document()?;
        self.poll_mv();
        if self.stopped {
            return self.live_rc_report();
        }
        let key = app.view_state_token().without_transport();
        // Cancel a superseded preview, but wait for its channel to close before
        // spawning another. Rapid edits must not fan out into concurrent mixdowns.
        if self.live.is_some() && self.token.is_some_and(|old| old != key) {
            self.owner = Arc::new(());
            self.token = None;
        }
        if let Some(rx) = &self.live {
            match rx.try_recv() {
                Ok((report, cache, disk)) => {
                    self.disk = disk;
                    self.live = None;
                    self.cache = cache;
                    if self.token == Some(key) {
                        self.report = Some(report);
                        self.refresh = Some(Instant::now() + Duration::from_secs(3))
                    }
                }
                Err(TryRecvError::Disconnected) => {
                    self.live = None;
                    if self.token.is_some() {
                        self.stopped = true;
                        return self.live_rc_report();
                    }
                }
                Err(TryRecvError::Empty) => return self.report.clone(),
            }
        }
        // A periodic stamp probe catches external edits without re-running Save on an idle map.
        if self.token == Some(key) {
            if let Some(rx) = &self.probe {
                match rx.try_recv() {
                    Ok(disk) if disk == self.disk => self.refresh = Some(Instant::now() + Duration::from_secs(3)),
                    Err(TryRecvError::Empty) => return self.live_rc_report(),
                    _ => self.refresh = None,
                }
                self.probe = None;
            }
            if let Some(deadline) = self.refresh {
                if Instant::now() >= deadline {
                    let root = doc.path.parent()?.to_owned();
                    let (tx, rx) = mpsc::channel();
                    self.probe = Some(rx);
                    std::thread::spawn(move || {
                        let _ = tx.send(disk_state(&root));
                    });
                }
                return self.live_rc_report();
            }
        }
        self.probe = None;
        let path = doc.path.clone();
        let file = doc.file.clone();
        let hits = doc.composer.hitsounds().clone();
        let hs = doc.hs_mode;
        let pending = doc.pending.clone();
        let dirty = app.has_dirty_beatmap();
        let inputs = dirty.then(|| {
            (
                doc.compile_base.clone(),
                doc.written.clone(),
                doc.owned_hs_circles.clone(),
                app.shell.preferences.default_samples.clone(),
                app.doc_session.project.clone(),
                app.shell.preferences.clean_redundant_greenlines,
                app.shell.preferences.silent_hitnormals,
            )
        });
        let (tx, rx) = mpsc::channel();
        self.live = Some(rx);
        self.token = Some(key);
        let mut cache = std::mem::take(&mut self.cache);
        let owner = Arc::downgrade(&self.owner);
        std::thread::spawn(move || {
            let cancelled = || owner.strong_count() == 0;
            let mut report = Report {
                practice: crate::practice::is_practice_mapset_path(&path),
                version: file.value("Metadata", "Version").unwrap_or_default(),
                ..Default::default()
            };
            let root = path.parent().unwrap_or(Path::new(""));
            let disk = disk_state(root);
            if cancelled() {
                return;
            }
            let mut rows = scan(root, &path, &file, &hits, &pending, &mut cache, &cancelled);
            if cancelled() {
                return;
            }
            // Use the actual Save planner (never PreparedSave::apply), including headroom,
            // prior mix reuse and green-line placement. Check the serialized result.
            let plan = inputs.map(|(base, written, owned, defaults, project, clean, silent_hitnormals)| {
                prepare_save(
                    PrepareSaveInput {
                        file: base,
                        hits: &hits,
                        written: &written,
                        expected: file.original_bytes().to_vec(),
                        path: &path,
                        backups: PathBuf::new(),
                        hs,
                        owned: &owned,
                        defaults: &defaults,
                        pending: &pending,
                        project: project.as_ref(),
                        review: false,
                        clean_redundant_greenlines: clean,
                        silent_hitnormals,
                        beat_divisor_override: None,
                    },
                    &cancelled,
                    &mut vec![],
                    &mut |_, _| {},
                )
            });
            if cancelled() {
                return;
            }
            let mut checked = false;
            if let Some(Ok(plan)) = plan {
                let output = OsuFile::read(plan.out.to_bytes()).file;
                if let Decompiled::Done(saved) = decompile(&output, &[], &cancelled, &mut |_, _| {}) {
                    report.findings = ranking_criteria::check(&saved, &output, hs);
                    checked = true;
                }
            }
            if cancelled() {
                return;
            }
            if !checked {
                report.findings = ranking_criteria::check(&hits, &file, hs);
                if dirty {
                    rows.push(Finding {
                        level: Level::Warning,
                        time: None,
                        message: "Save preview unavailable. Mixed volumes are estimates".into(),
                        dawsu_only: true,
                    })
                }
            }
            report.findings.extend(rows);
            report.finish();
            let _ = tx.send((Arc::new(report), cache, disk));
        });
        self.report.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disconnected_check_does_not_restart_on_idle_frames() {
        let scratch = dawsu_test_support::Scratch::new("rc-worker-stop");
        let path = scratch.path("map.osu");
        std::fs::write(&path, "osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,1,80,1,0\n[HitObjects]\n256,192,1000,1,0,1:0:1:0:\n").unwrap();
        let mut app = Application::headless();
        app.doc_session.document = Some(crate::Document::read(&path).unwrap());
        let (tx, rx) = mpsc::channel();
        drop(tx);
        let mut checks = Checks {
            generation: Some(app.document_generation()),
            token: Some(app.view_state_token().without_transport()),
            live: Some(rx),
            ..Default::default()
        };
        for _ in 0..3 {
            checks.poll(&app);
            assert!(!checks.checking());
        }
        assert!(checks.stopped());
        checks.retry();
        assert!(!checks.stopped());
        let (tx, rx) = mpsc::channel();
        checks.live = Some(rx);
        checks.token = Some(app.view_state_token().without_transport());
        let superseded = Arc::downgrade(&checks.owner);
        app.bump_view_revision();
        checks.poll(&app);
        assert!(superseded.upgrade().is_none());
        assert!(checks.checking());
        drop(tx);
        let previous = Arc::downgrade(&checks.owner);
        app.doc_session.document_generation += 1;
        app.doc_session.document = None;
        checks.poll(&app);
        assert!(previous.upgrade().is_none());
    }

    #[test]
    fn report_reads_only_clone_the_cached_arc() {
        let report = Arc::new(Report::default());
        let state = Checks { report: Some(report.clone()), ..Checks::default() };
        for _ in 0..120 {
            assert!(Arc::ptr_eq(&report, &state.live_rc_report().unwrap()))
        }
    }
}

//! Behavioral reference: Mapset Verifier 7a4c18d by Naxesss and Mapset Verifier contributors (GPL-3.0).
//! Read-only inspector jobs. File checks and Save simulation run away from egui.
use crate::{
    Application, ViewStateToken,
    document::{PrepareSaveInput, prepare_save},
    sample_checks::{self, Analysis as Health, SampleHealthIssue as Issue},
};
pub use dawsu_hitsounding::ranking_criteria::{Finding, Level};
use dawsu_hitsounding::{
    Decompiled, Hitsounds, LaneSource, decompile,
    ranking_criteria::{self, breaks},
};
pub use dawsu_mv_client::Outcome;
use dawsu_osu_format::OsuFile;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{self, Receiver, TryRecvError},
    },
    time::{Duration, Instant, SystemTime},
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
// MV pin 7a4c18d: CheckHitsoundDiff.cs:42,55-57.
fn stray(name: &str, objects: bool) -> Option<Finding> {
    let lower = name.to_ascii_lowercase();
    let matches = lower == "_hs_" || lower.split_once("hit").is_some_and(|(_, rest)| rest.contains("sound"));
    if !matches && !crate::desktop_services::is_hs_version_name(name, objects) {
        return None;
    }
    Some(Finding {
        level: if matches { Level::Problem } else { Level::Warning },
        time: None,
        message: format!("Check whether [{name}] belongs in the submitted mapset"),
        dawsu_only: !matches,
    })
}

#[derive(Default)]
struct Usage {
    first: f64,
    drain: f64,
    times: Vec<f64>,
}
impl Usage {
    // MV pin 7a4c18d: CheckHitSoundImbalance.cs:164-196 and Common.CollectHitSoundFrequency.
    fn frequent(&self, ratio: f32) -> bool {
        let mut last = self.first;
        let mut weight = 0.;
        for &at in &self.times {
            weight = (weight + 1.) * 0.8_f64.powf((at - last) / 1000.);
            if weight >= f64::from(14. / ratio) {
                return true;
            }
            last = at;
        }
        !self.times.is_empty() && self.drain <= 10000. * self.times.len() as f64
    }
}
type Uses = BTreeMap<String, Vec<Usage>>;
fn collect(uses: &mut Uses, hits: &Hitsounds, file: &OsuFile) {
    let objects = file.hit_objects();
    let Some(first) = objects.first().map(|o| o.time()) else { return };
    let end = hits.moments().last().map_or(first, |m| m.time().ms());
    let drain = end - first - breaks(file).iter().map(|(a, b)| (b.min(end) - a.max(first)).max(0.)).sum::<f64>();
    let mut local = BTreeMap::<String, Usage>::new();
    let mut seen = BTreeSet::new();
    let mut record = |obj: dawsu_hitsounding::ObjectId, id: &dawsu_foundation::SampleIdentity, at: f64| {
        if let Some(LaneSource::File(name)) = hits.lane(id).map(|l| &l.source)
            && seen.insert((obj, name))
        {
            local.entry(name.clone()).or_insert_with(|| Usage { first, drain, times: vec![] }).times.push(at);
        }
    };
    let starts: BTreeMap<_, _> = objects.iter().map(|o| (o.line(), o.time())).collect();
    for m in hits.moments() {
        let obj = match m.place() {
            dawsu_hitsounding::Place::SliderNode { object, .. } | dawsu_hitsounding::Place::Circle(object) | dawsu_hitsounding::Place::SpinnerEnd(object) => {
                object
            }
            _ => continue,
        };
        for id in m.hits() {
            record(obj, id, starts.get(&obj.line()).copied().unwrap_or(m.time().ms()));
        }
    }
    for body in hits.bodies() {
        for id in body.playable_lanes() {
            record(body.object(), &id, body.start().ms());
        }
    }
    for usage in local.values_mut() {
        usage.times.sort_by(f64::total_cmp);
    }
    for (name, u) in local {
        uses.entry(name).or_default().push(u)
    }
}
type Stamp = (SystemTime, u64);

type Cache = BTreeMap<String, (Stamp, Health)>;
fn stamp(path: &Path) -> Option<Stamp> {
    let meta = fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}
fn health(out: &mut Vec<Finding>, (report, delay): &Health, usage: &[Usage]) {
    use Level::*;
    // MV pin 7a4c18d: CheckHitSoundLength.cs:52, CheckHitSoundFormat.cs:54,
    // CheckSilentHitSounds.cs:49, CheckHitSoundDelay.cs:167-184.
    for issue in &report.issues {
        let (level, local) = match issue {
            Issue::TooShort { .. } | Issue::NonStandardSilence { .. } | Issue::Mp3ActiveHitsound => (Problem, false),
            Issue::SilentChannel { .. } | Issue::Unreadable => (Warning, false),
            Issue::StereoImbalance { ratio, .. } => (if usage.iter().any(|u| u.frequent(*ratio)) { Warning } else { Minor }, false),
            Issue::LateImpact { .. } => continue,
            Issue::TruePeakHot { .. } | Issue::SampleRateTooHigh { .. } | Issue::TooSmallForStable { .. } => (Warning, true),
        };
        let message = match issue {
            Issue::SampleRateTooHigh { hz } => format!("{} uses {hz} Hz, above the recommended 48 kHz", report.name),
            Issue::Unreadable => format!("Error checking {}. The audio could not be decoded", report.name),
            _ => issue.plain_english(&report.name),
        };
        out.push(Finding { level, time: None, message, dawsu_only: local });
    }
    if let Some((ms, pure)) = delay
        && *ms > 0
    {
        out.push(Finding::new(
            if *pure >= 5 {
                Problem
            } else if *ms >= 5 {
                Warning
            } else {
                Minor
            },
            None,
            format!("{} takes {ms} ms to reach half its peak", report.name),
        ))
    }
}
fn scan(root: &Path, active: &Path, file: &OsuFile, hits: &Hitsounds, cache: &mut Cache) -> Vec<Finding> {
    let mut uses = Uses::new();
    collect(&mut uses, hits, file);
    let mut rows = vec![];
    let listing = dawsu_osu_format::list_folder(root).unwrap_or_default();
    for name in listing.iter().filter(|n| n.to_ascii_lowercase().ends_with(".osu")) {
        let Ok(path) = crate::safe_child(root, name) else { continue };
        let Ok(bytes) = fs::read(&path) else { continue };
        let other = OsuFile::read(bytes).file;
        if let Some(f) = stray(&other.value("Metadata", "Version").unwrap_or_default(), !other.hit_objects().is_empty()) {
            rows.push(f)
        }
        if path.file_name() != active.file_name()
            && let Decompiled::Done(sibling) = decompile(&other, &listing, &|| false, &mut |_, _| {})
        {
            collect(&mut uses, &sibling, &other)
        }
    }
    cache.retain(|name, _| uses.contains_key(name));
    for (name, usage) in uses {
        let Ok(path) = crate::safe_child(root, &name) else {
            cache.remove(&name);
            continue;
        };
        let Some(current) = stamp(&path) else {
            cache.remove(&name);
            continue;
        };
        if cache.get(&name).is_none_or(|(s, _)| *s != current) {
            cache.remove(&name);
            if let Ok(result) = sample_checks::inspect_with_delay(&path) {
                cache.insert(name.clone(), (current, result));
            }
        }
        if let Some((_, report)) = cache.get(&name) {
            health(&mut rows, report, &usage)
        }
    }
    rows
}

type Revision = (u64, u64, u64);
fn revision(app: &Application) -> Revision {
    (app.document_generation(), app.document().map_or(0, |d| d.composer.history.version()), app.beatmap_save_revision())
}
type Batch = (Arc<Report>, Cache, DiskState);
type DiskState = BTreeMap<String, Stamp>;
fn disk_state(root: &Path) -> DiskState {
    dawsu_osu_format::list_folder(root)
        .unwrap_or_default()
        .into_iter()
        .filter(|name| name.rsplit_once('.').is_some_and(|(_, ext)| matches!(ext.to_ascii_lowercase().as_str(), "osu" | "wav" | "ogg" | "mp3")))
        .filter_map(|name| Some((name.clone(), stamp(&crate::safe_child(root, &name).ok()?)?)))
        .collect()
}
#[derive(Default)]
pub struct Checks {
    generation: Option<u64>,
    token: Option<ViewStateToken>,
    live: Option<Receiver<Batch>>,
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
    pub fn running(&self) -> bool {
        self.mv.is_some()
    }
    pub fn checking(&self) -> bool {
        self.live.is_some() || self.probe.is_some()
    }
    pub fn live_rc_report(&self) -> Option<Arc<Report>> {
        self.report.clone()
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
    pub fn poll(&mut self, app: &Application) -> Option<Arc<Report>> {
        let generation = app.document_generation();
        if self.generation != Some(generation) {
            *self = Self { generation: Some(generation), ..Default::default() }
        }
        let doc = app.document()?;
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
        let key = app.view_state_token().without_transport();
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
                    self.token = None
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
        let dirty = app.has_dirty_beatmap();
        let inputs = dirty.then(|| {
            (
                doc.compile_base.clone(),
                doc.written.clone(),
                doc.pending.clone(),
                doc.owned_hs_circles.clone(),
                app.preferences.default_samples.clone(),
                app.project.clone(),
                app.preferences.clean_redundant_greenlines,
            )
        });
        let (tx, rx) = mpsc::channel();
        self.live = Some(rx);
        self.token = Some(key);
        let mut cache = std::mem::take(&mut self.cache);
        std::thread::spawn(move || {
            let mut report = Report {
                practice: crate::practice::is_practice_mapset_path(&path),
                version: file.value("Metadata", "Version").unwrap_or_default(),
                ..Default::default()
            };
            let root = path.parent().unwrap_or(Path::new(""));
            let disk = disk_state(root);
            let mut rows = scan(root, &path, &file, &hits, &mut cache);
            // Use the actual Save planner (never PreparedSave::apply), including headroom,
            // prior mix reuse and green-line placement. Check the serialized result.
            let plan = inputs.map(|(base, written, pending, owned, defaults, project, clean)| {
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
                        beat_divisor_override: None,
                    },
                    &|| false,
                    &mut vec![],
                    &mut |_, _| {},
                )
            });
            let mut checked = false;
            if let Some(Ok(plan)) = plan {
                let output = OsuFile::read(plan.out.to_bytes()).file;
                if let Decompiled::Done(saved) = decompile(&output, &[], &|| false, &mut |_, _| {}) {
                    report.findings = ranking_criteria::check(&saved, &output, hs);
                    checked = true;
                }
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
    fn changed_and_deleted_samples_are_rechecked() {
        let scratch = dawsu_test_support::Scratch::new("rc-replace");
        let path = scratch.path("test.osu");
        let root = path.parent().unwrap();
        let bytes =
            b"osu file format v14\n[General]\nMode:0\n[Metadata]\nVersion:Hard\n[TimingPoints]\n0,500,4,1,3,80,1,0\n[HitObjects]\n256,192,1000,1,0,1:0:3:0:\n";
        fs::write(&path, bytes).unwrap();
        let sample = root.join("normal-hitnormal3.wav");
        fs::write(&sample, b"broken").unwrap();
        fs::write(root.join("unused.wav"), b"broken").unwrap();
        let doc = crate::Document::read(&path).unwrap();
        let mut cache = Cache::new();
        let mut check = || scan(root, &path, &doc.file, doc.composer.hitsounds(), &mut cache);
        let first = check();
        assert_eq!(first.len(), 1);
        assert!(first[0].message.contains("Error checking"));
        std::thread::sleep(Duration::from_millis(35));
        fs::write(&sample, sample_checks::encode_pcm16_wav(&[0.4; 2400], 48000, 1).unwrap()).unwrap();
        assert!(check().is_empty());
        fs::write(&sample, b"broken again").unwrap();
        assert_eq!(check().len(), 1);
        fs::remove_file(&sample).unwrap();
        assert!(check().is_empty());
        assert!(cache.is_empty());
    }
    #[test]
    fn generation_and_history_guard() {
        let mut app = Application::headless();
        let (tx, rx) = mpsc::channel();
        let mut checks = Checks { generation: Some(app.document_generation()), mv: Some(rx), started: Some(revision(&app)), ..Default::default() };
        assert!(checks.running());
        assert!(!app.is_busy());
        app.document_generation += 1;
        assert!(checks.stale(&app));
        assert!(checks.poll(&app).is_none());
        assert!(tx.send(Outcome::Offline).is_err());
        assert!(checks.result().is_none());
    }
    #[test]
    fn severity_table() {
        use Level::*;
        for (issue, level, local) in [
            (Issue::TooShort { duration_ms: 24. }, Problem, false),
            (Issue::Mp3ActiveHitsound, Problem, false),
            (Issue::NonStandardSilence { bytes: 500 }, Problem, false),
            (Issue::SilentChannel { side: "left" }, Warning, false),
            (Issue::StereoImbalance { ratio: 2., louder: "right" }, Minor, false),
            (Issue::TruePeakHot { true_peak_dbtp: 1. }, Warning, true),
            (Issue::TooSmallForStable { bytes: 500 }, Warning, true),
            (Issue::SampleRateTooHigh { hz: 96000 }, Warning, true),
            (Issue::Unreadable, Warning, false),
        ] {
            let mut r = sample_checks::inspect_pcm("a.wav", &[0.4; 2400], 48000, 1, 4844, true);
            r.issues = vec![issue];
            let mut rows = vec![];
            health(&mut rows, &(r, None), &[]);
            assert_eq!((rows[0].level, rows[0].dawsu_only), (level, local));
        }
        for (delay, level) in [((1, 1), Minor), ((4, 4), Minor), ((5, 4), Warning), ((5, 5), Problem)] {
            let r = sample_checks::inspect_pcm("a.wav", &[0.4; 2400], 48000, 1, 4844, true);
            let mut rows = vec![];
            health(&mut rows, &(r, Some(delay)), &[]);
            assert_eq!(rows[0].level, level);
        }
    }
    #[test]
    fn report_reads_only_clone_the_cached_arc() {
        let report = Arc::new(Report::default());
        let state = Checks { report: Some(report.clone()), ..Checks::default() };
        for _ in 0..120 {
            assert!(Arc::ptr_eq(&report, &state.live_rc_report().unwrap()))
        }
    }
    #[test]
    fn stereo_notice_does_not_change_mix_audio() {
        let samples = [0.25, 0.1].repeat(4800);
        let report = sample_checks::inspect_pcm("stereo.wav", &samples, 48000, 2, 19244, true);
        assert!(matches!(report.issues.as_slice(), [Issue::StereoImbalance { .. }]));
        let bytes = sample_checks::encode_pcm16_wav(&samples, 48000, 2).unwrap();
        assert!(sample_checks::auto_fix_wav_bytes(&bytes).unwrap().is_none());
    }
    #[test]
    fn names_and_density() {
        for name in ["Hit Sounds", "_hs_", "HiT more SOUND"] {
            assert_eq!(stray(name, true).unwrap().level, Level::Problem)
        }
        assert!(stray("HS", true).unwrap().dawsu_only);
        assert!(stray("Hard", false).unwrap().dawsu_only);
        assert!(stray("Hard", true).is_none());
        let mut usage = Usage { first: 0., drain: 200000., times: vec![0.; 6] };
        assert!(!usage.frequent(2.));
        usage.times.push(0.);
        assert!(usage.frequent(2.));
        usage.times = vec![0., 100000.];
        assert!(!usage.frequent(2.));
        usage.drain = 20000.;
        assert!(usage.frequent(2.));
    }
}

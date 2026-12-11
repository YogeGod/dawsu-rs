//! Cross-difficulty integrity worker for Mapset Overview (P3-03 S3/S4).
//!
//! Runs `dawsu_hitsounding::integrity::check` on a background thread for each child difficulty
//! against the chosen master. Read-only: never edits a `.osu` file, never enters `Presence`,
//! never moves pending files, and never sets `Application::busy`.
//!
//! Closed-master read-only loader parity with `app_save_io::load` (M3):
//! 1. `Document::read_matching(master_path, None)` (reads `.osu` + `list_folder`)
//! 2. `project::Project::load(project_root, None, &document.path)` (read-only)
//! 3. Pending sample names (`project.settings.pending_samples`) added to `hits` + folder listing
//! 4. Editable hit gains (`gain_recovery::restore`)
//! 5. Loose/unanchored hits (`app_save_io::restore_project_hits`)
//! 6. Lane slots (`project.settings.lane_slots`)
//! 7. Left-out moments (`unwritten::restore`)
//!
//! If any project restore step fails, the master falls back to `NotChecked`.

use super::{DiffSummary, RowStatus};
use crate::{Application, Document, app_save_io::restore_project_hits, gain_recovery, project, unwritten};
use dawsu_hitsounding::Hitsounds;
use dawsu_hitsounding::integrity::{IntegrityOutcome, IntegrityReport, check, import_options};
use dawsu_osu_format::{OsuFile, list_folder};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Instant, SystemTime};

/// Which difficulty is currently acting as the master for integrity diagnostics (OD1).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum MasterPick {
    /// No difficulty qualifies automatically and the user has not picked one.
    #[default]
    None,
    /// Exactly one `[Hitsounds]` difficulty with sounding moments was picked automatically.
    Auto(PathBuf),
    /// Multiple `[Hitsounds]` difficulties with sounding moments exist; the user must pick.
    Ambiguous(Vec<PathBuf>),
    /// The user explicitly picked this difficulty for the current session.
    User(PathBuf),
}

impl MasterPick {
    /// The resolved master path, if one is active (`Auto` or `User`).
    pub fn path(&self) -> Option<&Path> {
        match self {
            Self::Auto(p) | Self::User(p) => Some(p.as_path()),
            Self::None | Self::Ambiguous(_) => None,
        }
    }
}

/// Per-row cross-difficulty integrity state shown in the Mapset Overview.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum RowIntegrity {
    /// This row is the active master.
    Master,
    /// Waiting for the background check to finish.
    #[default]
    Pending,
    /// No master is active (`MasterPick::None` or `MasterPick::Ambiguous`).
    NoMaster,
    /// Not checked (unsupported mode, unreadable, dirty open child, refused, or loader failure).
    NotChecked(String),
    /// Completed dry-run integrity report against the master.
    Report(Arc<IntegrityReport>),
}

/// Picks the active master difficulty for `rows` (OD1).
///
/// - A `user_pick` wins while it still matches a `RowStatus::Ready` row.
/// - Otherwise, if exactly one `Ready` row has `is_hs` and at least one sounding hit, it is `Auto`.
/// - Two or more qualifying `is_hs` rows produce `Ambiguous`; zero produce `None`.
pub fn pick_master(rows: &[DiffSummary], user_pick: Option<&Path>) -> MasterPick {
    if let Some(pick) = user_pick
        && let Some(row) = rows.iter().find(|r| r.status == RowStatus::Ready && same_path(&r.path, pick))
    {
        return MasterPick::User(row.path.clone());
    }
    let hs: Vec<PathBuf> = rows.iter().filter(|r| r.status == RowStatus::Ready && r.is_hs && !r.hits.is_empty()).map(|r| r.path.clone()).collect();
    match hs.len() {
        0 => MasterPick::None,
        1 => MasterPick::Auto(hs.into_iter().next().unwrap()),
        _ => MasterPick::Ambiguous(hs),
    }
}

/// Normalised path comparison (`\\?\` stripped via `dawsu_foundation::display_path`, case-folded on Windows).
pub fn same_path(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| {
        let s = dawsu_foundation::display_path(p);
        if cfg!(windows) { s.to_ascii_lowercase() } else { s }
    };
    norm(a) == norm(b)
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum MasterKey {
    Open { path: PathBuf, generation: u64, history_version: u64 },
    Disk { path: PathBuf, stamp: Option<(u64, SystemTime)> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CacheKey {
    master: MasterKey,
    child_stamp: Option<(u64, SystemTime)>,
    listing_hash: u64,
}

enum OpenMasterSource {
    Open { path: PathBuf, generation: u64, history_version: u64, hits: Box<Hitsounds>, file: Box<OsuFile>, pending_names: Vec<String> },
    Disk { path: PathBuf, project_root: Option<PathBuf>, defaults: PathBuf },
}

struct ChildTarget {
    path: PathBuf,
    status: RowStatus,
    open_is_dirty: bool,
}

struct IntegrityJobInput {
    generation: u64,
    folder: PathBuf,
    master: OpenMasterSource,
    children: Vec<ChildTarget>,
    cache: HashMap<PathBuf, (CacheKey, RowIntegrity)>,
    cancel: Arc<AtomicBool>,
    #[cfg(test)]
    checks_run: Arc<std::sync::atomic::AtomicUsize>,
}

struct IntegrityJobMsg {
    generation: u64,
    master_path: PathBuf,
    results: HashMap<PathBuf, RowIntegrity>,
    cache: HashMap<PathBuf, (CacheKey, RowIntegrity)>,
    stale_read: bool,
    elapsed_ms: u128,
}

/// Background integrity check state owned by `OverviewJobs` (never on `DiffSummary`).
#[derive(Default)]
pub(crate) struct IntegrityState {
    user_master: Option<PathBuf>,
    job: Option<mpsc::Receiver<IntegrityJobMsg>>,
    cancel: Arc<AtomicBool>,
    pub(crate) rerun_requested: bool,
    last_rows_revision: u64,
    last_open_dirty: Option<bool>,
    last_folder_files_len: Option<usize>,
    /// Per-child private cache: `(CacheKey, RowIntegrity)`.
    cache: HashMap<PathBuf, (CacheKey, RowIntegrity)>,
    #[cfg(test)]
    pub(crate) checks_run: Arc<std::sync::atomic::AtomicUsize>,
}

impl IntegrityState {
    pub(crate) fn is_active(&self) -> bool {
        self.job.is_some()
    }

    pub(crate) fn reset(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        self.job = None;
        self.user_master = None;
        self.rerun_requested = false;
        self.last_rows_revision = 0;
        self.last_open_dirty = None;
        self.last_folder_files_len = None;
        self.cache.clear();
    }
}

impl Application {
    /// The active master difficulty for Mapset Overview integrity checks.
    pub fn mapset_master(&self) -> &MasterPick {
        &self.async_jobs.mapset_overview.overview.master
    }

    /// Sets (or clears, with `None`) the session-only master difficulty and requests a re-check.
    pub fn set_mapset_master(&mut self, path: Option<PathBuf>) {
        let st = &mut self.async_jobs.mapset_overview;
        st.integrity.user_master = path;
        st.integrity.cancel.store(true, Ordering::Relaxed);
        st.integrity.job = None;
        let next_master = pick_master(&st.overview.rows, st.integrity.user_master.as_deref());
        let master_changed = st.overview.master != next_master;
        st.overview.master = next_master.clone();
        let master_path = next_master.path().map(Path::to_path_buf);
        let mut any_row_changed = false;
        for row in &mut st.overview.rows {
            let next = match &master_path {
                None => RowIntegrity::NoMaster,
                Some(mp) if same_path(&row.path, mp) => RowIntegrity::Master,
                Some(_) => RowIntegrity::Pending,
            };
            if row.integrity != next {
                row.integrity = next;
                row.integrity_rev += 1;
                any_row_changed = true;
            }
        }
        st.integrity.rerun_requested = master_path.is_some();
        if master_changed || any_row_changed {
            st.overview.integrity_revision += 1;
            self.bump_view_revision();
        }
    }

    /// Monotonic revision bumped whenever the active master or any row's integrity changes.
    pub fn mapset_integrity_revision(&self) -> u64 {
        self.async_jobs.mapset_overview.overview.integrity_revision
    }

    /// Polls the background integrity worker and starts a new check when rows, master, dirty
    /// state or folder files change (while the overview is visible).
    pub(crate) fn poll_mapset_integrity(&mut self) {
        let open_dirty = self.document.as_ref().map(|_| self.is_dirty());
        let folder_files_len = self.document.as_ref().map(|d| d.files.len());
        let st = &mut self.async_jobs.mapset_overview;
        if !st.visible || st.overview.folder.as_os_str().is_empty() {
            return;
        }
        let rows_rev = st.overview.revision;
        if rows_rev != st.integrity.last_rows_revision || open_dirty != st.integrity.last_open_dirty || folder_files_len != st.integrity.last_folder_files_len {
            st.integrity.last_rows_revision = rows_rev;
            st.integrity.last_open_dirty = open_dirty;
            st.integrity.last_folder_files_len = folder_files_len;
            st.integrity.rerun_requested = true;
        }
        // Recompute master pick against the current rows.
        let picked = pick_master(&st.overview.rows, st.integrity.user_master.as_deref());
        let master_changed = st.overview.master != picked;
        if master_changed {
            st.overview.master = picked.clone();
            st.integrity.rerun_requested = true;
        }
        let Some(master_path) = picked.path().map(Path::to_path_buf) else {
            let mut changed = master_changed;
            for row in &mut st.overview.rows {
                if row.integrity != RowIntegrity::NoMaster {
                    row.integrity = RowIntegrity::NoMaster;
                    row.integrity_rev += 1;
                    changed = true;
                }
            }
            st.integrity.rerun_requested = false;
            if changed {
                st.overview.integrity_revision += 1;
                self.bump_view_revision();
            }
            return;
        };
        let should_start = st.integrity.rerun_requested && st.integrity.job.is_none();
        if should_start {
            st.integrity.rerun_requested = false;
        }
        if master_changed {
            st.overview.integrity_revision += 1;
            self.bump_view_revision();
        }
        if should_start {
            self.start_integrity_job(master_path);
        }
    }

    fn start_integrity_job(&mut self, master_path: PathBuf) {
        let open_dirty = self.is_dirty();
        let open_doc = self.document.as_ref();
        let open_path = open_doc.map(|d| d.path.clone());
        let master = match open_doc {
            Some(d) if same_path(&d.path, &master_path) => OpenMasterSource::Open {
                path: master_path.clone(),
                generation: self.document_generation,
                history_version: d.composer.history.version(),
                hits: Box::new(d.composer.hitsounds().clone()),
                file: Box::new(d.file.clone()),
                pending_names: d.pending.files().map(|f| f.name.clone()).collect(),
            },
            _ => OpenMasterSource::Disk {
                path: master_path.clone(),
                project_root: self.project_root.clone(),
                defaults: self.preferences.default_samples.clone(),
            },
        };
        let st = &mut self.async_jobs.mapset_overview;
        let children: Vec<ChildTarget> = st
            .overview
            .rows
            .iter()
            .filter(|r| !same_path(&r.path, &master_path))
            .map(|r| {
                let is_open = open_path.as_ref().is_some_and(|op| same_path(op, &r.path));
                ChildTarget { path: r.path.clone(), status: r.status.clone(), open_is_dirty: is_open && open_dirty }
            })
            .collect();
        let cancel = Arc::new(AtomicBool::new(false));
        let input = IntegrityJobInput {
            generation: st.overview.overview_generation,
            folder: st.overview.folder.clone(),
            master,
            children,
            cache: st.integrity.cache.clone(),
            cancel: cancel.clone(),
            #[cfg(test)]
            checks_run: st.integrity.checks_run.clone(),
        };
        st.integrity.cancel = cancel;
        let (send, recv) = mpsc::channel();
        st.integrity.job = Some(recv);
        std::thread::spawn(move || run_integrity_job(input, &send));
    }

    /// Drains a finished check every frame, also while the overview is hidden, so a job that
    /// ends after the screen flips never stays in flight.
    pub(super) fn receive_integrity_msgs(&mut self) {
        let msg = {
            let st = &mut self.async_jobs.mapset_overview;
            let Some(recv) = st.integrity.job.as_ref() else { return };
            match recv.try_recv() {
                Ok(msg) => {
                    st.integrity.job = None;
                    Some(msg)
                }
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    st.integrity.job = None;
                    return;
                }
            }
        };
        let Some(msg) = msg else { return };
        let st = &mut self.async_jobs.mapset_overview;
        if msg.generation != st.overview.overview_generation {
            return;
        }
        if st.overview.master.path().is_none_or(|mp| !same_path(mp, &msg.master_path)) {
            return;
        }
        st.integrity.cache = msg.cache;
        if msg.stale_read {
            st.integrity.rerun_requested = true;
        }
        let _ = msg.elapsed_ms;
        let mut any_changed = false;
        for row in &mut st.overview.rows {
            let next = if same_path(&row.path, &msg.master_path) {
                RowIntegrity::Master
            } else if let Some(res) = msg.results.get(&row.path) {
                res.clone()
            } else {
                continue;
            };
            if row.integrity != next {
                row.integrity = next;
                row.integrity_rev += 1;
                any_changed = true;
            }
        }
        if any_changed {
            st.overview.integrity_revision += 1;
            self.bump_view_revision();
        }
    }
}

fn file_stamp(path: &Path) -> Option<(u64, SystemTime)> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.len(), meta.modified().ok()?))
}

/// Stable FNV-1a hash of the sorted, lower-cased folder listing so any added or removed audio
/// sample file invalidates cached integrity reports (M4).
pub(crate) fn listing_hash(files: &[String]) -> u64 {
    let mut sorted: Vec<String> = files.iter().map(|s| s.replace('\\', "/").to_ascii_lowercase()).collect();
    sorted.sort();
    sorted.dedup();
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for name in sorted {
        for b in name.as_bytes() {
            hash ^= u64::from(*b);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        hash ^= 0xff;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

fn unsupported_mode_reason(mode: i32) -> String {
    let name = match mode {
        1 => "osu!taiko",
        2 => "osu!catch",
        3 => "osu!mania",
        _ => "This mode",
    };
    format!("{name} difficulty: not checked")
}

type MasterLoaded = Result<(Hitsounds, OsuFile, Vec<String>), String>;

/// Read-only closed master loader (M3): reads `.osu` + optional project hits/gains/slots/unwritten
/// without touching `Presence`, pending claims or disk files.
fn load_closed_master(path: &Path, project_root: Option<&Path>, defaults: &Path) -> MasterLoaded {
    let mut document = Document::read_matching(path, None)?;
    let mut extra_files = Vec::new();
    if let Some(root) = project_root {
        let project = project::Project::load(root, None, &document.path).map_err(|_| "Open the master to compare: it keeps hits in its project".to_string())?;
        if let Some(kept) = project.settings.pending_samples.as_ref() {
            let names: Vec<String> = kept.iter().map(|p| p.name.clone()).collect();
            extra_files.extend(names.iter().cloned());
            document.composer.history.update_external(|hits| hits.add_folder_samples(&names));
        }
        if let Some(gain_rec) = project.settings.gain_recovery.as_ref() {
            gain_recovery::restore(&mut document, gain_rec, defaults).map_err(|_| "Open the master to compare: it keeps hits in its project".to_string())?;
        }
        if let Some(saved) = project.settings.unanchored.as_deref() {
            restore_project_hits(&mut document.composer, saved).map_err(|_| "Open the master to compare: it keeps hits in its project".to_string())?;
        }
        if let Some(slots) = project.settings.lane_slots.as_ref() {
            document.composer.history.update_external(|hits| {
                for (source, slot) in slots {
                    if let (Some(source), Some(slot)) = (project::lane_identity(source), project::lane_identity(slot)) {
                        hits.bind_lane_slot(source, slot);
                    }
                }
            });
        }
        if let Some(record) = project.settings.unwritten.as_ref() {
            unwritten::restore(&mut document, record).map_err(|_| "Open the master to compare: it keeps hits in its project".to_string())?;
        }
    }
    let mut folder_files = document.files;
    folder_files.extend(extra_files);
    Ok((document.composer.hitsounds().clone(), document.file, folder_files))
}

#[allow(clippy::disallowed_methods)]
fn run_integrity_job(input: IntegrityJobInput, send: &mpsc::Sender<IntegrityJobMsg>) {
    let started = Instant::now();
    let cancelled = || input.cancel.load(Ordering::Relaxed);
    if cancelled() {
        return;
    }
    let mut folder_files = list_folder(&input.folder).unwrap_or_default();
    let (master_path, master_key, master_loaded): (PathBuf, MasterKey, MasterLoaded) = match input.master {
        OpenMasterSource::Open { path, generation, history_version, hits, file, pending_names } => {
            folder_files.extend(pending_names);
            (path.clone(), MasterKey::Open { path, generation, history_version }, Ok((*hits, *file, folder_files.clone())))
        }
        OpenMasterSource::Disk { path, project_root, defaults } => {
            let stamp = file_stamp(&path);
            let loaded = load_closed_master(&path, project_root.as_deref(), &defaults);
            if let Ok((_, _, ref files)) = loaded {
                folder_files = files.clone();
            }
            (path.clone(), MasterKey::Disk { path, stamp }, loaded)
        }
    };
    let list_hash = listing_hash(&folder_files);
    let mut next_cache = input.cache;
    let mut results = HashMap::with_capacity(input.children.len());
    let mut stale_read = false;
    let options = import_options();

    for child in input.children {
        if cancelled() {
            return;
        }
        if let RowStatus::UnsupportedMode { mode } = &child.status {
            results.insert(child.path, RowIntegrity::NotChecked(unsupported_mode_reason(*mode)));
            continue;
        }
        if let RowStatus::Unreadable { msg } = &child.status {
            results.insert(child.path, RowIntegrity::NotChecked(msg.clone()));
            continue;
        }
        if child.open_is_dirty {
            results.insert(child.path, RowIntegrity::NotChecked("Save to compare with the master".into()));
            continue;
        }
        let Ok((master_hits, master_file, master_folder_files)) = &master_loaded else {
            let reason = master_loaded.as_ref().err().cloned().unwrap_or_else(|| "Master could not be read".into());
            results.insert(child.path, RowIntegrity::NotChecked(reason));
            continue;
        };
        // Take the stamp BEFORE reading so a concurrent write is never cached as current (m13).
        let stamp_before = file_stamp(&child.path);
        let key = CacheKey { master: master_key.clone(), child_stamp: stamp_before, listing_hash: list_hash };
        if let Some((cached_key, cached_val)) = next_cache.get(&child.path)
            && *cached_key == key
            && stamp_before.is_some()
        {
            results.insert(child.path, cached_val.clone());
            continue;
        }
        let bytes = match std::fs::read(&child.path) {
            Ok(b) => b,
            Err(e) => {
                results.insert(child.path, RowIntegrity::NotChecked(format!("Could not read difficulty: {e}")));
                continue;
            }
        };
        let stamp_after = file_stamp(&child.path);
        let concurrent_write = stamp_before.is_none() || stamp_after != stamp_before;
        let child_file = OsuFile::read(bytes).file;
        if child_file.format_version().is_none() {
            results.insert(child.path, RowIntegrity::NotChecked("This is not an osu! difficulty".into()));
            continue;
        }
        #[cfg(test)]
        input.checks_run.fetch_add(1, Ordering::SeqCst);
        let outcome = check(master_hits, master_file, &child_file, master_folder_files, &options, &cancelled);
        let integrity = match outcome {
            IntegrityOutcome::Report(report) => RowIntegrity::Report(Arc::new(report)),
            IntegrityOutcome::NotChecked(why) | IntegrityOutcome::Refused(why) => RowIntegrity::NotChecked(why),
            IntegrityOutcome::UnsupportedMode { mode } => RowIntegrity::NotChecked(unsupported_mode_reason(mode)),
            IntegrityOutcome::Cancelled => return,
        };
        if concurrent_write {
            stale_read = true;
        } else {
            next_cache.insert(child.path.clone(), (key, integrity.clone()));
        }
        results.insert(child.path, integrity);
    }

    if cancelled() {
        return;
    }
    let _ = send.send(IntegrityJobMsg {
        generation: input.generation,
        master_path,
        results,
        cache: next_cache,
        stale_read,
        elapsed_ms: started.elapsed().as_millis(),
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::OpenSource;
    use crate::mapset_overview::{OverviewHit, RowSource, is_hs_row};
    use dawsu_test_support::Scratch;
    use std::sync::atomic::Ordering::SeqCst;
    use std::time::Duration;

    fn make_row(version: &str, status: RowStatus, hits: usize) -> DiffSummary {
        DiffSummary {
            path: PathBuf::from(format!("set/{version}.osu")),
            version: version.into(),
            creator: "m".into(),
            mode: 0,
            status,
            is_hs: is_hs_row(version, hits),
            hits: (0..hits).map(|i| OverviewHit(i as f64 * 500.0, 70, 1)).collect(),
            stamp: None,
            revision: 1,
            source: RowSource::Disk,
            stale: false,
            integrity: RowIntegrity::Pending,
            integrity_rev: 0,
        }
    }

    fn write_osu(folder: &Path, version: &str, mode: u8, objects: &str) -> PathBuf {
        let path = folder.join(format!("Artist - Song (m) [{version}].osu"));
        let text = format!(
            "osu file format v14\r\n\r\n[General]\r\nMode:{mode}\r\nSampleSet:Normal\r\n\r\n[Metadata]\r\nVersion:{version}\r\nCreator:m\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[Events]\r\n\r\n[TimingPoints]\r\n0,500,4,1,0,100,1,0\r\n\r\n[HitObjects]\r\n{objects}\r\n"
        );
        std::fs::write(&path, text).unwrap();
        path
    }

    fn poll_until(app: &mut Application, what: &str, mut done: impl FnMut(&mut Application) -> bool) {
        for _ in 0..5000 {
            app.poll();
            if done(app) {
                return;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        panic!("timed out waiting for {what}");
    }

    fn settle_all(app: &mut Application) {
        poll_until(app, "overview + integrity to settle", |a| {
            let st = &a.async_jobs.mapset_overview;
            st.job.is_none()
                && !st.rerun_requested
                && !st.integrity.is_active()
                && !st.integrity.rerun_requested
                && st.seen_open == a.document.as_ref().map(|d| d.path.clone())
        });
    }

    fn open_map(app: &mut Application, path: &Path) {
        app.open_now(OpenSource::Map(path.to_path_buf()));
        poll_until(app, "open", |a| !a.busy);
    }

    fn row_by_version(app: &Application, version: &str) -> DiffSummary {
        app.mapset_overview().rows.iter().find(|r| r.version == version).cloned().unwrap_or_else(|| panic!("no row {version}"))
    }

    #[test]
    fn hitsounds_diff_is_auto_master() {
        let rows = vec![make_row("Hitsounds", RowStatus::Ready, 4), make_row("Hard", RowStatus::Ready, 10)];
        assert_eq!(pick_master(&rows, None), MasterPick::Auto(PathBuf::from("set/Hitsounds.osu")));
    }

    #[test]
    fn two_hs_diffs_make_master_ambiguous_and_show_no_findings() {
        let rows = vec![make_row("Hitsounds", RowStatus::Ready, 4), make_row("Hitsounds 2", RowStatus::Ready, 4), make_row("Hard", RowStatus::Ready, 10)];
        assert!(matches!(pick_master(&rows, None), MasterPick::Ambiguous(ref p) if p.len() == 2));
    }

    #[test]
    fn no_hs_diff_means_no_master_until_picked() {
        let rows = vec![make_row("Hard", RowStatus::Ready, 10), make_row("Easy", RowStatus::Ready, 5)];
        assert_eq!(pick_master(&rows, None), MasterPick::None);
        assert_eq!(pick_master(&rows, Some(Path::new("set/Hard.osu"))), MasterPick::User(PathBuf::from("set/Hard.osu")));
    }

    #[test]
    fn object_less_hs_diff_is_not_auto_master() {
        let rows = vec![make_row("Hitsounds", RowStatus::Ready, 0), make_row("Hard", RowStatus::Ready, 10)];
        assert_eq!(pick_master(&rows, None), MasterPick::None);
    }

    #[test]
    fn every_child_gets_a_report_after_poll_and_hidden_runs_nothing() {
        let scratch = Scratch::new("ov-int-basic");
        let set = scratch.path("set");
        std::fs::create_dir_all(&set).unwrap();
        let master = write_osu(&set, "Hitsounds", 0, "256,192,1000,1,8,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:");
        let _clean = write_osu(&set, "Clean", 0, "256,192,1000,1,8,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:");
        let _missing = write_osu(&set, "MissingClap", 0, "256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:");
        let _extra = write_osu(&set, "ExtraWhistle", 0, "256,192,1000,1,8,0:0:0:0:\r\n256,192,2000,1,2,0:0:0:0:");
        let _taiko = write_osu(&set, "Taiko", 1, "256,192,1000,1,0,0:0:0:0:");

        let mut app = Application::headless_with_projects(scratch.path("data"));
        open_map(&mut app, &master);
        // While overview is hidden, no integrity checks run.
        app.request_mapset_overview(false, None);
        for _ in 0..20 {
            app.poll();
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(app.async_jobs.mapset_overview.integrity.checks_run.load(SeqCst), 0);

        // Show overview -> worker runs and populates every child row.
        app.request_mapset_overview(true, None);
        settle_all(&mut app);

        assert!(matches!(app.mapset_master(), MasterPick::Auto(p) if same_path(p, &master)));
        assert_eq!(row_by_version(&app, "Hitsounds").integrity, RowIntegrity::Master);
        match row_by_version(&app, "Clean").integrity {
            RowIntegrity::Report(r) => assert!(r.is_clean(), "{r:?}"),
            other => panic!("Clean expected Report, got {other:?}"),
        }
        match row_by_version(&app, "MissingClap").integrity {
            RowIntegrity::Report(r) => {
                assert_eq!((r.missing, r.extra), (1, 0), "{r:?}");
                assert!(r.import_would_change());
            }
            other => panic!("MissingClap expected Report, got {other:?}"),
        }
        match row_by_version(&app, "ExtraWhistle").integrity {
            RowIntegrity::Report(r) => assert_eq!((r.missing, r.extra), (0, 1), "{r:?}"),
            other => panic!("ExtraWhistle expected Report, got {other:?}"),
        }
        assert!(matches!(row_by_version(&app, "Taiko").integrity, RowIntegrity::NotChecked(_)));
    }

    /// Every file under `root` with its size and modified time.
    fn tree(root: &Path) -> Vec<(PathBuf, u64, SystemTime)> {
        let mut out = Vec::new();
        for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
            let path = entry.path();
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                out.extend(tree(&path));
            } else if let Ok(meta) = std::fs::metadata(&path) {
                out.push((path, meta.len(), meta.modified().unwrap()));
            }
        }
        out.sort();
        out
    }

    #[test]
    fn checking_against_a_closed_master_writes_nothing() {
        let scratch = Scratch::new("ov-int-readonly");
        let set = scratch.path("set");
        std::fs::create_dir_all(&set).unwrap();
        write_osu(&set, "Hitsounds", 0, "256,192,1000,1,8,0:0:0:0:\r\n256,192,2000,1,2,0:0:0:0:");
        let child = write_osu(&set, "Hard", 0, "256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:");
        let mut app = Application::headless_with_projects(scratch.path("data"));
        open_map(&mut app, &child);
        // The open's own background work (the original-file snapshots) lands first. Its
        // `snapshot-meta.json` is written last (as in `curve_edit_never_writes_an_osu_file`).
        let data = scratch.path("data");
        poll_until(&mut app, "the original-file snapshot", |_| {
            std::fs::read_dir(data.join("original-snapshots")).is_ok_and(|dirs| dirs.flatten().any(|d| d.path().join("snapshot-meta.json").is_file()))
        });
        let (set_before, data_before) = (tree(&set), tree(&data));
        app.request_mapset_overview(true, None);
        settle_all(&mut app);
        assert!(matches!(row_by_version(&app, "Hard").integrity, RowIntegrity::Report(ref r) if r.missing == 2), "the closed master was read");
        assert_eq!(tree(&set), set_before, "the mapset folder is untouched");
        assert_eq!(tree(&data), data_before, "no project or pending file is written");
    }

    #[test]
    fn hiding_the_overview_mid_check_still_drains_the_job() {
        let scratch = Scratch::new("ov-int-hide");
        let set = scratch.path("set");
        std::fs::create_dir_all(&set).unwrap();
        let master = write_osu(&set, "Hitsounds", 0, "256,192,1000,1,8,0:0:0:0:");
        write_osu(&set, "Hard", 0, "256,192,1000,1,0,0:0:0:0:");
        let mut app = Application::headless_with_projects(scratch.path("data"));
        open_map(&mut app, &master);
        app.request_mapset_overview(true, None);
        poll_until(&mut app, "integrity job to start", |a| a.async_jobs.mapset_overview.integrity.is_active());
        // The screen flips to the editor while the check runs: nothing may stay in flight.
        for _ in 0..5000 {
            app.request_mapset_overview(false, None);
            if !app.mapset_overview_in_flight() {
                return;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        panic!("integrity job never drained while the overview was hidden");
    }

    #[test]
    fn dirty_open_child_is_not_checked_and_child_rewrite_rechecks_only_that_child() {
        let scratch = Scratch::new("ov-int-cache");
        let set = scratch.path("set");
        std::fs::create_dir_all(&set).unwrap();
        let _master = write_osu(&set, "Hitsounds", 0, "256,192,1000,1,8,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:");
        let child_a = write_osu(&set, "ChildA", 0, "256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:");
        let child_b = write_osu(&set, "ChildB", 0, "256,192,1000,1,8,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:");

        let mut app = Application::headless_with_projects(scratch.path("data"));
        open_map(&mut app, &child_a);
        app.request_mapset_overview(true, None);
        settle_all(&mut app);
        // Clean open child is checked from disk (M5a).
        assert!(matches!(row_by_version(&app, "ChildA").integrity, RowIntegrity::Report(ref r) if r.missing == 1));
        let checks_after_first = app.async_jobs.mapset_overview.integrity.checks_run.load(SeqCst);
        assert_eq!(checks_after_first, 2);

        // Rewrite only ChildB on disk (sleep >=30 ms for NTFS mtime) -> only ChildB is re-checked.
        std::thread::sleep(Duration::from_millis(40));
        write_osu(&set, "ChildB", 0, "256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:");
        app.async_jobs.mapset_overview.rerun_requested = true;
        settle_all(&mut app);
        assert_eq!(app.async_jobs.mapset_overview.integrity.checks_run.load(SeqCst), checks_after_first + 1);
        assert!(matches!(row_by_version(&app, "ChildB").integrity, RowIntegrity::Report(ref r) if r.missing == 1));

        // Dirty open child becomes NotChecked("Save to compare with the master").
        let lanes = app.document().unwrap().composer.lanes.len();
        assert!((0..lanes).any(|row| app.toggle_step_hit(row, 1000.0)));
        assert!(app.is_dirty());
        settle_all(&mut app);
        assert_eq!(row_by_version(&app, "ChildA").integrity, RowIntegrity::NotChecked("Save to compare with the master".into()));
        let _ = child_b;
    }

    #[test]
    fn every_unsaved_master_edit_rechecks_the_children() {
        let scratch = Scratch::new("ov-int-master-edit");
        let set = scratch.path("set");
        std::fs::create_dir_all(&set).unwrap();
        let master = write_osu(&set, "Hitsounds", 0, "256,192,1000,1,8,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:");
        write_osu(&set, "Hard", 0, "256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:");
        let mut app = Application::headless_with_projects(scratch.path("data"));
        open_map(&mut app, &master);
        app.request_mapset_overview(true, None);
        settle_all(&mut app);
        let base = app.async_jobs.mapset_overview.integrity.checks_run.load(SeqCst);
        // The first edit makes the map dirty; the second changes only its history version.
        for (n, ms) in [(1, 1500.0), (2, 2500.0)] {
            let lanes = app.document().unwrap().composer.lanes.len();
            assert!((0..lanes).any(|row| app.toggle_step_hit(row, ms)));
            poll_until(&mut app, "the child re-checked against the edited master", |a| {
                a.async_jobs.mapset_overview.integrity.checks_run.load(SeqCst) >= base + n
            });
        }
        assert!(app.is_dirty(), "the master was never saved");
    }

    #[test]
    fn import_master_then_refresh_reports_clean_and_never_changes_objects() {
        let scratch = Scratch::new("ov-int-import");
        let set = scratch.path("set");
        let backups = scratch.path("backups");
        std::fs::create_dir_all(&set).unwrap();
        let master = write_osu(&set, "Hitsounds", 0, "256,192,1000,1,8,0:0:0:0:\r\n256,192,2000,1,2,0:0:0:0:");
        let child = write_osu(&set, "Hard", 0, "256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:");
        let master_before = std::fs::read(&master).unwrap();
        let child_objs_before = OsuFile::read(std::fs::read(&child).unwrap()).file.hit_objects().len();

        let mut app = Application::headless_with_projects(scratch.path("data"));
        open_map(&mut app, &master);
        app.request_mapset_overview(true, None);
        settle_all(&mut app);
        assert!(matches!(row_by_version(&app, "Hard").integrity, RowIntegrity::Report(ref r) if r.missing == 2 && r.import_would_change()));

        app.copy_hitsounds(vec![child.clone()], import_options());
        poll_until(&mut app, "copy review", |a| a.output_review().is_some() && !a.busy);
        app.apply_output_in(backups.clone());
        poll_until(&mut app, "apply output", |a| !a.busy);
        settle_all(&mut app);

        match row_by_version(&app, "Hard").integrity {
            RowIntegrity::Report(r) => assert!(r.is_clean(), "expected clean after Import, got {r:?}"),
            other => panic!("expected Report, got {other:?}"),
        }
        assert_eq!(std::fs::read(&master).unwrap(), master_before, "master must be byte-identical");
        let child_objs_after = OsuFile::read(std::fs::read(&child).unwrap()).file.hit_objects().len();
        assert_eq!(child_objs_after, child_objs_before, "Import must never add or remove hit objects");
        assert!(backups.exists(), "backup folder must be created");
    }
}

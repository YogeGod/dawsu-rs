//! Cross-difficulty integrity in the Mapset Overview (P3-03 S3): which difficulty is the master,
//! and how each other difficulty's hitsounds compare with it, as a dry run of Import
//! (`dawsu_hitsounding::integrity::check` with `import_options()`). Read-only: nothing here writes a
//! file or places a hit (osu! Ranking Criteria).
//!
//! - **Master pick** (`pick_master`, OD1): the user's pick while its path is still a row; else the
//!   one row that is a hitsound difficulty (`is_hs`) with at least one hit; two or more such rows
//!   are Ambiguous and none is None. Both show no findings until the user picks. The pick lasts
//!   for the session and is cleared when another folder opens.
//! - **What the master is compared as.** An open master is the open document: its in-memory hits,
//!   its file and the folder listing `Source::from_document` gives (pending samples included), as
//!   Import's Copy uses them. A closed master is its saved file and the folder on disk, read by the
//!   worker (owner, 2026-12-23; before that only an open master was compared, Q3 b). What dawsu!
//!   keeps outside the `.osu` (loose hits, restored volumes) is not in the saved file, so the two
//!   can differ; the screen says which one it is. Import stays with an open master.
//! - **Children are read from disk**, as Copy reads its targets, the open one too. A dirty open
//!   child is `NotChecked(SAVE_FIRST)`, worked out when it is read, with no job (M6).
//! - **When it runs:** as a step of the overview worker job, after its rows are sent and before
//!   the star lookup (M3); never on the UI thread (`run_step` asserts it). The worker picks the
//!   master from the rows it just read. A change of the open master's key (document generation,
//!   history version after the open-row debounce, folder listing) cancels the running job and asks
//!   for a rerun; another closed master asks for a rerun.
//! - **Cache:** per child, keyed on `(master_key, child_stamp)`, where the master key holds the
//!   listing hash and, for a closed master, its file's stamp. It travels in the job input and comes back with the results (m8), so a job of
//!   another folder never writes into it. Only children whose key changed are checked again.
//! - **Sample files:** a file `sample_watch` finds added asks for a rerun (M5) and joins the
//!   listing, so every child is checked again. A removed file stays in the open document's listing
//!   (as Copy sees it) until the map is read again (open, reload or Save); the key changes then
//!   and the next refresh checks every child again.
//! - Results live in a side map, not on `DiffSummary`, so rebuilding the open row keeps them (M4).
//!   Each entry has its own `integrity_rev`, raised only when that row's result changes.

use super::{DiffSummary, RowStatus};
use crate::Application;
use crate::sample_watch::file_stamp;
use dawsu_hitsounding::integrity::{IntegrityOutcome, IntegrityReport, check, import_options};
use dawsu_hitsounding::{Decompiled, Hitsounds, decompile};
use dawsu_osu_format::{OsuFile, list_folder};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::ThreadId;
use std::time::{Instant, SystemTime};

/// Why the open child is not compared while it has unsaved edits: Import copies onto the saved file.
pub const SAVE_FIRST: &str = "Save to compare with the main difficulty";
const UNSUPPORTED: &str = "Only osu!standard difficulties are compared";

/// Which difficulty is the master.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MasterPick {
    /// The one hitsound difficulty with hits.
    Auto(PathBuf),
    /// The user's pick (session only).
    User(PathBuf),
    /// Several hitsound difficulties with hits (sorted): the user picks one.
    Ambiguous(Vec<PathBuf>),
    None,
}

impl MasterPick {
    pub fn path(&self) -> Option<&Path> {
        match self {
            Self::Auto(path) | Self::User(path) => Some(path),
            Self::Ambiguous(_) | Self::None => None,
        }
    }
}

/// One row's integrity state.
#[derive(Clone, Debug, PartialEq)]
pub enum RowIntegrity {
    Master,
    /// This row's check has not arrived yet.
    Pending,
    /// No master (none or several candidates): nothing is compared until the user picks.
    NoMaster,
    NotChecked(String),
    Report(Arc<IntegrityReport>),
}

impl RowIntegrity {
    pub fn report(&self) -> Option<&IntegrityReport> {
        match self {
            Self::Report(report) => Some(report),
            _ => None,
        }
    }
}

/// How long the last integrity step took, for one mapset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IntegrityTiming {
    pub ms: u64,
    /// Children checked.
    pub checked: usize,
    /// Children whose cached result was still current.
    pub reused: usize,
}

/// The master pick for `rows` (see the module doc).
pub fn pick_master(rows: &[DiffSummary], user: Option<&Path>) -> MasterPick {
    pick_from(rows.iter().map(|r| (r.path.as_path(), is_candidate(r))), user)
}

fn is_candidate(row: &DiffSummary) -> bool {
    row.status == RowStatus::Ready && row.is_hs && !row.hits.is_empty()
}

fn pick_from<'a>(rows: impl Iterator<Item = (&'a Path, bool)>, user: Option<&Path>) -> MasterPick {
    let mut auto = Vec::new();
    let mut user_is_row = false;
    for (path, candidate) in rows {
        user_is_row |= Some(path) == user;
        if candidate {
            auto.push(path.to_path_buf());
        }
    }
    if let Some(user) = user.filter(|_| user_is_row) {
        return MasterPick::User(user.to_path_buf());
    }
    auto.sort();
    auto.dedup();
    match auto.len() {
        0 => MasterPick::None,
        1 => MasterPick::Auto(auto.remove(0)),
        _ => MasterPick::Ambiguous(auto),
    }
}

/// The open master's folder listing: the list `Source::from_document` gives (pending samples
/// included; `open_master_pending_sample_is_in_listing` pins the two together).
pub(crate) fn master_listing(d: &crate::Document) -> Vec<String> {
    let mut files = d.files.clone();
    files.extend(d.pending.files().map(|file| file.name.clone()));
    files.sort();
    files.dedup();
    files
}

fn listing_hash(files: &[String]) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    files.hash(&mut hasher);
    hasher.finish()
}

/// What a check was made against: the master as it was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct MasterKey {
    path: PathBuf,
    state: MasterState,
    listing_hash: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum MasterState {
    /// The open document, unsaved edits included.
    Open { document_generation: u64, history_version: u64 },
    /// The saved file, with this stamp.
    Saved(Stamp),
}

type Stamp = Option<(u64, SystemTime)>;

/// The master a job compares with.
struct Master {
    key: MasterKey,
    hits: Hitsounds,
    file: OsuFile,
    folder_files: Vec<String>,
}

#[derive(Clone)]
pub(super) struct CacheEntry {
    key: MasterKey,
    stamp: Stamp,
    integrity: RowIntegrity,
}

type Cache = HashMap<PathBuf, CacheEntry>;

/// What last asked for a check: the pick, and the open master's debounced key.
type Trigger = (Option<PathBuf>, Option<(u64, u64, u64)>);

/// The integrity part of the overview's state (`OverviewJobs::integrity`).
#[derive(Default)]
pub(crate) struct IntegrityState {
    user_pick: Option<PathBuf>,
    /// Per child path: its result and its `integrity_rev`.
    results: HashMap<PathBuf, (RowIntegrity, u64)>,
    /// The master the stored results were made against.
    results_key: Option<MasterKey>,
    next_rev: u64,
    cache: Cache,
    seen: Trigger,
    timing: Option<IntegrityTiming>,
    /// Test log: every child path a job checked (cache misses).
    #[cfg(test)]
    pub(crate) checked: Arc<std::sync::Mutex<Vec<PathBuf>>>,
    /// Test hook: runs between a child's stamp and its read.
    #[cfg(test)]
    pub(crate) before_read: BeforeRead,
}

#[cfg(test)]
pub(crate) type BeforeRead = Arc<std::sync::Mutex<Option<Box<dyn FnMut(&Path) + Send>>>>;

impl IntegrityState {
    /// Another folder opened (or the map closed): the pick and every result go. `next_rev` stays,
    /// so a path's `integrity_rev` never repeats (native caches marker lists on it).
    pub(super) fn reset(&mut self) {
        *self = Self {
            next_rev: self.next_rev,
            #[cfg(test)]
            checked: self.checked.clone(),
            #[cfg(test)]
            before_read: self.before_read.clone(),
            ..Self::default()
        };
    }
}

/// The worker's input.
pub(super) struct StepInput {
    /// The open difficulty, which the job's rows leave out.
    open: PathBuf,
    open_is_candidate: bool,
    /// The open document as `Source::from_document` gives it, while it is the master.
    open_master: Option<Master>,
    user_pick: Option<PathBuf>,
    cache: Cache,
    ui_thread: ThreadId,
    #[cfg(test)]
    checked: Arc<std::sync::Mutex<Vec<PathBuf>>>,
    #[cfg(test)]
    before_read: BeforeRead,
}

pub(super) struct StepOutput {
    generation: u64,
    key: MasterKey,
    results: Vec<(PathBuf, RowIntegrity)>,
    cache: Cache,
    timing: IntegrityTiming,
    /// A child changed on disk while it was read: its result is not cached and a rerun follows.
    stale_read: bool,
}

/// A row the job read, as the integrity step needs it.
pub(super) struct Child {
    path: PathBuf,
    status: RowStatus,
    candidate: bool,
}

pub(super) fn children(rows: &[(DiffSummary, bool)]) -> Vec<Child> {
    rows.iter().map(|(r, _)| Child { path: r.path.clone(), status: r.status.clone(), candidate: is_candidate(r) }).collect()
}

/// A closed master from its saved file and the folder on disk. `Err`: why it cannot be compared
/// with; `Ok(None)` when cancelled. The saved file plays the files on disk, never pending ones.
#[allow(clippy::disallowed_methods)]
fn saved_master(path: &Path, cancelled: &dyn Fn() -> bool) -> Result<Option<Master>, String> {
    // The stamp is taken before the read: a later write gives a new stamp.
    let stamp = file_stamp(path);
    let bytes = std::fs::read(path).map_err(|e| format!("Could not read the main difficulty: {e}"))?;
    let file = OsuFile::read(bytes).file;
    if file.format_version().is_none() {
        return Err("The main difficulty is not an osu! difficulty".into());
    }
    let folder_files = path.parent().map(|folder| list_folder(folder).unwrap_or_default()).unwrap_or_default();
    let hits = match decompile(&file, &folder_files, cancelled, &mut |_, _| {}) {
        Decompiled::Done(hits) => hits,
        Decompiled::UnsupportedMode { .. } => return Err(UNSUPPORTED.into()),
        Decompiled::Cancelled => return Ok(None),
    };
    let key = MasterKey { path: path.to_path_buf(), state: MasterState::Saved(stamp), listing_hash: listing_hash(&folder_files) };
    Ok(Some(Master { key, hits, file, folder_files }))
}

/// The worker step: checks every child against the master the fresh rows give. `None` when
/// cancelled, without a master, or when the open document became the master since the job started
/// (a rerun follows).
pub(super) fn run_step(input: &StepInput, mut children: Vec<Child>, generation: u64, cancel: &AtomicBool) -> Option<StepOutput> {
    debug_assert_ne!(std::thread::current().id(), input.ui_thread, "integrity checks never run on the UI thread");
    let started = Instant::now();
    let rows = children.iter().map(|c| (c.path.as_path(), c.candidate)).chain(std::iter::once((input.open.as_path(), input.open_is_candidate)));
    let pick = pick_from(rows, input.user_pick.as_deref());
    let path = pick.path()?;
    let saved;
    let master = if path == input.open {
        Ok(input.open_master.as_ref()?)
    } else {
        saved = saved_master(path, &|| cancel.load(Ordering::Relaxed));
        match &saved {
            Ok(None) => return None,
            Ok(Some(master)) => Ok(master),
            Err(why) => Err(why.clone()),
        }
    };
    children.retain(|c| c.path != path);
    if path != input.open {
        children.push(Child { path: input.open.clone(), status: RowStatus::Ready, candidate: input.open_is_candidate });
    }
    let master = match master {
        Ok(master) => master,
        Err(why) => {
            let key = MasterKey { path: path.to_path_buf(), state: MasterState::Saved(file_stamp(path)), listing_hash: 0 };
            let results = children.into_iter().map(|c| (c.path, RowIntegrity::NotChecked(why.clone()))).collect();
            return Some(StepOutput { generation, key, results, cache: Cache::new(), timing: IntegrityTiming::default(), stale_read: false });
        }
    };
    let cancelled = || cancel.load(Ordering::Relaxed);
    let mut cache = Cache::new();
    let mut results = Vec::with_capacity(children.len());
    let mut timing = IntegrityTiming::default();
    let mut stale_read = false;
    for child in children {
        if cancelled() {
            return None;
        }
        let integrity = match &child.status {
            RowStatus::UnsupportedMode { .. } => RowIntegrity::NotChecked(UNSUPPORTED.into()),
            RowStatus::Unreadable { msg } => RowIntegrity::NotChecked(msg.clone()),
            RowStatus::Ready => {
                // The stamp is taken before the read: a later write gives a new stamp.
                let stamp = file_stamp(&child.path);
                let current = input.cache.get(&child.path).filter(|e| stamp.is_some() && e.stamp == stamp && e.key == master.key);
                let (integrity, cacheable) = match current {
                    Some(entry) => {
                        timing.reused += 1;
                        (entry.integrity.clone(), true)
                    }
                    None => {
                        timing.checked += 1;
                        #[cfg(test)]
                        input.checked.lock().unwrap().push(child.path.clone());
                        #[cfg(test)]
                        if let Some(hook) = input.before_read.lock().unwrap().as_mut() {
                            hook(&child.path);
                        }
                        let integrity = check_child(master, &child.path, &cancelled)?;
                        // A write during the read gives a new stamp: the result may mix both versions.
                        (integrity, file_stamp(&child.path) == stamp)
                    }
                };
                if cacheable {
                    cache.insert(child.path.clone(), CacheEntry { key: master.key.clone(), stamp, integrity: integrity.clone() });
                } else {
                    stale_read = true;
                }
                integrity
            }
        };
        results.push((child.path, integrity));
    }
    // A closed master that was written meanwhile: check again with the new file.
    if let MasterState::Saved(stamp) = &master.key.state {
        stale_read |= file_stamp(&master.key.path) != *stamp;
    }
    timing.ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    Some(StepOutput { generation, key: master.key.clone(), results, cache, timing, stale_read })
}

/// One child read from disk and checked. `None` when cancelled.
fn check_child(master: &Master, path: &Path, cancelled: &dyn Fn() -> bool) -> Option<RowIntegrity> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) => return Some(RowIntegrity::NotChecked(format!("Could not read this difficulty: {e}"))),
    };
    let file = OsuFile::read(bytes).file;
    if file.format_version().is_none() {
        return Some(RowIntegrity::NotChecked("This is not an osu! difficulty".into()));
    }
    Some(match check(&master.hits, &master.file, &file, &master.folder_files, &import_options(), cancelled) {
        IntegrityOutcome::Report(report) => RowIntegrity::Report(Arc::new(report)),
        IntegrityOutcome::NotChecked(why) | IntegrityOutcome::Refused(why) => RowIntegrity::NotChecked(why),
        IntegrityOutcome::UnsupportedMode { .. } => RowIntegrity::NotChecked(UNSUPPORTED.into()),
        IntegrityOutcome::Cancelled => return None,
    })
}

impl Application {
    /// The master pick for the overview's rows.
    pub fn mapset_master(&self) -> MasterPick {
        let st = &self.jobs.async_jobs.mapset_overview;
        pick_master(&st.overview.rows, st.integrity.user_pick.as_deref())
    }

    /// Picks the master (`None`: back to the automatic pick). Session only; the next poll checks
    /// again.
    pub fn set_mapset_master(&mut self, path: Option<PathBuf>) {
        self.jobs.async_jobs.mapset_overview.integrity.user_pick = path;
        self.bump_view_revision();
    }

    /// The master is the open document. Otherwise the rows are compared with its saved file.
    pub fn mapset_master_is_open(&self) -> bool {
        self.mapset_master().path().is_some_and(|m| self.doc_session.document.as_ref().is_some_and(|d| d.path == m))
    }

    /// One row's integrity state (see the module doc for the order of the rules).
    pub fn mapset_row_integrity(&self, path: &Path) -> RowIntegrity {
        let pick = self.mapset_master();
        let Some(master) = pick.path() else { return RowIntegrity::NoMaster };
        if path == master {
            return RowIntegrity::Master;
        }
        let open = self.doc_session.document.as_ref();
        if open.is_some_and(|d| d.path == path && d.composer.dirty()) {
            return RowIntegrity::NotChecked(SAVE_FIRST.into());
        }
        self.jobs.async_jobs.mapset_overview.integrity.results.get(path).map_or(RowIntegrity::Pending, |(integrity, _)| integrity.clone())
    }

    /// The difficulties "Import master hitsounds…" ticks, in row order: the flagged children
    /// (a count badge, `discrepancies() > 0`) that Import can change. A blocked child (OD7), a
    /// child whose only differences are its own sounds (OD4 A keeps them) or volumes (badge ✓) is
    /// left out. Empty while the master is closed: Copy's source is the open document.
    pub fn mapset_import_targets(&self) -> Vec<PathBuf> {
        if !self.mapset_master_is_open() {
            return Vec::new();
        }
        let flagged = |r: &IntegrityReport| r.discrepancies() > 0 && r.import_would_change();
        let rows = &self.jobs.async_jobs.mapset_overview.overview.rows;
        rows.iter().filter(|r| self.mapset_row_integrity(&r.path).report().is_some_and(flagged)).map(|r| r.path.clone()).collect()
    }

    /// Rises when this row's stored result changes (`Report`, or a `NotChecked` from a check).
    /// States worked out on read (Master, Pending, NoMaster, the save reason) do not move it.
    pub fn mapset_row_integrity_rev(&self, path: &Path) -> u64 {
        self.jobs.async_jobs.mapset_overview.integrity.results.get(path).map_or(0, |(_, rev)| *rev)
    }

    /// The stored results were made against another state of the master than the live one (an edit,
    /// a new listing, or the master opened or closed): they show until a re-check lands. Worked out
    /// on read (no `view_revision` bump of its own); it hashes an open master's listing, so call it
    /// once per frame. A closed master's file is watched instead: a write asks for a rerun.
    pub fn mapset_integrity_stale(&self) -> bool {
        let state = &self.jobs.async_jobs.mapset_overview.integrity;
        !state.results.is_empty() && !state.results_key.as_ref().is_some_and(|key| self.is_live_master(key))
    }

    /// `key` is the master as it is now, as far as the UI thread can tell without reading a file.
    fn is_live_master(&self, key: &MasterKey) -> bool {
        match self.open_master_key() {
            Some(open) => open == *key,
            None => matches!(key.state, MasterState::Saved(_)) && self.mapset_master().path() == Some(key.path.as_path()),
        }
    }

    /// How long the last integrity step took.
    pub fn mapset_integrity_timing(&self) -> Option<IntegrityTiming> {
        self.jobs.async_jobs.mapset_overview.integrity.timing
    }

    /// `sample_watch` found new files in the open mapset: refresh (M5).
    pub(crate) fn mapset_overview_files_added(&mut self) {
        self.jobs.async_jobs.mapset_overview.rerun_requested = true;
    }

    /// The open master's key now (live history version and listing).
    fn open_master_key(&self) -> Option<MasterKey> {
        let d = self.doc_session.document.as_ref()?;
        (self.mapset_master().path() == Some(d.path.as_path())).then(|| MasterKey {
            path: d.path.clone(),
            state: MasterState::Open { document_generation: self.doc_session.document_generation, history_version: d.composer.history.version() },
            listing_hash: listing_hash(&master_listing(d)),
        })
    }

    /// Each visible poll: a new pick drops the old results; a new key of the open master (after the
    /// open-row debounce) cancels the running job and asks for a rerun, a new closed master asks for
    /// a rerun.
    pub(super) fn overview_integrity_poll(&mut self) {
        let pick = self.mapset_master().path().map(Path::to_path_buf);
        let st = &self.jobs.async_jobs.mapset_overview;
        let open_master = match (&self.doc_session.document, &pick, st.open_key) {
            (Some(d), Some(master), Some((generation, version))) if &d.path == master => Some((generation, version, listing_hash(&master_listing(d)))),
            _ => None,
        };
        let trigger = (pick, open_master);
        let st = &mut self.jobs.async_jobs.mapset_overview;
        if trigger == st.integrity.seen {
            return;
        }
        let old = std::mem::replace(&mut st.integrity.seen, trigger);
        // The results may be for the new pick already: a job picks from the rows it sends.
        let for_new_pick = st.integrity.results_key.as_ref().map(|key| &key.path) == st.integrity.seen.0.as_ref();
        if old.0 != st.integrity.seen.0 && !for_new_pick && !st.integrity.results.is_empty() {
            st.integrity.results.clear();
            st.integrity.results_key = None;
            self.bump_view_revision();
        }
        let st = &mut self.jobs.async_jobs.mapset_overview;
        // Checks against the old open master are dropped on arrival anyway: stop them. The rerun
        // re-reads the rows a cancelled job may not have sent (unchanged stamps make it cheap).
        if old.1.is_some() || st.integrity.seen.1.is_some() {
            st.cancel.store(true, Ordering::Relaxed);
            st.rerun_requested = true;
        } else if st.integrity.seen.0.is_some() {
            // A running job may well be comparing with this master already: let it finish, the
            // rerun finds its results in the cache.
            st.rerun_requested = true;
        }
    }

    /// The integrity input of a new job.
    pub(super) fn overview_integrity_input(&self) -> Option<StepInput> {
        let d = self.doc_session.document.as_ref()?;
        let st = &self.jobs.async_jobs.mapset_overview;
        let open_master = (self.mapset_master().path() == Some(d.path.as_path())).then(|| {
            let source = crate::output::Source::from_document(d);
            let state = MasterState::Open { document_generation: self.doc_session.document_generation, history_version: source.version };
            let key = MasterKey { path: d.path.clone(), state, listing_hash: listing_hash(&source.folder_files) };
            Master { key, hits: source.hits, file: source.file, folder_files: source.folder_files }
        });
        Some(StepInput {
            open: d.path.clone(),
            open_master,
            user_pick: st.integrity.user_pick.clone(),
            open_is_candidate: st.overview.rows.iter().any(|r| r.path == d.path && is_candidate(r)),
            cache: st.integrity.cache.clone(),
            ui_thread: std::thread::current().id(),
            #[cfg(test)]
            checked: st.integrity.checked.clone(),
            #[cfg(test)]
            before_read: st.integrity.before_read.clone(),
        })
    }

    /// A job's results: kept only for this folder and while its master is still the live one.
    pub(super) fn apply_overview_integrity(&mut self, out: StepOutput) {
        if out.generation != self.jobs.async_jobs.mapset_overview.overview.overview_generation {
            return;
        }
        if out.stale_read {
            self.jobs.async_jobs.mapset_overview.rerun_requested = true;
        }
        let live = self.is_live_master(&out.key);
        let state = &mut self.jobs.async_jobs.mapset_overview.integrity;
        state.cache = out.cache;
        if !live {
            return;
        }
        let mut changed = out.results.len() != state.results.len();
        let mut next = HashMap::with_capacity(out.results.len());
        for (path, integrity) in out.results {
            let rev = match state.results.get(&path) {
                Some((old, rev)) if *old == integrity => *rev,
                _ => {
                    changed = true;
                    state.next_rev += 1;
                    state.next_rev
                }
            };
            next.insert(path, (integrity, rev));
        }
        state.results = next;
        state.results_key = Some(out.key);
        state.timing = Some(out.timing);
        if changed {
            self.bump_view_revision();
        }
    }

    /// Test seam: no job runs and no refresh is pending.
    #[cfg(test)]
    pub(crate) fn overview_settled(&self) -> bool {
        let st = &self.jobs.async_jobs.mapset_overview;
        st.job.is_none() && !st.rerun_requested && st.seen_open == self.doc_session.document.as_ref().map(|d| d.path.clone())
    }

    /// Test seam: drops every result, the cache and the timing.
    #[cfg(test)]
    pub(crate) fn forget_overview_integrity(&mut self) {
        let state = &mut self.jobs.async_jobs.mapset_overview.integrity;
        state.results.clear();
        state.cache.clear();
        state.timing = None;
    }

    /// Test seam: asks for a refresh.
    #[cfg(test)]
    pub(crate) fn overview_rerun(&mut self) {
        self.jobs.async_jobs.mapset_overview.rerun_requested = true;
    }
}

//! Mapset overview domain (P3-02): one summary row per difficulty of the open mapset, plus the
//! pure helpers that order the rows, pick a star-rating tier and find kiai sections.
//! Read-only: nothing here edits a map. The rows are built by a worker job; the open
//! difficulty's row comes from the in-memory document only (plan P3-02 § 8, M3-M6).

use crate::Application;
use crate::desktop_services::is_hs_version_name;
use dawsu_hitsounding::{Decompiled, decompile};
use dawsu_osu_format::{OsuFile, TimingPoint, list_folder};
use dawsu_songs::SongsIndexCache;
use lanes::hits_of;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime};
pub mod integrity;
pub mod lanes;
mod playback_target;
pub mod sections;
pub mod volume_curves;
pub mod volume_write;
pub use lanes::{OverviewHit, lane_count};
pub use playback_target::{ListeningTo, PlaybackTarget, resolve_target};

/// Same limit as `preview_diff::MAX_SIBLING_OSU_BYTES`: larger `.osu` files get no row.
const MAX_SIBLING_OSU_BYTES: u64 = 32 * 1024 * 1024;
const OPEN_ROW_DEBOUNCE: Duration = Duration::from_millis(300);

/// Whether a difficulty's row could be built.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowStatus {
    Ready,
    /// A taiko, catch or mania difficulty (`dawsu-hitsounding` reads osu!standard only).
    UnsupportedMode {
        mode: i32,
    },
    Unreadable {
        msg: String,
    },
}

/// Where a row's hits came from: the file on disk, or the open document in memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowSource {
    Disk,
    Memory,
}

/// One difficulty row of the overview.
#[derive(Clone, Debug, PartialEq)]
pub struct DiffSummary {
    pub path: PathBuf,
    pub version: String,
    pub creator: String,
    pub mode: i32,
    pub status: RowStatus,
    pub is_hs: bool,
    /// `(time ms, volume 0-100, lane slots)` per hit (`lanes::OverviewHit`).
    pub hits: Vec<OverviewHit>,
    /// `(len, mtime)` of the file when the row was read (as `sample_watch::file_stamp`).
    pub stamp: Option<(u64, SystemTime)>,
    /// Rises on every rebuild of this row.
    pub revision: u64,
    pub source: RowSource,
    /// The last read failed; the row still shows the previous good read.
    pub stale: bool,
}

/// The open difficulty's song-wide markers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SongLane {
    pub red_lines: Vec<f64>,
    pub kiai: Vec<(f64, f64)>,
}

/// Every difficulty row of one mapset folder.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapsetOverview {
    pub folder: PathBuf,
    pub overview_generation: u64,
    pub revision: u64,
    pub rows: Vec<DiffSummary>,
    pub song: SongLane,
    /// Star rating per `.osu` path from osu!.db (`None`: unrated). Survives refreshes.
    pub stars: HashMap<PathBuf, Option<f64>>,
}

/// Star-rating colour tier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    Easy,
    Normal,
    Hard,
    Insane,
    Expert,
    ExpertPlus,
    Unrated,
}

/// The star rating rounded to 2 decimals: the value the badge shows (format it with `{:.2}`).
/// `None` for no rating, zero, a negative or a non-finite value.
pub fn rounded_stars(stars: Option<f64>) -> Option<f64> {
    let s = stars.filter(|s| s.is_finite() && *s > 0.0)?;
    Some((s * 100.0).round() / 100.0)
}

/// The tier of the badge value: Easy < 2.00, Normal < 2.70, Hard < 4.00, Insane < 5.30,
/// Expert < 6.50, Expert+ from 6.50, Unrated without a rating.
pub fn sr_tier(stars: Option<f64>) -> Tier {
    let Some(s) = rounded_stars(stars) else {
        return Tier::Unrated;
    };
    // Compare whole hundredths so 2.70 is never 2.6999999.
    let hundredths = (s * 100.0).round() as i64;
    match hundredths {
        ..200 => Tier::Easy,
        200..270 => Tier::Normal,
        270..400 => Tier::Hard,
        400..530 => Tier::Insane,
        530..650 => Tier::Expert,
        _ => Tier::ExpertPlus,
    }
}

/// Whether a difficulty is the mapset's `[Hitsounds]` difficulty: the value for
/// `DiffSummary::is_hs`, from the app-wide rule `is_hs_version_name`.
pub fn is_hs_row(version: &str, hit_count: usize) -> bool {
    is_hs_version_name(version, hit_count > 0)
}

/// Sorts rows: the `[Hitsounds]` difficulty (`is_hs`) first, then rated rows by star rating (highest
/// first), then unrated rows by hit count (highest first), then rows that could not be read.
/// Ties go by version name, then path.
pub fn order_rows(rows: &mut [DiffSummary], stars: &HashMap<PathBuf, Option<f64>>) {
    let star = |row: &DiffSummary| rounded_stars(stars.get(&row.path).copied().flatten());
    let group = |row: &DiffSummary| -> u8 {
        if row.status != RowStatus::Ready {
            3
        } else if row.is_hs {
            0
        } else if star(row).is_some() {
            1
        } else {
            2
        }
    };
    rows.sort_by(|a, b| {
        let (ga, gb) = (group(a), group(b));
        ga.cmp(&gb)
            .then_with(|| match ga {
                1 => star(b).unwrap_or(0.0).total_cmp(&star(a).unwrap_or(0.0)),
                2 => b.hits.len().cmp(&a.hits.len()),
                _ => Ordering::Equal,
            })
            .then_with(|| a.version.cmp(&b.version))
            .then_with(|| a.path.cmp(&b.path))
    });
}

/// Kiai sections `(start, end)` in ms from the timing lines in file order, closed at `song_end_ms`.
///
/// Kiai is effects flag value 1 (`osu.Game/Beatmaps/Legacy/LegacyEffectFlags.cs:12`) on red
/// and green lines alike. Equal times follow pinned lazer's decoder
/// (`osu.Game/Beatmaps/Formats/LegacyBeatmapDecoder.cs:516-597`, ppy/osu 131fe72):
/// - adjacent lines at one time form one pending group; `addControlPoint` puts red lines at the
///   front and green lines at the back, and `flushPendingPoints` keeps the last of each type, so
///   the last green line wins if the group has one, otherwise the first red line wins;
/// - a later, non-adjacent line at the same time replaces the earlier effect point
///   (`ControlPointGroup.Add` removes the existing point of the same type).
///
/// - a new time whose kiai equals the state just before it is skipped
///   (`ControlPointInfo.CheckAlreadyExisting` / `EffectControlPoint.IsRedundant`, default off),
///   which matters only for files whose timing lines are out of time order.
///
/// Only kiai is compared; lazer's taiko/mania scroll speed (not used here) is ignored.
pub fn kiai_intervals(points: &[TimingPoint], song_end_ms: f64) -> Vec<(f64, f64)> {
    // One entry per time, kept sorted: (time, kiai).
    let mut effects: Vec<(f64, bool)> = Vec::new();
    // (time, first red line's kiai, last green line's kiai)
    let mut pending: Option<(f64, Option<bool>, Option<bool>)> = None;
    let flush = |effects: &mut Vec<(f64, bool)>, p: (f64, Option<bool>, Option<bool>)| {
        let Some(kiai) = p.2.or(p.1) else { return };
        // Sorted input appends at the end, so this stays linear overall.
        let at = effects.partition_point(|e| e.0 < p.0);
        if let Some(e) = effects.get_mut(at)
            && e.0 == p.0
        {
            e.1 = kiai;
        } else if at.checked_sub(1).is_some_and(|i| effects[i].1) != kiai {
            effects.insert(at, (p.0, kiai));
        }
    };
    for tp in points {
        let kiai = tp.effects().is_some_and(|e| e & 1 != 0);
        if let Some(p) = pending
            && p.0 != tp.time()
        {
            flush(&mut effects, p);
            pending = None;
        }
        let p = pending.get_or_insert((tp.time(), None, None));
        if tp.uninherited() {
            p.1.get_or_insert(kiai);
        } else {
            p.2 = Some(kiai);
        }
    }
    if let Some(p) = pending {
        flush(&mut effects, p);
    }

    let mut out = Vec::new();
    let mut open: Option<f64> = None;
    for (time, kiai) in effects {
        if time >= song_end_ms {
            break;
        }
        match (open, kiai) {
            (None, true) => open = Some(time),
            (Some(start), false) => {
                out.push((start, time));
                open = None;
            }
            _ => {}
        }
    }
    if let Some(start) = open {
        out.push((start, song_end_ms));
    }
    out
}

/// A message from the overview worker: rows first, then the star ratings (phase 2).
enum JobMsg {
    /// `(row, reused)`: a reused row keeps its revision.
    Rows {
        generation: u64,
        rows: Vec<(DiffSummary, bool)>,
    },
    Stars {
        generation: u64,
        stars: HashMap<PathBuf, Option<f64>>,
    },
    Integrity(Box<integrity::StepOutput>),
}

/// The overview's state and its background job (one field of `AsyncJobsState`).
pub(crate) struct OverviewJobs {
    overview: MapsetOverview,
    visible: bool,
    songs: Option<SongsIndexCache>,
    /// A refresh was asked for; starts a job when none runs and the panel is visible.
    rerun_requested: bool,
    /// The in-flight job. A worker that stops or panics drops its sender (`Disconnected`), so
    /// this never wedges.
    job: Option<mpsc::Receiver<JobMsg>>,
    cancel: Arc<AtomicBool>,
    /// The open path the in-flight job skipped.
    job_skipped: Option<PathBuf>,
    next_revision: u64,
    /// The open document path last seen by the poll.
    seen_open: Option<PathBuf>,
    /// `(document_generation, history version)` the open row was built from.
    open_key: Option<(u64, u64)>,
    pending_key: Option<((u64, u64), Instant)>,
    last_siblings_revision: u64,
    song_end: f64,
    pub(crate) debounce: Duration,
    pub(crate) playback: playback_target::PlaybackState,
    pub(crate) volume_curves: volume_curves::VolumeCurvesState,
    pub(crate) integrity: integrity::IntegrityState,
    /// Test gate: how many jobs may publish their rows.
    #[cfg(test)]
    pub(crate) permits: Arc<std::sync::atomic::AtomicUsize>,
    /// Test gate: how many jobs reached the gate (their rows are read).
    #[cfg(test)]
    pub(crate) held: Arc<std::sync::atomic::AtomicUsize>,
}

impl Default for OverviewJobs {
    fn default() -> Self {
        Self {
            overview: MapsetOverview::default(),
            visible: false,
            songs: None,
            rerun_requested: false,
            job: None,
            cancel: Arc::default(),
            job_skipped: None,
            next_revision: 0,
            seen_open: None,
            open_key: None,
            pending_key: None,
            last_siblings_revision: 0,
            song_end: 0.0,
            debounce: OPEN_ROW_DEBOUNCE,
            playback: Default::default(),
            volume_curves: Default::default(),
            integrity: Default::default(),
            #[cfg(test)]
            permits: Arc::new(usize::MAX.into()),
            #[cfg(test)]
            held: Arc::default(),
        }
    }
}

impl OverviewJobs {
    pub(crate) fn is_active(&self) -> bool {
        self.job.is_some()
    }

    fn revision(&mut self) -> u64 {
        self.next_revision += 1;
        self.next_revision
    }

    /// Drops the overview and any in-flight job (another folder opened, or the map closed).
    fn reset(&mut self, folder: PathBuf) {
        self.volume_curves.reset(&folder);
        self.integrity.reset();
        self.cancel.store(true, AtomicOrdering::Relaxed);
        self.job = None;
        self.job_skipped = None;
        let generation = self.overview.overview_generation + 1;
        self.overview = MapsetOverview { folder, overview_generation: generation, ..Default::default() };
        self.open_key = None;
        self.pending_key = None;
    }
}

impl Application {
    pub fn mapset_overview(&self) -> &MapsetOverview {
        &self.jobs.async_jobs.mapset_overview.overview
    }

    /// A summary job is running (native repaints while it does).
    pub fn mapset_overview_in_flight(&self) -> bool {
        self.jobs.async_jobs.mapset_overview.job.is_some() || self.jobs.async_jobs.mapset_overview.playback.job_running() || self.volume_curves_in_flight()
    }

    /// Called by the panel every frame: `visible` false runs no job and no star lookup; `songs`
    /// is the shared Songs index cache used for star ratings.
    pub fn request_mapset_overview(&mut self, visible: bool, songs: Option<SongsIndexCache>) {
        let st = &mut self.jobs.async_jobs.mapset_overview;
        st.visible = visible;
        st.songs = songs;
        if !visible {
            self.clear_overview_solo(None); // a solo never outlives the panel
        }
        self.poll_mapset_overview();
    }

    /// Test seam for native tests: sets star ratings and re-orders the rows.
    #[doc(hidden)]
    pub fn set_mapset_overview_stars(&mut self, stars: HashMap<PathBuf, f64>) {
        let ov = &mut self.jobs.async_jobs.mapset_overview.overview;
        ov.stars.extend(stars.into_iter().map(|(p, s)| (p, Some(s))));
        order_rows(&mut ov.rows, &ov.stars);
        ov.revision += 1;
        self.bump_view_revision();
    }

    /// A Save or Output finished: re-stat the folder (both write `.osu` files).
    pub(crate) fn mapset_overview_after_job(&mut self, result: &crate::JobResult) {
        if matches!(result, crate::JobResult::Save { .. } | crate::JobResult::Output(_)) {
            self.jobs.async_jobs.mapset_overview.rerun_requested = true;
        }
        self.overview_solo_before_open(result);
    }

    pub(crate) fn poll_mapset_overview(&mut self) {
        let siblings_rev = self.doc_session.osu_watch.siblings_revision();
        if siblings_rev != self.jobs.async_jobs.mapset_overview.last_siblings_revision {
            self.jobs.async_jobs.mapset_overview.last_siblings_revision = siblings_rev;
            self.jobs.async_jobs.mapset_overview.rerun_requested = true;
        }
        self.overview_follow_open_document();
        self.receive_overview_msgs();
        self.poll_overview_listen();
        self.poll_volume_curves();
        if !self.jobs.async_jobs.mapset_overview.visible {
            return;
        }
        self.overview_debounce_open_row();
        self.overview_integrity_poll();
        self.start_overview_job();
    }

    /// Map open, same-folder switch, close: compares the open path with the last one seen.
    fn overview_follow_open_document(&mut self) {
        let path = self.doc_session.document.as_ref().map(|d| d.path.clone());
        let st = &mut self.jobs.async_jobs.mapset_overview;
        if path == st.seen_open {
            return;
        }
        let previous = std::mem::replace(&mut st.seen_open, path.clone());
        let Some(path) = path else {
            st.reset(PathBuf::new());
            self.overview_playback_follow_open(true);
            self.bump_view_revision();
            return;
        };
        let folder = path.parent().map(Path::to_path_buf).unwrap_or_default();
        let reset = folder != st.overview.folder;
        if reset {
            st.reset(folder);
        } else if let Some(previous) = previous {
            // Discarded or unsaved edits must never stay in the old open row: re-read it.
            st.overview.rows.retain(|r| r.path != previous);
        }
        st.rerun_requested = true;
        self.overview_playback_follow_open(reset);
        self.rebuild_open_row();
    }

    fn overview_debounce_open_row(&mut self) {
        let Some(d) = &self.doc_session.document else { return };
        let key = (self.doc_session.document_generation, d.composer.history.version());
        let song_end = self.duration_ms();
        let st = &mut self.jobs.async_jobs.mapset_overview;
        if st.open_key == Some(key) {
            if st.song_end != song_end {
                self.rebuild_song_lane();
                self.bump_view_revision();
            }
            return;
        }
        let now = Instant::now();
        match st.pending_key {
            Some((k, since)) if k == key => {
                if now.duration_since(since) >= st.debounce {
                    self.rebuild_open_row();
                }
            }
            _ => st.pending_key = Some((key, now)),
        }
    }

    fn rebuild_song_lane(&mut self) {
        let Some(d) = &self.doc_session.document else { return };
        let song_end = self.duration_ms();
        let points = d.file.timing_points();
        let st = &mut self.jobs.async_jobs.mapset_overview;
        st.song_end = song_end;
        st.overview.song =
            SongLane { red_lines: points.iter().filter(|p| p.uninherited()).map(|p| p.time()).collect(), kiai: kiai_intervals(&points, song_end) };
    }

    /// The open row, from the in-memory document only (`source = Memory`).
    fn rebuild_open_row(&mut self) {
        let Some(d) = &self.doc_session.document else { return };
        let key = (self.doc_session.document_generation, d.composer.history.version());
        let mut row = summary(&d.path, &d.file, RowStatus::Ready, hits_of(d.composer.hitsounds()));
        row.source = RowSource::Memory;
        self.rebuild_song_lane();
        let st = &mut self.jobs.async_jobs.mapset_overview;
        row.revision = st.revision();
        st.open_key = Some(key);
        st.pending_key = None;
        let ov = &mut st.overview;
        ov.rows.retain(|r| r.path != row.path);
        ov.rows.push(row);
        order_rows(&mut ov.rows, &ov.stars);
        ov.revision += 1;
        self.bump_view_revision();
    }

    fn start_overview_job(&mut self) {
        let st = &mut self.jobs.async_jobs.mapset_overview;
        if !st.rerun_requested || st.job.is_some() || st.overview.folder.as_os_str().is_empty() {
            return;
        }
        st.rerun_requested = false;
        let integrity = self.overview_integrity_input();
        let st = &mut self.jobs.async_jobs.mapset_overview;
        let skip = self.doc_session.document.as_ref().map(|d| d.path.clone());
        let songs_dir = &self.shell.preferences.songs_folder;
        let input = JobInput {
            folder: st.overview.folder.clone(),
            skip: skip.clone(),
            previous: st.overview.rows.iter().filter(|r| reusable(r)).map(|r| (r.path.clone(), r.clone())).collect(),
            generation: st.overview.overview_generation,
            known_stars: st.overview.stars.keys().cloned().collect(),
            songs: st.songs.clone().filter(|_| !songs_dir.as_os_str().is_empty()).map(|c| (c, songs_dir.clone())),
            cancel: Arc::new(AtomicBool::new(false)),
            integrity,
            #[cfg(test)]
            permits: st.permits.clone(),
            #[cfg(test)]
            held: st.held.clone(),
        };
        st.cancel = input.cancel.clone();
        st.job_skipped = skip;
        let (send, recv) = mpsc::channel();
        st.job = Some(recv);
        std::thread::spawn(move || run_job(input, &send));
    }

    fn receive_overview_msgs(&mut self) {
        loop {
            let st = &mut self.jobs.async_jobs.mapset_overview;
            let Some(recv) = st.job.as_ref() else { return };
            match recv.try_recv() {
                Ok(JobMsg::Rows { generation, rows }) => self.apply_overview_rows(generation, rows),
                Ok(JobMsg::Integrity(out)) => self.apply_overview_integrity(*out),
                Ok(JobMsg::Stars { generation, stars }) => {
                    let ov = &mut st.overview;
                    if generation != ov.overview_generation {
                        continue;
                    }
                    ov.stars.extend(stars);
                    order_rows(&mut ov.rows, &ov.stars);
                    ov.revision += 1;
                    self.bump_view_revision();
                }
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    st.job = None;
                    st.job_skipped = None;
                    return;
                }
            }
        }
    }

    fn apply_overview_rows(&mut self, generation: u64, rows: Vec<(DiffSummary, bool)>) {
        let open = self.doc_session.document.as_ref().map(|d| d.path.clone());
        let st = &mut self.jobs.async_jobs.mapset_overview;
        if generation != st.overview.overview_generation {
            return;
        }
        let mut old: HashMap<PathBuf, DiffSummary> = std::mem::take(&mut st.overview.rows).into_iter().map(|r| (r.path.clone(), r)).collect();
        let mut next = Vec::with_capacity(rows.len() + 1);
        for (mut row, reused) in rows {
            if Some(&row.path) == open.as_ref() {
                continue; // the open row comes from memory only
            }
            if !reused {
                row.revision = st.revision();
            }
            old.remove(&row.path);
            next.push(row);
        }
        // The open row, and the path the job skipped if the open map changed while it ran
        // (a rerun is pending for it).
        for path in [open.as_ref(), st.job_skipped.as_ref()].into_iter().flatten() {
            if let Some(row) = old.remove(path) {
                next.push(row);
            }
        }
        let ov = &mut st.overview;
        ov.rows = next;
        order_rows(&mut ov.rows, &ov.stars);
        ov.revision += 1;
        self.bump_view_revision();
        self.overview_solo_after_publish(&old);
    }
}

/// A previous good disk read: reused when its stamp is unchanged, kept (stale) on a failed read.
fn reusable(row: &DiffSummary) -> bool {
    row.source == RowSource::Disk && !matches!(row.status, RowStatus::Unreadable { .. })
}

struct JobInput {
    folder: PathBuf,
    skip: Option<PathBuf>,
    previous: HashMap<PathBuf, DiffSummary>,
    generation: u64,
    known_stars: HashSet<PathBuf>,
    songs: Option<(SongsIndexCache, PathBuf)>,
    cancel: Arc<AtomicBool>,
    /// The integrity step's input: set only while the master is the open document.
    integrity: Option<integrity::StepInput>,
    #[cfg(test)]
    permits: Arc<std::sync::atomic::AtomicUsize>,
    #[cfg(test)]
    held: Arc<std::sync::atomic::AtomicUsize>,
}

fn run_job(input: JobInput, send: &mpsc::Sender<JobMsg>) {
    let Some(rows) = read_rows(&input) else { return };
    #[cfg(test)]
    input.held.fetch_add(1, AtomicOrdering::SeqCst);
    #[cfg(test)]
    while input.permits.try_update(AtomicOrdering::SeqCst, AtomicOrdering::SeqCst, |n| n.checked_sub(1)).is_err() {
        if input.cancel.load(AtomicOrdering::Relaxed) {
            return;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    if input.cancel.load(AtomicOrdering::Relaxed) {
        return;
    }
    let unseen: Vec<PathBuf> = rows.iter().map(|(r, _)| r.path.clone()).chain(input.skip.clone()).filter(|p| !input.known_stars.contains(p)).collect();
    let children = input.integrity.as_ref().map(|_| integrity::children(&rows));
    if send.send(JobMsg::Rows { generation: input.generation, rows }).is_err() {
        return;
    }
    // Integrity before the star lookup, whose early returns would skip it (M3).
    if let (Some(step), Some(children)) = (&input.integrity, children)
        && let Some(out) = integrity::run_step(step, children, input.generation, &input.cancel)
        && send.send(JobMsg::Integrity(Box::new(out))).is_err()
    {
        return;
    }
    if unseen.is_empty() {
        return;
    }
    let Some((cache, songs_dir)) = &input.songs else { return };
    if let Some(stars) = lookup_stars(cache, songs_dir, &input.folder, &unseen) {
        let _ = send.send(JobMsg::Stars { generation: input.generation, stars });
    }
}

/// Phase 2: star ratings from osu!.db, only when osu!.db exists and the mapset folder sits
/// directly inside the Songs folder (both canonical, `\\?\` stripped, ASCII case-insensitive).
fn lookup_stars(cache: &SongsIndexCache, songs_dir: &Path, folder: &Path, paths: &[PathBuf]) -> Option<HashMap<PathBuf, Option<f64>>> {
    let norm = |p: &Path| {
        let p = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        dawsu_foundation::display_path(&p).trim_end_matches(['/', '\\']).to_ascii_lowercase()
    };
    if norm(folder.parent()?) != norm(songs_dir) {
        return None;
    }
    dawsu_songs::songs_index::discover_osu_db(songs_dir)?;
    let index = cache.entries_for(songs_dir);
    Some(paths.iter().map(|p| (p.clone(), index.stars_for(p))).collect())
}

/// Every `.osu` file in the folder except the open one; `None` when cancelled.
/// Sibling difficulties are read as they are on disk, so their folder listing is the disk alone
/// (pending samples belong to the open document's session).
#[allow(clippy::disallowed_methods)]
fn read_rows(input: &JobInput) -> Option<Vec<(DiffSummary, bool)>> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(&input.folder) else { return Some(out) };
    let mut files: Option<Vec<String>> = None;
    for entry in entries.flatten() {
        if input.cancel.load(AtomicOrdering::Relaxed) {
            return None;
        }
        let path = entry.path();
        if !entry.file_type().is_ok_and(|t| t.is_file())
            || !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("osu"))
            || input.skip.as_ref() == Some(&path)
        {
            continue;
        }
        // Live metadata: `DirEntry::metadata` can be stale on NTFS.
        let Ok(meta) = std::fs::metadata(&path) else { continue };
        if meta.len() > MAX_SIBLING_OSU_BYTES {
            continue;
        }
        let stamp = meta.modified().ok().map(|m| (meta.len(), m));
        let previous = input.previous.get(&path);
        if let Some(prev) = previous.filter(|p| !p.stale && p.stamp.is_some() && p.stamp == stamp) {
            out.push((prev.clone(), true));
            continue;
        }
        let files = files.get_or_insert_with(|| list_folder(&input.folder).unwrap_or_default());
        let row = match read_row(&path, files, &input.cancel) {
            Ok(Some(mut row)) => {
                row.stamp = stamp;
                row
            }
            Ok(None) => return None,
            // Keep the previous good read (with its old stamp, so the next refresh retries).
            Err(msg) => match previous {
                Some(prev) => DiffSummary { stale: true, ..prev.clone() },
                None => DiffSummary { status: RowStatus::Unreadable { msg }, ..summary(&path, &OsuFile::read(Vec::new()).file, RowStatus::Ready, Vec::new()) },
            },
        };
        out.push((row, false));
    }
    Some(out)
}

/// `Ok(None)` when cancelled.
fn read_row(path: &Path, files: &[String], cancel: &AtomicBool) -> Result<Option<DiffSummary>, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let file = OsuFile::read(bytes).file;
    if file.format_version().is_none() {
        return Err("This is not an osu! difficulty".into());
    }
    let cancelled = || cancel.load(AtomicOrdering::Relaxed);
    let (status, hits) = match decompile(&file, files, &cancelled, &mut |_, _| {}) {
        Decompiled::Done(h) => (RowStatus::Ready, hits_of(&h)),
        Decompiled::UnsupportedMode { mode } => (RowStatus::UnsupportedMode { mode }, Vec::new()),
        Decompiled::Cancelled => return Ok(None),
    };
    Ok(Some(summary(path, &file, status, hits)))
}

fn summary(path: &Path, file: &OsuFile, status: RowStatus, hits: Vec<OverviewHit>) -> DiffSummary {
    let stem = || path.file_stem().and_then(|s| s.to_str()).unwrap_or("Difficulty").to_string();
    let version = file.value("Metadata", "Version").filter(|s| !s.is_empty()).unwrap_or_else(stem);
    let mode = match status {
        RowStatus::UnsupportedMode { mode } => mode,
        _ => file.general("Mode").and_then(|v| v.trim().parse().ok()).unwrap_or(0),
    };
    DiffSummary {
        path: path.to_path_buf(),
        is_hs: is_hs_row(&version, hits.len()),
        creator: file.value("Metadata", "Creator").unwrap_or_default(),
        version,
        mode,
        status,
        hits,
        stamp: None,
        revision: 0,
        source: RowSource::Disk,
        stale: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_osu_format::OsuFile;

    fn points(lines: &[&str]) -> Vec<TimingPoint> {
        let text = format!("osu file format v14\n\n[TimingPoints]\n{}\n", lines.join("\n"));
        OsuFile::read(text.into_bytes()).file.timing_points()
    }

    #[test]
    fn kiai_intervals_open_and_close_across_green_lines() {
        let tps = points(&["0,500,4,2,0,60,1,0", "1000,500,4,2,0,60,1,1", "3000,-100,4,2,0,60,0,0", "5000,-100,4,2,0,60,0,1"]);
        assert_eq!(kiai_intervals(&tps, 8000.0), vec![(1000.0, 3000.0), (5000.0, 8000.0)]);
    }

    #[test]
    fn kiai_same_time_red_green_uses_file_order() {
        // Red then green at one time (the usual file order): the green line's flag wins.
        let red_then_green = points(&["1000,500,4,2,0,60,1,0", "1000,-100,4,2,0,60,0,1"]);
        assert_eq!(kiai_intervals(&red_then_green, 4000.0), vec![(1000.0, 4000.0)]);
        // Green then red: lazer still lets the green line win (LegacyBeatmapDecoder
        // addControlPoint / flushPendingPoints), so plain file order does not decide here.
        let green_then_red = points(&["1000,-100,4,2,0,60,0,1", "1000,500,4,2,0,60,1,0"]);
        assert_eq!(kiai_intervals(&green_then_red, 4000.0), vec![(1000.0, 4000.0)]);
        // Two greens: the last one in the file wins.
        let two_greens = points(&["1000,500,4,2,0,60,1,0", "1000,-100,4,2,0,60,0,1", "1000,-100,4,2,0,60,0,0"]);
        assert!(kiai_intervals(&two_greens, 4000.0).is_empty());
        // Two reds and no green: the first red wins.
        let two_reds = points(&["1000,500,4,2,0,60,1,1", "1000,400,4,2,0,60,1,0"]);
        assert_eq!(kiai_intervals(&two_reds, 4000.0), vec![(1000.0, 4000.0)]);
    }

    #[test]
    fn kiai_later_non_adjacent_line_at_same_time_replaces_earlier() {
        let tps = points(&["1000,-100,4,2,0,60,0,1", "2000,-100,4,2,0,60,0,0", "1000,-100,4,2,0,60,0,0"]);
        assert!(kiai_intervals(&tps, 4000.0).is_empty());
    }

    #[test]
    fn kiai_out_of_order_line_repeating_the_state_before_it_is_skipped() {
        // Lazer drops the 1000 "off" line as redundant (nothing before it is on), so the
        // later 500 "on" line runs to the song end.
        let tps = points(&["1000,-100,4,2,0,60,0,0", "500,-100,4,2,0,60,0,1"]);
        assert_eq!(kiai_intervals(&tps, 4000.0), vec![(500.0, 4000.0)]);
    }

    #[test]
    fn kiai_ignores_sections_starting_after_song_end() {
        let tps = points(&["0,500,4,2,0,60,1,0", "9000,-100,4,2,0,60,0,1"]);
        assert!(kiai_intervals(&tps, 8000.0).is_empty());
    }

    fn row(version: &str, status: RowStatus, hits: usize) -> DiffSummary {
        DiffSummary {
            path: PathBuf::from(format!("{version}.osu")),
            version: version.into(),
            creator: "m".into(),
            mode: 0,
            status,
            is_hs: is_hs_row(version, hits),
            hits: (0..hits).map(|i| OverviewHit(i as f64 * 100.0, 70, 1)).collect(),
            stamp: None,
            revision: 0,
            source: RowSource::Disk,
            stale: false,
        }
    }

    #[test]
    fn order_rows_pins_hitsounds_then_sr_desc_then_unrated_by_hits() {
        let mut rows = vec![
            row("Taiko", RowStatus::UnsupportedMode { mode: 1 }, 0),
            row("Easy", RowStatus::Ready, 10),
            row("Broken", RowStatus::Unreadable { msg: "bad".into() }, 0),
            row("Hard", RowStatus::Ready, 300),
            row("Normal", RowStatus::Ready, 20),
            row("Hitsounds", RowStatus::Ready, 5),
            row("Insane", RowStatus::Ready, 200),
            row("Another Insane", RowStatus::Ready, 100),
        ];
        let stars: HashMap<PathBuf, Option<f64>> =
            [("Insane.osu", Some(5.0)), ("Another Insane.osu", Some(5.001)), ("Hard.osu", Some(3.2)), ("Easy.osu", None), ("Hitsounds.osu", Some(9.0))]
                .into_iter()
                .map(|(p, s)| (PathBuf::from(p), s))
                .collect();
        order_rows(&mut rows, &stars);
        let order: Vec<&str> = rows.iter().map(|r| r.version.as_str()).collect();
        assert_eq!(order, ["Hitsounds", "Another Insane", "Insane", "Hard", "Normal", "Easy", "Broken", "Taiko"]);
    }

    #[test]
    fn sr_tier_boundaries() {
        let cases = [
            (1.99, Tier::Easy),
            (2.00, Tier::Normal),
            (2.69, Tier::Normal),
            (2.70, Tier::Hard),
            (3.99, Tier::Hard),
            (4.00, Tier::Insane),
            (5.29, Tier::Insane),
            (5.30, Tier::Expert),
            (6.49, Tier::Expert),
            (6.50, Tier::ExpertPlus),
            (2.695, Tier::Hard),
        ];
        for (stars, tier) in cases {
            assert_eq!(sr_tier(Some(stars)), tier, "{stars}");
        }
        assert_eq!(sr_tier(None), Tier::Unrated);
        assert_eq!(sr_tier(Some(0.0)), Tier::Unrated);
        // The badge prints the same value the tier uses.
        assert_eq!(format!("{:.2}", rounded_stars(Some(2.695)).unwrap()), "2.70");
    }
}

#[cfg(test)]
mod job_tests {
    use super::*;
    use crate::{OpenSource, Preferences};
    use dawsu_test_support::Scratch;
    use std::sync::atomic::Ordering::SeqCst;

    fn map(version: &str, times: &[u32]) -> String {
        let objects: String = times.iter().map(|t| format!("256,192,{t},1,0,0:0:0:0:\n")).collect();
        format!(
            "osu file format v14\n[General]\nMode:0\nSampleSet:Normal\n[Metadata]\nVersion:{version}\nCreator:m\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n{objects}"
        )
    }

    fn write_diff(folder: &Path, version: &str, times: &[u32]) -> PathBuf {
        let path = folder.join(format!("Artist - Song (m) [{version}].osu"));
        std::fs::write(&path, map(version, times)).unwrap();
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

    /// Polls until no job runs and no refresh is pending.
    fn settle(app: &mut Application) {
        poll_until(app, "the overview to settle", |a| {
            let st = &a.jobs.async_jobs.mapset_overview;
            st.job.is_none() && !st.rerun_requested && st.seen_open == a.doc_session.document.as_ref().map(|d| d.path.clone())
        });
    }

    fn open(app: &mut Application, path: &Path) {
        app.open_now(OpenSource::Map(path.to_path_buf()));
        poll_until(app, "the open", |a| !a.jobs.busy);
    }

    fn row(app: &Application, version: &str) -> DiffSummary {
        app.mapset_overview().rows.iter().find(|r| r.version == version).cloned().unwrap_or_else(|| panic!("no row {version}"))
    }

    fn order(app: &Application) -> Vec<String> {
        app.mapset_overview().rows.iter().map(|r| r.version.clone()).collect()
    }

    fn trigger(app: &mut Application) {
        app.jobs.async_jobs.mapset_overview.rerun_requested = true;
    }

    /// Holds every job after it read its rows; `held` counts the jobs that got there.
    fn hold(app: &mut Application) {
        app.jobs.async_jobs.mapset_overview.permits.store(0, SeqCst);
        app.jobs.async_jobs.mapset_overview.held.store(0, SeqCst);
    }

    fn set_open_volume(app: &mut Application, volume: i32) {
        app.doc_session
            .document
            .as_mut()
            .unwrap()
            .composer
            .history
            .apply("Volume", true, |hits| {
                hits.set_volume(dawsu_hitsounding::MomentId(0), volume);
                Ok::<_, ()>(())
            })
            .unwrap();
    }

    struct Set {
        scratch: Scratch,
        folder: PathBuf,
        app: Application,
    }

    /// A mapset in `Songs/Set` with `diffs` (version, hit times); the first one is opened and the
    /// panel is visible.
    fn set(name: &str, diffs: &[(&str, &[u32])]) -> Set {
        let scratch = Scratch::new(name);
        let folder = scratch.path("Songs/Set");
        std::fs::create_dir_all(&folder).unwrap();
        let paths: Vec<PathBuf> = diffs.iter().map(|(v, t)| write_diff(&folder, v, t)).collect();
        let mut app = Application::create(Preferences::default(), false, None, None, false, scratch.path("data"));
        open(&mut app, &paths[0]);
        app.request_mapset_overview(true, None);
        settle(&mut app);
        Set { scratch, folder, app }
    }

    /// R-OVX-REGIONS: each hit carries its lane slots, and a row's lane count is the editor's
    /// lane count (the scene rows with hits, as the Objects overview strip counts them).
    #[test]
    fn hits_carry_lane_slots_and_the_lane_count_matches_the_editor() {
        // Normal, whistle, finish, clap: four lanes, each first heard at its own time.
        let objects: String = [(1000, 0), (1500, 2), (2000, 4), (2500, 8), (3000, 2)]
            .iter()
            .map(|(t, h)| {
                format!(
                    "256,192,{t},1,{h},0:0:0:0:
"
                )
            })
            .collect();
        let text = map("Hard", &[]) + &objects;
        let scratch = Scratch::new("overview-lanes");
        let folder = scratch.path("Songs/Set");
        std::fs::create_dir_all(&folder).unwrap();
        let hard = folder.join("Artist - Song (m) [Hard].osu");
        std::fs::write(&hard, &text).unwrap();
        std::fs::write(folder.join("Artist - Song (m) [Easy].osu"), text.replace("Version:Hard", "Version:Easy")).unwrap();
        let mut app = Application::create(Preferences::default(), false, None, None, false, scratch.path("data"));
        open(&mut app, &hard);
        app.request_mapset_overview(true, None);
        settle(&mut app);
        let scene = crate::view::snapshot_view(&app, true).scene.unwrap();
        let mut editor_rows: Vec<usize> = Vec::new();
        for (_, _, hits) in scene.moments.hits_by_time() {
            for hit in hits {
                if !editor_rows.contains(&hit.row) {
                    editor_rows.push(hit.row);
                }
            }
        }
        assert_eq!(editor_rows.len(), 4, "the fixture has four lanes with hits");
        for version in ["Hard", "Easy"] {
            let row = row(&app, version);
            assert_eq!(row.lane_count(), editor_rows.len(), "{version}: lane count");
            let mut hits = row.hits.clone();
            hits.sort_by(|a, b| a.0.total_cmp(&b.0));
            let masks: Vec<u64> = hits.iter().map(|h| h.2).collect();
            // Slot 0 (hitnormal) on every hit; whistle is slot 1, finish 2, clap 3.
            assert_eq!(masks, vec![0b0001, 0b0011, 0b0101, 0b1001, 0b0011], "{version}: lane slots");
        }
    }

    #[test]
    fn hidden_panel_runs_no_job() {
        let scratch = Scratch::new("overview-hidden");
        let folder = scratch.path("Set");
        std::fs::create_dir_all(&folder).unwrap();
        let hard = write_diff(&folder, "Hard", &[1000]);
        write_diff(&folder, "Easy", &[1000]);
        let mut app = Application::create(Preferences::default(), false, None, None, false, scratch.path("data"));
        open(&mut app, &hard);
        for _ in 0..20 {
            app.request_mapset_overview(false, None);
            app.poll();
            assert!(!app.mapset_overview_in_flight());
        }
        assert!(app.mapset_overview().rows.iter().all(|r| r.source == RowSource::Memory));
        app.request_mapset_overview(true, None);
        settle(&mut app);
        assert_eq!(row(&app, "Easy").source, RowSource::Disk, "showing the panel runs the pending refresh");
    }

    #[test]
    fn job_reuses_unchanged_rows() {
        let mut s = set("overview-reuse", &[("Hard", &[1000]), ("Easy", &[1000]), ("Normal", &[1000, 2000])]);
        let before = (row(&s.app, "Easy"), row(&s.app, "Normal"));
        assert_eq!(before.0.source, RowSource::Disk);
        assert_eq!(row(&s.app, "Hard").source, RowSource::Memory);
        trigger(&mut s.app);
        settle(&mut s.app);
        assert_eq!((row(&s.app, "Easy"), row(&s.app, "Normal")), before);
    }

    #[test]
    fn external_edit_of_sibling_refreshes_only_its_row() {
        let mut s = set("overview-external", &[("Hard", &[1000]), ("Easy", &[1000]), ("Normal", &[1000])]);
        let (easy, normal) = (row(&s.app, "Easy"), row(&s.app, "Normal"));
        std::thread::sleep(Duration::from_millis(40));
        write_diff(&s.folder, "Easy", &[1000, 2000]);
        s.app.doc_session.osu_watch.set_timings(Duration::ZERO, Duration::ZERO);
        poll_until(&mut s.app, "the edited sibling", |a| row(a, "Easy").hits.len() == 2);
        settle(&mut s.app);
        assert!(row(&s.app, "Easy").revision > easy.revision);
        assert_eq!(row(&s.app, "Normal"), normal);
    }

    #[test]
    fn unreadable_diff_gives_problem_row() {
        let scratch = Scratch::new("overview-unreadable");
        let folder = scratch.path("Set");
        std::fs::create_dir_all(&folder).unwrap();
        let hard = write_diff(&folder, "Hard", &[1000]);
        std::fs::write(folder.join("Broken.osu"), b"not a map").unwrap();
        let mut app = Application::create(Preferences::default(), false, None, None, false, scratch.path("data"));
        open(&mut app, &hard);
        app.request_mapset_overview(true, None);
        settle(&mut app);
        let broken = row(&app, "Broken");
        assert!(matches!(broken.status, RowStatus::Unreadable { .. }), "{:?}", broken.status);
        assert_eq!(order(&app).last().map(String::as_str), Some("Broken"), "problem rows sort last");
    }

    #[test]
    fn transient_read_failure_keeps_previous_row() {
        let mut s = set("overview-transient", &[("Hard", &[1000]), ("Easy", &[1000])]);
        let good = row(&s.app, "Easy");
        std::thread::sleep(Duration::from_millis(40));
        std::fs::write(s.folder.join("Artist - Song (m) [Easy].osu"), b"half-written garbage").unwrap();
        trigger(&mut s.app);
        settle(&mut s.app);
        let easy = row(&s.app, "Easy");
        assert!(easy.stale);
        assert_eq!((easy.status, easy.hits, easy.stamp), (RowStatus::Ready, good.hits.clone(), good.stamp));
        // The next good read replaces it.
        std::thread::sleep(Duration::from_millis(40));
        write_diff(&s.folder, "Easy", &[1000, 2000]);
        trigger(&mut s.app);
        settle(&mut s.app);
        let easy = row(&s.app, "Easy");
        assert!(!easy.stale);
        assert_eq!(easy.hits.len(), 2);
    }

    #[test]
    fn stale_job_is_dropped_when_another_map_opens() {
        let mut s = set("overview-stale-job", &[("Hard", &[1000]), ("Easy", &[1000])]);
        let other = s.scratch.path("Songs/Other");
        std::fs::create_dir_all(&other).unwrap();
        let insane = write_diff(&other, "Insane", &[1000]);
        write_diff(&other, "Extra", &[1000]);
        hold(&mut s.app);
        trigger(&mut s.app);
        poll_until(&mut s.app, "the held job", |a| a.jobs.async_jobs.mapset_overview.held.load(SeqCst) == 1);
        open(&mut s.app, &insane);
        poll_until(&mut s.app, "the new job", |a| a.jobs.async_jobs.mapset_overview.held.load(SeqCst) == 2);
        assert!(s.app.mapset_overview().folder.ends_with("Other"));
        assert_eq!(order(&s.app), ["Insane"]);
        s.app.jobs.async_jobs.mapset_overview.permits.store(usize::MAX, SeqCst);
        settle(&mut s.app);
        let mut versions = order(&s.app);
        versions.sort();
        assert_eq!(versions, ["Extra", "Insane"]);
        assert!(s.app.mapset_overview().folder.ends_with("Other"));
    }

    #[test]
    fn trigger_during_inflight_job_reruns() {
        let mut s = set("overview-rerun", &[("Hard", &[1000]), ("Easy", &[1000])]);
        hold(&mut s.app);
        trigger(&mut s.app);
        poll_until(&mut s.app, "the held job", |a| a.jobs.async_jobs.mapset_overview.held.load(SeqCst) == 1);
        // The job has read Easy already; this edit lands while it is in flight.
        std::thread::sleep(Duration::from_millis(40));
        write_diff(&s.folder, "Easy", &[1000, 2000]);
        s.app.doc_session.osu_watch.set_timings(Duration::ZERO, Duration::ZERO);
        poll_until(&mut s.app, "the sibling trigger", |a| a.jobs.async_jobs.mapset_overview.rerun_requested);
        assert!(s.app.mapset_overview_in_flight());
        s.app.jobs.async_jobs.mapset_overview.permits.store(usize::MAX, SeqCst);
        settle(&mut s.app);
        assert_eq!(row(&s.app, "Easy").hits.len(), 2);
    }

    #[test]
    fn save_does_not_drop_inflight_refresh() {
        let mut s = set("overview-save-inflight", &[("Hard", &[1000]), ("Easy", &[1000])]);
        std::thread::sleep(Duration::from_millis(40));
        write_diff(&s.folder, "Easy", &[1000, 2000]);
        hold(&mut s.app);
        trigger(&mut s.app);
        poll_until(&mut s.app, "the held job", |a| a.jobs.async_jobs.mapset_overview.held.load(SeqCst) == 1);
        set_open_volume(&mut s.app, 40);
        let generation = s.app.doc_session.document_generation;
        s.app.save();
        poll_until(&mut s.app, "the save", |a| !a.jobs.busy);
        assert!(s.app.doc_session.document_generation > generation, "{:?}", s.app.shell.error);
        assert!(s.app.jobs.async_jobs.mapset_overview.rerun_requested);
        // Only the first job may publish; the rerun the save asked for stays held.
        s.app.jobs.async_jobs.mapset_overview.permits.store(1, SeqCst);
        poll_until(&mut s.app, "the rerun", |a| a.jobs.async_jobs.mapset_overview.held.load(SeqCst) == 2);
        assert_eq!(row(&s.app, "Easy").hits.len(), 2, "the in-flight result was kept");
        s.app.jobs.async_jobs.mapset_overview.permits.store(usize::MAX, SeqCst);
        settle(&mut s.app);
    }

    #[test]
    fn worker_never_overwrites_open_row() {
        let mut s = set("overview-open-row", &[("Hard", &[1000]), ("Easy", &[1000])]);
        s.app.jobs.async_jobs.mapset_overview.debounce = Duration::ZERO;
        set_open_volume(&mut s.app, 30);
        poll_until(&mut s.app, "the open row", |a| row(a, "Hard").hits[0].1 == 30);
        trigger(&mut s.app);
        settle(&mut s.app);
        let hard = row(&s.app, "Hard");
        assert_eq!((hard.source, hard.hits[0].1), (RowSource::Memory, 30));
        assert_eq!(s.app.mapset_overview().rows.iter().filter(|r| r.version == "Hard").count(), 1);
        // A job that read Easy from disk while Hard was open must not replace Easy's open row.
        hold(&mut s.app);
        trigger(&mut s.app);
        poll_until(&mut s.app, "the held job", |a| a.jobs.async_jobs.mapset_overview.held.load(SeqCst) == 1);
        s.app.request_open(s.folder.join("Artist - Song (m) [Easy].osu"));
        s.app.discard_and_open();
        poll_until(&mut s.app, "the switch", |a| !a.jobs.busy && row(a, "Easy").source == RowSource::Memory);
        s.app.jobs.async_jobs.mapset_overview.permits.store(usize::MAX, SeqCst);
        settle(&mut s.app);
        assert_eq!(row(&s.app, "Easy").source, RowSource::Memory);
        assert_eq!(s.app.mapset_overview().rows.iter().filter(|r| r.version == "Easy").count(), 1);
    }

    #[test]
    fn discarded_edits_never_show_in_sibling_row() {
        let mut s = set("overview-discard", &[("Hard", &[1000]), ("Easy", &[1000])]);
        s.app.jobs.async_jobs.mapset_overview.debounce = Duration::ZERO;
        set_open_volume(&mut s.app, 30);
        poll_until(&mut s.app, "the open row", |a| row(a, "Hard").hits[0].1 == 30);
        let easy = s.folder.join("Artist - Song (m) [Easy].osu");
        s.app.request_open(easy);
        s.app.discard_and_open();
        poll_until(&mut s.app, "the open", |a| !a.jobs.busy);
        poll_until(&mut s.app, "the switch", |a| row(a, "Easy").source == RowSource::Memory);
        assert!(s.app.mapset_overview().rows.iter().all(|r| r.version != "Hard" || r.hits[0].1 != 30));
        settle(&mut s.app);
        let hard = row(&s.app, "Hard");
        assert_eq!((hard.source, hard.hits[0].1), (RowSource::Disk, 100));
    }

    #[test]
    fn editing_open_diff_updates_its_row_after_debounce() {
        let mut s = set("overview-debounce", &[("Hard", &[1000]), ("Easy", &[1000])]);
        let before = row(&s.app, "Hard");
        set_open_volume(&mut s.app, 30);
        s.app.poll();
        s.app.poll();
        assert_eq!(row(&s.app, "Hard"), before, "no rebuild inside the debounce");
        std::thread::sleep(OPEN_ROW_DEBOUNCE + Duration::from_millis(50));
        s.app.poll();
        let hard = row(&s.app, "Hard");
        assert_eq!(hard.hits[0].1, 30);
        assert!(hard.revision > before.revision);
    }

    #[test]
    fn refresh_keeps_star_order() {
        let mut s = set("overview-stars", &[("Hard", &[1000]), ("Easy", &[1000, 2000, 3000]), ("Normal", &[1000, 2000])]);
        assert_eq!(order(&s.app), ["Easy", "Normal", "Hard"], "unrated rows go by hit count");
        let stars: HashMap<PathBuf, f64> = [("Hard", 5.0), ("Normal", 3.0), ("Easy", 1.5)].into_iter().map(|(v, sr)| (row(&s.app, v).path, sr)).collect();
        s.app.set_mapset_overview_stars(stars);
        assert_eq!(order(&s.app), ["Hard", "Normal", "Easy"]);
        trigger(&mut s.app);
        settle(&mut s.app);
        assert_eq!(order(&s.app), ["Hard", "Normal", "Easy"]);
        assert_eq!(s.app.mapset_overview().stars.len(), 3);
    }

    #[test]
    fn no_osu_db_skips_index_build() {
        let mut s = set("overview-no-osu-db", &[("Hard", &[1000]), ("Easy", &[1000])]);
        s.app.shell.preferences.songs_folder = s.scratch.path("Songs");
        let cache_root = s.scratch.path("songs-cache");
        s.app.request_mapset_overview(true, Some(SongsIndexCache::new(cache_root.clone())));
        trigger(&mut s.app);
        settle(&mut s.app);
        assert!(!cache_root.exists(), "no osu!.db: the Songs index is never built");
        assert!(s.app.mapset_overview().stars.is_empty());
    }

    /// A minimal osu!.db (format 20211103, osu! mode stars only): one entry per
    /// `(folder, .osu file name, stars)`. Layout as in dawsu-songs' synthetic osu!.db tests.
    fn osu_db(maps: &[(&str, &str, f64)]) -> Vec<u8> {
        fn string(out: &mut Vec<u8>, s: &str) {
            out.push(0x0b);
            out.push(u8::try_from(s.len()).expect("short test string"));
            out.extend_from_slice(s.as_bytes());
        }
        let mut out = Vec::new();
        out.extend_from_slice(&20211103i32.to_le_bytes());
        out.extend_from_slice(&1i32.to_le_bytes()); // folder count
        out.push(1); // account unlocked
        out.extend_from_slice(&0i64.to_le_bytes()); // unlock date
        string(&mut out, "player");
        out.extend_from_slice(&i32::try_from(maps.len()).unwrap().to_le_bytes());
        for (i, (folder, file, stars)) in maps.iter().enumerate() {
            for s in ["Artist", "Artist", "Song", "Song", "m", "diff", "audio.mp3", "md5", file] {
                string(&mut out, s);
            }
            out.push(0); // ranked status
            out.extend_from_slice(&[0u8; 6]); // circle, slider, spinner counts
            out.extend_from_slice(&0i64.to_le_bytes()); // last modified
            out.extend_from_slice(&[0u8; 16]); // AR, CS, HP, OD (f32)
            out.extend_from_slice(&1.4f64.to_le_bytes()); // slider velocity
            out.extend_from_slice(&1i32.to_le_bytes()); // osu! mode: one (mods, stars) pair
            out.push(0x08);
            out.extend_from_slice(&0i32.to_le_bytes());
            out.push(0x0d);
            out.extend_from_slice(&stars.to_le_bytes());
            out.extend_from_slice(&[0u8; 12]); // taiko, catch, mania: no stars
            out.extend_from_slice(&[0u8; 12]); // drain, total, preview
            out.extend_from_slice(&1i32.to_le_bytes()); // one timing point, zeroed
            out.extend_from_slice(&[0u8; 17]);
            out.extend_from_slice(&(100 + i32::try_from(i).unwrap()).to_le_bytes()); // beatmap id
            out.extend_from_slice(&1i32.to_le_bytes()); // set id
            out.extend_from_slice(&0i32.to_le_bytes()); // thread id
            out.extend_from_slice(&[9u8; 4]); // grades
            out.extend_from_slice(&[0u8; 6]); // local offset, stack leniency
            out.push(0); // mode
            string(&mut out, "source");
            string(&mut out, "tags");
            out.extend_from_slice(&0i16.to_le_bytes()); // online offset
            out.push(0x00); // title font
            out.push(1); // unplayed
            out.extend_from_slice(&0i64.to_le_bytes()); // last played
            out.push(0); // osz2
            string(&mut out, folder);
            out.extend_from_slice(&[0u8; 18]);
        }
        out
    }

    #[test]
    fn stars_from_osu_db_arrive_and_only_unseen_paths_are_looked_up() {
        let mut s = set("overview-stars-db", &[("Hard", &[1000]), ("Easy", &[1000, 2000])]);
        let files = ["Artist - Song (m) [Hard].osu", "Artist - Song (m) [Easy].osu"];
        std::fs::write(s.scratch.path("osu!.db"), osu_db(&[("Set", files[0], 5.25), ("Set", files[1], 2.0)])).unwrap();
        s.app.shell.preferences.songs_folder = s.scratch.path("Songs");
        let songs = SongsIndexCache::new(s.scratch.path("songs-cache"));
        s.app.request_mapset_overview(true, Some(songs.clone()));
        trigger(&mut s.app);
        poll_until(&mut s.app, "the star ratings", |a| a.mapset_overview().stars.len() == 2);
        settle(&mut s.app);
        let stars_of = |app: &Application, v: &str| app.mapset_overview().stars.get(&row(app, v).path).copied();
        assert_eq!((stars_of(&s.app, "Hard"), stars_of(&s.app, "Easy")), (Some(Some(5.25)), Some(Some(2.0))));
        assert_eq!(order(&s.app), ["Hard", "Easy"], "rated rows sort by star rating");
        // A known path is never looked up again: a rating set meanwhile survives the refresh,
        // and only the new difficulty is looked up (osu!.db does not list it: unrated).
        let hard = row(&s.app, "Hard").path;
        s.app.set_mapset_overview_stars(HashMap::from([(hard.clone(), 1.0)]));
        write_diff(&s.folder, "Normal", &[1000]);
        trigger(&mut s.app);
        poll_until(&mut s.app, "the new difficulty's lookup", |a| {
            a.mapset_overview().rows.iter().any(|r| r.version == "Normal" && a.mapset_overview().stars.contains_key(&r.path))
        });
        settle(&mut s.app);
        let normal = row(&s.app, "Normal").path;
        let ov = s.app.mapset_overview();
        assert_eq!((ov.stars.len(), ov.stars[&hard], ov.stars[&normal]), (3, Some(1.0), None));
    }
}

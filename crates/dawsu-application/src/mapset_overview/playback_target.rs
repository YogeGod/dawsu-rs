//! Which difficulty playback plays (P3-04 S3a): the open difficulty, or one soloed with `S` on a
//! Mapset overview row. A closed difficulty is read from its saved `.osu` by a background listen
//! job; reading it is read-only and nothing here places or edits a hit (osu! Ranking Criteria).
//! Plan `docs/plans/2026-12-04-p3-04-audition-sections.md` § 3.1 and § 8 (MJ2, MJ3, MJ4, m4, m5).

use super::{DiffSummary, RowStatus};
use crate::app_playback::cue_schedule::build_cues;
use crate::pending::Pending;
use crate::{Application, Document, drum_vst};
use dawsu_audio::{AudioClip, ScheduledSound};
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::{Hitsounds, LaneSource};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// The difficulty whose cues playback loads.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum PlaybackTarget {
    /// The open difficulty, from memory (unsaved edits are heard).
    #[default]
    Open,
    /// The difficulty at this row path. When it is the open path, cues still come from memory.
    Soloed(PathBuf),
}

/// What the "Listening to" label shows: the difficulty heard now, and whether another one loads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListeningTo {
    pub path: PathBuf,
    pub version: String,
    /// A solo was asked for and its cues are not ready yet; the previous target still plays.
    pub loading: bool,
}

/// The cues of one closed difficulty, read from its saved `.osu`. The clip map is
/// self-contained: it never depends on `Application::samples` after the job started.
pub(crate) struct ClosedDiffCues {
    pub(crate) path: PathBuf,
    /// The row revision the job was started for.
    pub(crate) row_revision: u64,
    pub(crate) hitsounds: Hitsounds,
    pub(crate) clips: HashMap<SampleIdentity, Arc<AudioClip>>,
    pub(crate) warnings: Vec<String>,
    /// How long the listen job took (read and decode).
    pub(crate) elapsed: Duration,
}

struct ListenDone {
    generation: u64,
    result: Result<ClosedDiffCues, String>,
}

/// The playback target state (one field of `OverviewJobs`).
#[derive(Default)]
pub(crate) struct PlaybackState {
    /// The solo asked for (`None`: the open difficulty).
    pub(crate) requested: Option<PathBuf>,
    /// The target whose cues are loaded. It changes only when the requested job delivers, when the
    /// requested target is the open difficulty, or when the applied closed difficulty becomes
    /// invalid (MJ3).
    pub(crate) applied: PlaybackTarget,
    pub(crate) closed: Option<ClosedDiffCues>,
    /// The in-flight listen job. A worker that stops or panics drops its sender (`Disconnected`),
    /// so this never wedges.
    job: Option<mpsc::Receiver<ListenDone>>,
    pub(crate) job_generation: u64,
    pub(crate) job_row_revision: u64,
    cancel: Arc<AtomicBool>,
    /// An Export target preview plays its own cues; P3-04 reloads leave it alone (set by S3b).
    pub(crate) export_preview: bool,
    /// Test gate: while set, a listen job waits before it reads anything.
    #[cfg(test)]
    pub(crate) hold: Arc<AtomicBool>,
    /// Test count: listen jobs started.
    #[cfg(test)]
    pub(crate) jobs_started: usize,
}

impl PlaybackState {
    pub(crate) fn job_running(&self) -> bool {
        self.job.is_some()
    }

    /// Cancels the in-flight job; a late delivery is dropped by the generation check.
    fn cancel_job(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        self.job = None;
        self.job_generation += 1;
    }

    fn applied_path(&self) -> Option<&Path> {
        match &self.applied {
            PlaybackTarget::Open => None,
            PlaybackTarget::Soloed(p) => Some(p),
        }
    }
}

/// The comparison key of a path: `\\?\` stripped, and on Windows `/` as `\` and case-insensitive.
/// Pure: never touches the file system.
pub(crate) fn path_key(path: &Path) -> String {
    let shown = dawsu_foundation::display_path(path);
    if cfg!(windows) { shown.replace('/', "\\").to_lowercase() } else { shown }
}

pub(crate) fn same_path(a: &Path, b: &Path) -> bool {
    path_key(a) == path_key(b)
}

/// The target playback plays. Pure: changes nothing (MJ2).
/// - Keysounds mode or a hidden overview gives `Open`.
/// - A solo on the open difficulty, or on a `Ready` row, gives `Soloed(path)`.
/// - A solo on a missing or non-`Ready` row gives `Open`.
pub fn resolve_target(
    rows: &[DiffSummary],
    open: Option<&Path>,
    requested: Option<&Path>,
    keys_mode: bool,
    visible: bool,
) -> PlaybackTarget {
    let Some(requested) = requested.filter(|_| !keys_mode && visible) else {
        return PlaybackTarget::Open;
    };
    if let Some(open) = open.filter(|o| same_path(o, requested)) {
        return PlaybackTarget::Soloed(open.to_path_buf());
    }
    match rows.iter().find(|r| same_path(&r.path, requested)) {
        Some(row) if row.status == RowStatus::Ready => PlaybackTarget::Soloed(row.path.clone()),
        _ => PlaybackTarget::Open,
    }
}

/// Why a solo on `path` is refused.
fn solo_refusal(rows: &[DiffSummary], path: &Path, keys_mode: bool, visible: bool) -> String {
    if keys_mode {
        return "A difficulty can't be soloed in Keysounds mode".into();
    }
    if !visible {
        return "Show the Mapset overview to solo a difficulty".into();
    }
    let Some(row) = rows.iter().find(|r| same_path(&r.path, path)) else {
        return format!("{} is not a difficulty of this mapset", dawsu_foundation::display_path(path));
    };
    match &row.status {
        RowStatus::UnsupportedMode { mode } => {
            let name = match mode {
                1 => "osu!taiko",
                2 => "osu!catch",
                3 => "osu!mania",
                _ => "this mode's",
            };
            format!("{} can't be played: {name} difficulties are not supported", row.version)
        }
        RowStatus::Unreadable { msg } => format!("{} can't be played: {msg}", row.version),
        RowStatus::Ready => format!("{} can't be played", row.version),
    }
}

impl Application {
    /// The solo asked for on the overview (`None`: the open difficulty plays).
    pub fn overview_solo(&self) -> Option<&Path> {
        self.async_jobs.mapset_overview.playback.requested.as_deref()
    }

    /// The target whose cues are loaded now.
    pub fn playback_target(&self) -> PlaybackTarget {
        self.async_jobs.mapset_overview.playback.applied.clone()
    }

    /// How long the last delivered listen job took to read and decode its difficulty.
    pub fn overview_listen_job_time(&self) -> Option<Duration> {
        self.async_jobs.mapset_overview.playback.closed.as_ref().map(|c| c.elapsed)
    }

    /// `None` when the open difficulty is both heard and asked for; otherwise the difficulty heard
    /// now, with `loading` while another solo's cues are read.
    pub fn listening_to(&self) -> Option<ListeningTo> {
        let open = self.document.as_ref().map(|d| d.path.as_path());
        let st = &self.async_jobs.mapset_overview;
        let pb = &st.playback;
        let applied = pb.applied_path();
        let requested = pb.requested.as_deref();
        let means_open = |p: Option<&Path>| p.is_none_or(|p| open.is_some_and(|o| same_path(o, p)));
        if means_open(applied) && means_open(requested) {
            return None;
        }
        let path = applied.or(open)?.to_path_buf();
        let loading = match (applied, requested) {
            (None, None) => false,
            (Some(a), Some(r)) => !same_path(a, r),
            _ => true,
        };
        let version = st
            .overview
            .rows
            .iter()
            .find(|r| same_path(&r.path, &path))
            .map(|r| r.version.clone())
            .unwrap_or_else(|| path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
        Some(ListeningTo { path, version, loading })
    }

    /// Solos the difficulty at `path` (`None`: back to the open difficulty). Refuses a path that
    /// is not a `Ready` row before any read (m5). A closed difficulty loads in a background job;
    /// the previous target plays until its cues are ready.
    pub fn set_overview_solo(&mut self, path: Option<PathBuf>) -> Result<(), String> {
        let open = self.document.as_ref().map(|d| d.path.clone());
        let keys_mode = self.keysounds_playback;
        let st = &self.async_jobs.mapset_overview;
        let target = match &path {
            None => PlaybackTarget::Open,
            Some(p) => match resolve_target(&st.overview.rows, open.as_deref(), Some(p), keys_mode, st.visible) {
                PlaybackTarget::Open => return Err(solo_refusal(&st.overview.rows, p, keys_mode, st.visible)),
                target => target,
            },
        };
        let row_revision = match &target {
            PlaybackTarget::Soloed(p) => st.overview.rows.iter().find(|r| same_path(&r.path, p)).map_or(0, |r| r.revision),
            PlaybackTarget::Open => 0,
        };
        let pb = &mut self.async_jobs.mapset_overview.playback;
        if let (PlaybackTarget::Soloed(p), Some(r)) = (&target, pb.requested.as_deref())
            && pb.job.is_some()
            && same_path(p, r)
            && pb.job_row_revision == row_revision
        {
            return Ok(()); // this solo is already loading
        }
        pb.cancel_job();
        match target {
            PlaybackTarget::Open => {
                pb.requested = None;
                pb.applied = PlaybackTarget::Open;
            }
            PlaybackTarget::Soloed(p) => {
                pb.requested = Some(p.clone());
                let is_open = open.as_deref().is_some_and(|o| same_path(o, &p));
                let cached = pb.closed.as_ref().is_some_and(|c| same_path(&c.path, &p) && c.row_revision == row_revision);
                if is_open || cached {
                    pb.applied = PlaybackTarget::Soloed(p);
                } else {
                    self.start_listen_job(p, row_revision);
                }
            }
        }
        self.bump_view_revision();
        if !self.async_jobs.mapset_overview.playback.export_preview {
            self.sync_audio();
        }
        Ok(())
    }

    /// Starts the listen job for the closed difficulty at `path`. All file reads and decodes run
    /// on the worker; it never writes `self.samples` and never sets `busy`.
    fn start_listen_job(&mut self, path: PathBuf, row_revision: u64) {
        // An identity the open document's pending files override is not reused (m4): the closed
        // difficulty plays the saved file.
        let overridden: HashSet<SampleIdentity> = self
            .document
            .iter()
            .flat_map(|d| {
                d.composer
                    .hitsounds()
                    .lanes()
                    .iter()
                    .filter(|l| matches!(&l.source, LaneSource::File(n) if d.pending.get(n.as_str()).is_some()))
                    .map(|l| l.plays_as())
            })
            .collect();
        let open_clips = self.samples.clone();
        let defaults = self.preferences.default_samples.clone();
        let pb = &mut self.async_jobs.mapset_overview.playback;
        let cancel = Arc::new(AtomicBool::new(false));
        pb.cancel = cancel.clone();
        pb.job_row_revision = row_revision;
        let generation = pb.job_generation;
        let (send, recv) = mpsc::channel();
        pb.job = Some(recv);
        #[cfg(test)]
        let hold = pb.hold.clone();
        #[cfg(test)]
        {
            pb.jobs_started += 1;
        }
        std::thread::spawn(move || {
            #[cfg(test)]
            while hold.load(Ordering::SeqCst) && !cancel.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(1));
            }
            let input = ListenInput { path, row_revision, open_clips, overridden, defaults };
            if let Some(result) = read_closed(&input, &cancel) {
                let _ = send.send(ListenDone { generation, result });
            }
        });
    }

    /// Delivers a finished listen job (called from `poll_mapset_overview`).
    pub(crate) fn poll_overview_listen(&mut self) {
        let pb = &mut self.async_jobs.mapset_overview.playback;
        let Some(recv) = &pb.job else { return };
        let done = match recv.try_recv() {
            Ok(done) => done,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                // The worker stopped without a result: stop loading, keep what plays.
                pb.job = None;
                pb.requested = pb.applied_path().map(Path::to_path_buf);
                self.bump_view_revision();
                return;
            }
        };
        pb.job = None;
        if done.generation != pb.job_generation {
            return;
        }
        match done.result {
            Ok(closed) => {
                let warnings = closed.warnings.clone();
                pb.applied = PlaybackTarget::Soloed(closed.path.clone());
                pb.closed = Some(closed);
                for w in warnings {
                    self.warnings.push(w);
                }
            }
            Err(e) => {
                let name = pb.requested.as_deref().map(dawsu_foundation::display_path).unwrap_or_default();
                pb.requested = pb.applied_path().map(Path::to_path_buf);
                self.warnings.push(format!("{name} can't be played: {e}"));
            }
        }
        self.bump_view_revision();
        if !self.async_jobs.mapset_overview.playback.export_preview {
            self.sync_audio();
        }
    }

    /// The audio and drum VST MIDI cues of the applied target (MJ3, MJ4): the open difficulty's
    /// hits, listen mutes and samples, or the closed difficulty's own hits and clips.
    pub(crate) fn playback_cues(&self, d: &Document) -> (Vec<ScheduledSound>, Vec<drum_vst::DrumMidiCue>) {
        let st = &self.async_jobs.mapset_overview;
        let pb = &st.playback;
        debug_assert!(
            pb.applied_path().is_none_or(|p| same_path(p, &d.path)
                || pb.closed.as_ref().is_some_and(|c| same_path(&c.path, p))),
            "a soloed closed difficulty must have its cues"
        );
        // From `applied` only (MJ3): a soloed row briefly missing from the rows keeps playing.
        if !self.keysounds_playback
            && st.visible
            && let Some(p) = pb.applied_path()
            && !same_path(p, &d.path)
            && let Some(c) = pb.closed.as_ref().filter(|c| same_path(&c.path, p))
        {
            return build_cues(self, &c.hitsounds, &[], |id| self.listen_clip(&c.hitsounds, &c.clips, id).cloned());
        }
        self.scheduled_audio_and_midi(d)
    }
}

/// The solo lifecycle (P3-04 S3b, plan § 8.1 MJ1 and MJ2, § 8.2 items 11 and 17): when a solo
/// clears, when a soloed difficulty is read again, and the Export target preview guard.
impl Application {
    /// An Export target preview plays its own cues (test seam for native tests).
    #[doc(hidden)]
    pub fn overview_export_preview(&self) -> bool {
        self.async_jobs.mapset_overview.playback.export_preview
    }

    /// P3-04's own reloads leave an Export target preview alone (MJ1).
    fn resync_overview_playback(&mut self) {
        if !self.async_jobs.mapset_overview.playback.export_preview {
            self.sync_audio();
        }
    }

    /// Back to the open difficulty: the solo, the listen job and the cached closed cues go.
    /// A no-op when nothing is requested, applied, cached or loading (the hide hook runs every
    /// frame while the panel is hidden). `reason` is shown as a warning.
    pub(crate) fn clear_overview_solo(&mut self, reason: Option<String>) {
        let pb = &mut self.async_jobs.mapset_overview.playback;
        if pb.requested.is_none() && pb.applied == PlaybackTarget::Open && pb.closed.is_none() && pb.job.is_none() {
            return;
        }
        pb.cancel_job();
        pb.requested = None;
        pb.applied = PlaybackTarget::Open;
        pb.closed = None;
        if let Some(reason) = reason {
            self.warnings.push(reason);
        }
        self.bump_view_revision();
        self.resync_overview_playback();
    }

    /// Before an opened map replaces the document: a soloed difficulty that stops being the open
    /// one and has no closed cues (or lies in another folder) falls back to `Open`, so the open's
    /// own resync never meets a soloed closed difficulty without cues (MJ3). The cues are the same.
    pub(super) fn overview_solo_before_open(&mut self, result: &crate::JobResult) {
        let crate::JobResult::Open(_, _, _, Ok(loaded)) = result else { return };
        let next = &loaded.document.path;
        let pb = &mut self.async_jobs.mapset_overview.playback;
        let PlaybackTarget::Soloed(p) = &pb.applied else { return };
        let cached = pb.closed.as_ref().is_some_and(|c| same_path(&c.path, p));
        let same_folder = p.parent().zip(next.parent()).is_some_and(|(a, b)| same_path(a, b));
        if !same_path(p, next) && (!cached || !same_folder) {
            pb.applied = PlaybackTarget::Open;
            self.bump_view_revision();
        }
    }

    /// The open path changed. `reset` (another folder, or the map closed) clears the solo, the
    /// cache, the listen job and the Export preview flag. In the same folder the solo stays:
    /// a soloed difficulty that is open now plays from memory (`closed` is kept); a soloed one that
    /// was open and has no closed cues plays `Open` until the next publish starts its listen job.
    pub(super) fn overview_playback_follow_open(&mut self, reset: bool) {
        if reset {
            self.async_jobs.mapset_overview.playback.export_preview = false;
            self.clear_overview_solo(None);
            return;
        }
        let open = self.document.as_ref().map(|d| d.path.clone());
        let pb = &mut self.async_jobs.mapset_overview.playback;
        let Some(p) = pb.requested.clone() else { return };
        let changed = if open.as_deref().is_some_and(|o| same_path(o, &p)) {
            let loading = pb.job.is_some();
            if loading {
                pb.cancel_job();
            }
            let applied = pb.applied_path().is_some_and(|a| same_path(a, &p));
            pb.applied = PlaybackTarget::Soloed(p);
            loading || !applied
        } else if pb.applied_path().is_some_and(|a| same_path(a, &p))
            && !pb.closed.as_ref().is_some_and(|c| same_path(&c.path, &p))
        {
            pb.applied = PlaybackTarget::Open;
            true
        } else {
            false
        };
        if changed {
            self.bump_view_revision();
            self.resync_overview_playback();
        }
    }

    /// The publish hook (MJ2), run by `apply_overview_rows` for the current generation only.
    /// `dropped` holds the rows this publish removed. A soloed closed difficulty that is gone
    /// from a completed job's rows (and not the path the job skipped), or is no longer `Ready`,
    /// clears the solo with a reason. A newer row revision starts one re-run; what plays now
    /// keeps playing until it delivers. Stamps are never compared across jobs.
    pub(super) fn overview_solo_after_publish(&mut self, dropped: &HashMap<PathBuf, DiffSummary>) {
        let open = self.document.as_ref().map(|d| d.path.clone());
        let st = &self.async_jobs.mapset_overview;
        let Some(p) = st.playback.requested.clone() else { return };
        if open.as_deref().is_some_and(|o| same_path(o, &p)) {
            return; // the open difficulty plays from memory
        }
        let reason = match st.overview.rows.iter().find(|r| same_path(&r.path, &p)) {
            None if st.job_skipped.as_deref().is_some_and(|s| same_path(s, &p)) => return,
            None => {
                let version = dropped
                    .values()
                    .find(|r| same_path(&r.path, &p))
                    .map(|r| r.version.clone())
                    .unwrap_or_else(|| dawsu_foundation::display_path(&p));
                format!("{version} can't be played: the file is no longer in the mapset folder")
            }
            Some(row) if row.status != RowStatus::Ready => solo_refusal(&st.overview.rows, &p, false, true),
            Some(row) => {
                let pb = &st.playback;
                let loaded = if pb.job.is_some() {
                    Some(pb.job_row_revision)
                } else {
                    pb.closed.as_ref().filter(|c| same_path(&c.path, &p)).map(|c| c.row_revision)
                };
                if row.stale || loaded.is_some_and(|l| row.revision <= l) {
                    return;
                }
                let revision = row.revision;
                self.async_jobs.mapset_overview.playback.cancel_job();
                self.start_listen_job(p, revision);
                self.bump_view_revision();
                return;
            }
        };
        self.clear_overview_solo(Some(reason));
    }

    /// Test seam: asks the overview for a re-run (as a Save or a sibling change does).
    #[cfg(test)]
    pub(crate) fn rerun_mapset_overview(&mut self) {
        self.async_jobs.mapset_overview.rerun_requested = true;
    }
}

struct ListenInput {
    path: PathBuf,
    row_revision: u64,
    open_clips: HashMap<SampleIdentity, Arc<AudioClip>>,
    overridden: HashSet<SampleIdentity>,
    defaults: PathBuf,
}

/// Reads the closed difficulty and builds its self-contained clip map; `None` when cancelled.
fn read_closed(input: &ListenInput, cancel: &AtomicBool) -> Option<Result<ClosedDiffCues, String>> {
    let started = Instant::now();
    let cancelled = || cancel.load(Ordering::Relaxed);
    if cancelled() {
        return None;
    }
    let doc = match Document::read_matching(&input.path, None) {
        Ok(doc) => doc,
        Err(e) => return (!cancelled()).then_some(Err(e)),
    };
    let Some(folder) = doc.path.parent() else { return Some(Err("Missing folder".into())) };
    let defaults_list =
        if input.defaults.is_dir() { crate::pending::sample_folder(&input.defaults) } else { Vec::new() };
    // The saved file only: the open document's pending files are not looked at.
    let saved_only = Pending::default();
    let hitsounds = doc.composer.hitsounds().clone();
    let mut clips = HashMap::new();
    let mut seen = HashSet::new();
    let mut warnings = Vec::new();
    for lane in hitsounds.lanes() {
        if cancelled() {
            return None;
        }
        let id = lane.plays_as();
        if !seen.insert(id.clone()) {
            continue;
        }
        if !input.overridden.contains(&id)
            && let Some(clip) = input.open_clips.get(&id)
        {
            clips.insert(id, clip.clone());
            continue;
        }
        match crate::sample_path(lane, folder, &saved_only, &input.defaults, &defaults_list)
            .and_then(|p| dawsu_audio::decode_with_cancel(&p, &cancelled))
        {
            Ok(clip) => {
                clips.insert(id, clip);
            }
            Err(_) if cancelled() => return None,
            Err(e) => warnings.push(e),
        }
    }
    Some(Ok(ClosedDiffCues {
        path: input.path.clone(),
        row_revision: input.row_revision,
        hitsounds,
        clips,
        warnings,
        elapsed: started.elapsed(),
    }))
}

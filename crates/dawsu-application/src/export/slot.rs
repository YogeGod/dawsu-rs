//! Export preview slot, running worker handle, status projection, and deferred manifest commit.

use super::check::Worker;
use super::unsaved_source::ExportedFrom;
use super::{ExportOptions, PreviewOrigin, hitsound_only, osz};
use crate::{OutputProblem, export_manifest, output};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;

pub struct ExportPreview {
    pub id: u64,
    pub origin: PreviewOrigin,
    pub plan: output::WritePlan,
    pub options: ExportOptions,
    /// The load or Save of the difficulty it was made from. The history version starts
    /// again at every load, so path and version alone cannot tell two loads apart.
    pub(super) generation: u64,
    /// Hitsounding mode when it was made: switching it changes what the source writes.
    pub(super) hs_mode: bool,
    /// The merge settings it was made with: changing them changes what the base difficulty writes.
    pub(super) settings: Option<crate::ExportSettings>,
    /// Whether redundant greenline cleanup was enabled when previewed.
    pub(super) clean_redundant_greenlines: bool,
    /// Files holding only one default sound, left out of `plan` until the mapper chooses
    /// Write the copy for them (`default_copies`).
    pub default_copies: Vec<crate::DefaultCopy>,
    /// The default copies the mapper chose to write, by file name. Empty: all left out.
    pub write_copies: BTreeSet<String>,
    pub(super) held_copies: Vec<crate::mixes::StagedMix>,
    /// What Listen plays for the files the plan writes and the held default copies.
    pub(super) clips: StagedClips,
    /// What the Direct write's clean-up will move out of the mapset, and what an `.osz` leaves out.
    /// Empty when off.
    pub stale_cleanup: export_manifest::StaleCleanupPlan,
    /// Total uncompressed bytes of files in `stale_cleanup` that Direct Export will archive out.
    pub stale_archive_bytes: u64,
}

impl ExportPreview {
    /// The sample files the write puts in the mapset, with the default copies chosen now.
    pub(super) fn written_names(&self) -> impl Iterator<Item = String> + '_ {
        let name = |mix: &crate::mixes::StagedMix| Some(mix.path.file_name()?.to_string_lossy().into_owned());
        let chosen = self.held_copies.iter().filter_map(name).filter(move |name| self.write_copies.contains(name));
        // A failed Hitsound-only write leaves the copies chosen for it in the plan (`put_back`).
        let planned = self.plan.mixes.iter().filter(|mix| !crate::default_copies::is_held(mix));
        planned.chain(&self.plan.pending).filter_map(name).chain(chosen)
    }
}

/// Decoded sample files of a plan, by file name in lower case.
pub(super) type StagedClips = HashMap<String, Arc<dawsu_audio::AudioClip>>;
pub(super) type Previewed =
    (output::WritePlan, Vec<crate::DefaultCopy>, Vec<crate::mixes::StagedMix>, export_manifest::StaleCleanupPlan, u64, String, StagedClips);
pub(super) type PreviewResult = (Result<Previewed, String>, Vec<OutputProblem>);

pub(super) struct Running {
    pub(super) id: u64,
    pub(super) options: ExportOptions,
    pub(super) generation: u64,
    pub(super) hs_mode: bool,
    pub(super) settings: Option<crate::ExportSettings>,
    pub(super) clean_redundant_greenlines: bool,
    pub(super) worker: Worker,
}

#[derive(Clone, Debug)]
pub(crate) struct PendingManifestCommit {
    pub(crate) mapset_root: PathBuf,
    pub(crate) backups: PathBuf,
    pub(crate) staged_manifest_entries: Vec<(String, String)>,
    pub(crate) tick_writes: BTreeMap<String, Vec<dawsu_hitsounding::tick_render::TickWrite>>,
    pub(crate) active_sample_names: BTreeSet<String>,
    pub(crate) retained_names: BTreeSet<String>,
    pub(crate) auto_cleanup_stale: bool,
    pub(crate) take_over_samples: bool,
    /// The sweep's keep rules' project folder, open difficulty and session hold.
    pub(crate) keep: export_manifest::KeepContext,
}

#[derive(Default)]
pub(crate) struct Slot {
    pub(super) last_id: u64,
    /// The id, the difficulty it was asked for, and the options.
    pub(super) waiting: Option<(u64, PathBuf, ExportOptions)>,
    pub(super) running: Option<Running>,
    /// Cancelled previews still finishing. The next one starts after they end.
    pub(super) ending: Vec<JoinHandle<()>>,
    pub(crate) preview: Option<ExportPreview>,
    pub(super) problems: Vec<OutputProblem>,
    pub(super) error: Option<String>,
    /// The Export window is waiting for a write result.
    pub(crate) writing: bool,
    pub(super) hitsound_write: Option<mpsc::Receiver<hitsound_only::WriteResult>>,
    pub(super) osz_write: Option<mpsc::Receiver<osz::WriteResult>>,
    /// Manifest & stale-cleanup metadata deferred until the background Direct write succeeds.
    pub(crate) stamp: Option<String>,
    /// The same of the check that the last write was asked for with.
    pub(super) written_stamp: Option<String>,
    /// The id of the last Export write started; `written` and `write_error` belong to it.
    pub(super) write_id: Option<u64>,
    /// The difficulty of the running write and where it goes, unless it is for a cycle range.
    pub(super) place: Option<(PathBuf, super::ExportWriteMode)>,
    /// Where the last hitsound-only Export wrote, for Open folder. Kept when Export closes.
    pub(super) last_hitsound_only_dir: Option<PathBuf>,
    /// The last Export write's result: files written, or why nothing was.
    pub(super) written: Option<usize>,
    pub(super) write_error: Option<String>,
    /// Default-copy choices carried over between previews.
    pub(crate) copies: crate::default_copies::Choices,
    /// What the running Direct write does and its optional cycle, even after the window closes.
    pub(crate) exported: Option<(crate::output::Exported, Option<dawsu_hitsounding::copy::range::Section>)>,
    /// What the running Direct write was made from.
    pub(super) direct_from: Option<ExportedFrom>,
    /// The same of the last one that succeeded, until the next write starts.
    pub(super) landed: Option<ExportedFrom>,
    /// What the last Direct write's clean-up moved, or why it stopped.
    pub(super) cleanup: Option<export_manifest::StaleCleanupReport>,
    /// The last Direct write's clean-up until a worker takes it (`take_cleanup_work`).
    pub(crate) cleanup_work: Option<export_manifest::CommitCleanup>,
    /// The clean-up's worker; `poll_export` collects its report.
    pub(super) cleanup_job: Option<mpsc::Receiver<export_manifest::StaleCleanupReport>>,
    /// The clean-up runs on its own worker and keeps `busy` set until it reports, as the sweep
    /// does: no job, folder watch or reload runs while it moves files.
    pub(super) cleanup_holds_busy: bool,
    /// The sample files the running reviewed write puts in the mapset (new mixes and pending files).
    pub(crate) publishing: Vec<String>,
}

/// The clean-up's result when its worker stopped without a report.
const CLEANUP_STOPPED: &str = "The clean-up after the write stopped unexpectedly. Nothing more was archived.";

impl Slot {
    pub(crate) fn has_active_work(&self) -> bool {
        self.running.is_some()
            || self.waiting.is_some()
            || self.writing
            || self.hitsound_write.is_some()
            || self.osz_write.is_some()
            || self.cleaning_up()
            || self.ending.iter().any(|handle| !handle.is_finished())
    }

    /// The last Direct write's clean-up has not reported yet.
    pub(crate) fn cleaning_up(&self) -> bool {
        self.cleanup_work.is_some() || self.cleanup_job.is_some()
    }

    /// The last Direct write's clean-up as work for a worker thread, whose report `poll_export`
    /// collects. None when there is none to do.
    pub(crate) fn take_cleanup_work(&mut self) -> Option<impl FnOnce() + Send + 'static> {
        let job = self.cleanup_work.take()?;
        let (send, receive) = mpsc::channel();
        self.cleanup_job = Some(receive);
        Some(move || {
            let _ = send.send(export_manifest::run_commit_cleanup(job));
        })
    }

    pub(super) fn stop(&mut self) {
        if let Some(running) = self.running.take() {
            self.end(running.worker);
        }
        self.waiting = None;
    }

    /// Stops a check whose result nobody needs any more.
    pub(super) fn end(&mut self, worker: Worker) {
        worker.cancel.store(true, Ordering::Relaxed);
        self.ending.push(worker.handle);
    }

    /// Stops the preview and forgets the finished one, its problems and its error.
    pub(crate) fn clear(&mut self) {
        self.stop();
        self.preview = None;
        self.problems.clear();
        self.error = None;
        self.writing = false;
        self.written = None;
        self.write_error = None;
        self.cleanup = None;
        self.copies.write.clear();
    }

    /// Collects the clean-up's report once its worker finished.
    pub(super) fn poll_cleanup(&mut self) -> bool {
        let Some(job) = &self.cleanup_job else { return false };
        let report = match job.try_recv() {
            Ok(report) => report,
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(mpsc::TryRecvError::Disconnected) => export_manifest::StaleCleanupReport { error: Some(CLEANUP_STOPPED.into()), ..Default::default() },
        };
        self.cleanup_job = None;
        self.cleanup = Some(report);
        true
    }

    /// Takes a finished write's result for the Export window. False when the window closed
    /// during the write, so main reports it instead.
    pub(crate) fn take_write(&mut self, result: &Result<usize, String>) -> bool {
        if result.is_err() {
            self.place = None;
        }
        // Also when the window closed during the write.
        self.landed = self.direct_from.take().filter(|_| result.is_ok());
        if !std::mem::take(&mut self.writing) {
            return false;
        }
        match result {
            Ok(count) => self.written = Some(*count),
            Err(error) => self.write_error = Some(error.clone()),
        }
        true
    }

    /// Forgets why the last check failed, when that is over.
    pub(crate) fn drop_error(&mut self, is_over: impl FnOnce(&str) -> bool) {
        if self.error.as_deref().is_some_and(is_over) {
            self.error = None;
        }
    }

    pub(super) fn begin_write(&mut self) -> u64 {
        self.writing = true;
        self.written = None;
        self.write_error = None;
        self.cleanup = None;
        (self.direct_from, self.landed, self.place) = (None, None, None);
        let id = self.write_id.map_or(1, |last| last + 1);
        self.write_id = Some(id);
        id
    }
}

pub struct ExportStatus<'a> {
    /// The id of the latest preview request, finished or not.
    pub requested: Option<u64>,
    pub preview: Option<&'a ExportPreview>,
    /// The preview was made from another difficulty or an older edit.
    pub stale: bool,
    /// Options wait for main's job or a drag to end.
    pub waiting: bool,
    pub running: bool,
    pub progress: Option<(usize, usize)>,
    pub problems: &'a [OutputProblem],
    pub error: Option<&'a str>,
    pub writing: bool,
    pub write_id: Option<u64>,
    pub written: Option<usize>,
    pub write_error: Option<&'a str>,
    /// What the last Direct write's clean-up moved out of the mapset, or why it stopped.
    pub cleanup: Option<&'a export_manifest::StaleCleanupReport>,
    /// The last Direct write's clean-up is still moving files.
    pub cleaning_up: bool,
}

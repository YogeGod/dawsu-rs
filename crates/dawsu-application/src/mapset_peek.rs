//! Reads mapsets that are not open, for the song list: every difficulty's hits, and how far the
//! mapset's hitsounds are (`state`). Read-only: nothing here opens, edits or writes a map.
//!
//! The screen names the mapset folders it shows, each frame. Two workers read them in that order
//! and send the rows one by one. A folder that scrolls away is dropped. A folder is checked again
//! when it comes back into view, when the list opens (the screen names nothing while it is
//! closed), and after dawsu! wrote difficulties. Every file has its own stamp, because saving over
//! an `.osu` does not change its folder's date; an unchanged file is not read again.

use crate::mapset_overview::read::{RowRead, read_rows, reusable};
use crate::mapset_overview::{DiffSummary, path_key};
use crate::{Application, JobResult};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, mpsc};

pub mod state;
pub use state::{MapProgress, MapState, hitsound_difficulty, map_progress};

const WORKERS: usize = 2;
/// Mapsets kept in memory; the ones shown longest ago go first.
const KEPT: usize = 256;

/// One mapset as far as it has been read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapsetPeek {
    pub folder: PathBuf,
    /// The difficulties read so far, in no special order (`mapset_overview::order_rows` sorts).
    pub rows: Arc<Vec<DiffSummary>>,
    /// `Checking` until every difficulty has been read once.
    pub progress: MapProgress,
    /// Rises with every change of the fields above.
    pub revision: u64,
}

#[derive(Default)]
struct Entry {
    peek: MapsetPeek,
    /// The check that is waiting or running: its number, and the flag that stops it. Messages of
    /// any other check are ignored.
    job: Option<(u64, Arc<AtomicBool>)>,
    /// The folder must be checked (again) as soon as no check of it is running.
    needs_check: bool,
    last_shown: u64,
}

struct Job {
    key: String,
    id: u64,
    folder: PathBuf,
    previous: Arc<Vec<DiffSummary>>,
    cancel: Arc<AtomicBool>,
}

#[derive(Default)]
struct Queue {
    waiting: VecDeque<Job>,
    workers: usize,
}

struct Msg {
    key: String,
    id: u64,
    what: What,
}

enum What {
    Row(Box<DiffSummary>),
    /// Every path in the folder now. `None`: the check stopped early.
    End(Option<HashSet<PathBuf>>),
}

/// The peeks and their background checks (one field of `AsyncJobsState`).
pub(crate) struct PeekJobs {
    entries: HashMap<String, Entry>,
    /// The keys on screen, most wanted first.
    shown: Vec<String>,
    queue: Arc<Mutex<Queue>>,
    send: mpsc::Sender<Msg>,
    recv: mpsc::Receiver<Msg>,
    next: u64,
    /// Test gate: a worker waits before each difficulty while set.
    #[cfg(test)]
    hold: Arc<AtomicBool>,
    /// Test gate: the next check panics.
    #[cfg(test)]
    crash: Arc<AtomicBool>,
}

impl Default for PeekJobs {
    fn default() -> Self {
        let (send, recv) = mpsc::channel();
        Self {
            entries: HashMap::new(),
            shown: Vec::new(),
            queue: Arc::default(),
            send,
            recv,
            next: 0,
            #[cfg(test)]
            hold: Arc::default(),
            #[cfg(test)]
            crash: Arc::default(),
        }
    }
}

fn lock(queue: &Mutex<Queue>) -> MutexGuard<'_, Queue> {
    queue.lock().unwrap_or_else(|e| e.into_inner())
}

impl PeekJobs {
    pub(crate) fn is_active(&self) -> bool {
        self.entries.values().any(|entry| entry.job.is_some())
    }

    fn number(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    /// Takes the folders on screen. Unchanged from the last frame: nothing to do.
    fn show(&mut self, folders: &[PathBuf]) {
        let mut seen = HashSet::new();
        let wanted: Vec<(String, &PathBuf)> = folders.iter().map(|f| (path_key(f), f)).filter(|(key, _)| seen.insert(key.clone())).collect();
        if wanted.iter().map(|(key, _)| key).eq(&self.shown) {
            return;
        }
        let before: HashSet<String> = std::mem::take(&mut self.shown).into_iter().collect();
        for key in before.iter().filter(|key| !seen.contains(*key)) {
            if let Some(entry) = self.entries.get_mut(key)
                && let Some((_, cancel)) = entry.job.take()
            {
                cancel.store(true, Ordering::Relaxed);
            }
        }
        let now = self.number();
        for (key, folder) in wanted {
            let entry = self
                .entries
                .entry(key.clone())
                .or_insert_with(|| Entry { peek: MapsetPeek { folder: folder.clone(), ..MapsetPeek::default() }, ..Entry::default() });
            entry.last_shown = now;
            entry.needs_check |= !before.contains(&key);
            self.shown.push(key);
        }
        self.forget_old();
        self.start_checks();
    }

    /// Everything on screen must be checked again.
    fn recheck(&mut self) {
        for key in &self.shown {
            if let Some(entry) = self.entries.get_mut(key) {
                entry.needs_check = true;
            }
        }
        self.start_checks();
    }

    fn forget_old(&mut self) {
        let extra = self.entries.len().saturating_sub(KEPT);
        if extra == 0 {
            return;
        }
        let shown: HashSet<&String> = self.shown.iter().collect();
        let mut old: Vec<(u64, String)> = self.entries.iter().filter(|(key, _)| !shown.contains(key)).map(|(key, e)| (e.last_shown, key.clone())).collect();
        old.sort_unstable();
        for (_, key) in old.into_iter().take(extra) {
            self.entries.remove(&key);
        }
    }

    /// Queues the checks that are due, in the order of the screen, and wakes the workers.
    fn start_checks(&mut self) {
        let queue = Arc::clone(&self.queue);
        let mut queue_now = lock(&queue);
        let mut waiting: HashMap<String, Job> = queue_now.waiting.drain(..).map(|job| (job.key.clone(), job)).collect();
        for key in &self.shown {
            let Some(entry) = self.entries.get_mut(key) else { continue };
            let still_wanted = |job: &Job| entry.job.as_ref().is_some_and(|(id, _)| *id == job.id);
            if let Some(job) = waiting.remove(key).filter(still_wanted) {
                // It has not started, so it will see the files as they are then.
                entry.needs_check = false;
                queue_now.waiting.push_back(job);
            } else if entry.needs_check && entry.job.is_none() {
                self.next += 1;
                let cancel = Arc::new(AtomicBool::new(false));
                entry.job = Some((self.next, cancel.clone()));
                entry.needs_check = false;
                queue_now.waiting.push_back(Job {
                    key: key.clone(),
                    id: self.next,
                    folder: entry.peek.folder.clone(),
                    previous: entry.peek.rows.clone(),
                    cancel,
                });
            }
        }
        for _ in 0..(WORKERS - queue_now.workers).min(queue_now.waiting.len()) {
            queue_now.workers += 1;
            let worker = Worker {
                queue: Arc::clone(&self.queue),
                send: self.send.clone(),
                #[cfg(test)]
                hold: Arc::clone(&self.hold),
                #[cfg(test)]
                crash: Arc::clone(&self.crash),
            };
            std::thread::spawn(move || worker.run());
        }
    }

    /// Takes in what the workers sent; whether anything on screen changed.
    fn receive(&mut self) -> bool {
        let (mut changed, mut ended) = (false, false);
        while let Ok(Msg { key, id, what }) = self.recv.try_recv() {
            let revision = self.number();
            let Some(entry) = self.entries.get_mut(&key).filter(|e| e.job.as_ref().is_some_and(|(job, _)| *job == id)) else { continue };
            match what {
                What::Row(mut row) => {
                    let at = entry.peek.rows.iter().position(|old| old.path == row.path);
                    if let Some(old) = at.map(|at| &entry.peek.rows[at]) {
                        // A row that can't be read is sent at every check.
                        row.revision = old.revision;
                        if *row == *old {
                            continue;
                        }
                    }
                    row.revision = revision;
                    let rows = Arc::make_mut(&mut entry.peek.rows);
                    match at {
                        Some(at) => rows[at] = *row,
                        None => rows.push(*row),
                    }
                }
                What::End(paths) => {
                    entry.job = None;
                    ended = true;
                    let gone = paths.as_ref().is_some_and(|paths| entry.peek.rows.iter().any(|row| !paths.contains(&row.path)));
                    let progress = if let Some(paths) = paths {
                        if gone {
                            Arc::make_mut(&mut entry.peek.rows).retain(|row| paths.contains(&row.path));
                        }
                        map_progress(&entry.peek.rows)
                    } else {
                        // The reader crashed: the rows it did send are not the whole mapset.
                        MapProgress { state: MapState::Unknown, ..MapProgress::default() }
                    };
                    if !gone && progress == entry.peek.progress {
                        // Checked again, and nothing is different.
                        continue;
                    }
                    entry.peek.progress = progress;
                }
            }
            entry.peek.revision = revision;
            changed = true;
        }
        if ended {
            self.start_checks();
        }
        changed
    }
}

/// One background thread: checks folders until none waits.
struct Worker {
    queue: Arc<Mutex<Queue>>,
    send: mpsc::Sender<Msg>,
    #[cfg(test)]
    hold: Arc<AtomicBool>,
    #[cfg(test)]
    crash: Arc<AtomicBool>,
}

impl Worker {
    fn run(&self) {
        loop {
            let job = {
                let mut queue = lock(&self.queue);
                let Some(job) = queue.waiting.pop_front() else {
                    // Under the same lock as the empty check: a job added later starts a worker.
                    queue.workers -= 1;
                    return;
                };
                job
            };
            // A crash while reading one mapset must not take the queue down with it.
            let paths = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.check(&job))).unwrap_or(None);
            let _ = self.send.send(Msg { key: job.key, id: job.id, what: What::End(paths) });
        }
    }

    /// Every difficulty's path, or `None` when stopped.
    fn check(&self, job: &Job) -> Option<HashSet<PathBuf>> {
        #[cfg(test)]
        assert!(!self.crash.swap(false, Ordering::SeqCst), "the crash this test asked for");
        let previous = |path: &Path| job.previous.iter().find(|row| row.path == path && reusable(row));
        let mut paths = HashSet::new();
        let finished = read_rows(&job.folder, None, &previous, &job.cancel, &mut |read| {
            match read {
                RowRead::Unchanged(row) => paths.insert(row.path.clone()),
                RowRead::Read(row) => {
                    let new = paths.insert(row.path.clone());
                    let _ = self.send.send(Msg { key: job.key.clone(), id: job.id, what: What::Row(row) });
                    new
                }
            };
            #[cfg(test)]
            while self.hold.load(Ordering::SeqCst) && !job.cancel.load(Ordering::Relaxed) {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        });
        finished.then_some(paths)
    }
}

impl Application {
    /// Called every frame by the screen that lists mapsets, with the folders it shows, most wanted
    /// first. An empty list means the screen is closed and stops every check.
    pub fn show_mapset_peeks(&mut self, folders: &[PathBuf]) {
        self.jobs.async_jobs.mapset_peek.show(folders);
        self.poll_mapset_peeks();
    }

    /// Checks the folders on screen again (the list's Refresh).
    pub fn recheck_mapset_peeks(&mut self) {
        self.jobs.async_jobs.mapset_peek.recheck();
    }

    /// What is known of a mapset folder; `None` when it was never shown, or long ago. Any spelling
    /// of the path finds it.
    pub fn mapset_peek(&self, folder: &Path) -> Option<&MapsetPeek> {
        self.jobs.async_jobs.mapset_peek.entries.get(&path_key(folder)).map(|entry| &entry.peek)
    }

    /// Folders are being read (native repaints while they are).
    pub fn mapset_peeks_in_flight(&self) -> bool {
        self.jobs.async_jobs.mapset_peek.is_active()
    }

    pub(crate) fn poll_mapset_peeks(&mut self) {
        if self.jobs.async_jobs.mapset_peek.receive() {
            self.bump_view_revision();
        }
    }

    /// A job that writes `.osu` files finished.
    pub(crate) fn mapset_peek_after_job(&mut self, result: &JobResult) {
        if matches!(result, JobResult::Save { .. } | JobResult::Output(_) | JobResult::Created(..) | JobResult::Restore(..)) {
            self.recheck_mapset_peeks();
        }
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/mapset_peek/tests.rs"]
mod tests;

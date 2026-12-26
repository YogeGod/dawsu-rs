//! Export to osu! for the open project: the window's state, the check behind it, and the write.
//! The check runs by itself whenever the saved project, the folder or a choice is another one.

use super::Roots;
use crate::Application;
use crate::project_file::to_osu::{self, Choices, Plan, Request, State, hits_that_stay};
use crate::project_file::{Origin, links};
use dawsu_foundation::display_path;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

/// The window, while it is open.
#[derive(Default)]
pub struct ToOsu {
    folder: Option<PathBuf>,
    pub(super) choices: Choices,
    /// What the running or last check was of.
    checked: Option<Key>,
    check: Option<Check>,
    plan: Option<Plan>,
    /// The difficulties that the last finished check of this folder had on by themselves.
    by_itself: BTreeSet<String>,
    write: Option<mpsc::Receiver<Result<(), String>>>,
    /// What the write that runs will have done.
    writes: String,
    error: Option<String>,
    done: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Key {
    save_id: String,
    folder: PathBuf,
    choices: Choices,
}

impl ToOsu {
    /// The map's folder in osu!. `None` asks the mapper for it.
    pub fn folder(&self) -> Option<&Path> {
        self.folder.as_deref()
    }

    /// What the Export would do, once it is checked.
    pub fn plan(&self) -> Option<&Plan> {
        self.plan.as_ref()
    }

    pub fn is_checking(&self) -> bool {
        self.check.is_some()
    }

    pub fn is_writing(&self) -> bool {
        self.write.is_some()
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// What the last Export did.
    pub fn done(&self) -> Option<&str> {
        self.done.as_deref()
    }
}

/// A check on its worker, which stops when nobody waits for it any more.
struct Check {
    cancel: Arc<AtomicBool>,
    receive: mpsc::Receiver<Result<Plan, String>>,
}

impl Drop for Check {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// [`Request`] for a worker thread.
struct Job {
    project: PathBuf,
    folder: PathBuf,
    origin: Origin,
    roots: Roots,
    defaults: PathBuf,
    /// The open difficulty, and its keysound project when that is not in dawsu!'s own place.
    open_keysounds: Option<(String, PathBuf)>,
}

impl Job {
    fn request(&self) -> Request<'_> {
        Request {
            project: &self.project,
            folder: &self.folder,
            origin: &self.origin,
            roots: self.roots.as_ref(),
            defaults: &self.defaults,
            open_keysounds: self.open_keysounds.as_ref().map(|(difficulty, path)| (difficulty.as_str(), path.as_path())),
        }
    }
}

impl Application {
    /// The Export to osu! window, while it is open.
    pub fn to_osu(&self) -> Option<&ToOsu> {
        self.doc_session.project_to_osu.as_ref()
    }

    pub fn open_to_osu(&mut self) {
        // A change that was made a moment ago is unsaved work, too.
        self.check_project_now();
        let Some(project) = &self.doc_session.project_file else { return };
        if self.doc_session.project_to_osu.is_some() {
            return;
        }
        let known = links::read(&self.shell.data_root, &project.state.origin.project_id).ok().and_then(|links| links.map_folder);
        // An imported .osz lies in dawsu!'s own data folder, which is not osu!: that asks, too.
        let folder = known.and_then(|folder| to_osu::check_folder(&self.shell.data_root, &folder).ok());
        self.doc_session.project_to_osu = Some(ToOsu { folder, ..ToOsu::default() });
        self.bump_view_revision();
    }

    pub fn close_to_osu(&mut self) {
        if self.doc_session.project_to_osu.as_ref().is_some_and(|window| !window.is_writing()) {
            self.doc_session.project_to_osu = None;
            self.bump_view_revision();
        }
    }

    /// The mapper picked the map's folder in osu!.
    pub fn set_to_osu_folder(&mut self, folder: &Path) {
        let checked = to_osu::check_folder(&self.shell.data_root, folder);
        self.change_to_osu(|window| match checked {
            Ok(folder) => {
                window.choices = Choices::default();
                window.by_itself.clear();
                window.folder = Some(folder);
            }
            Err(error) => window.error = Some(error),
        });
    }

    /// Switches a difficulty on or off, by its file name in the project.
    pub fn choose_for_osu(&mut self, difficulty: &str, on: bool) {
        self.change_to_osu(|window| {
            // One that is on by itself needs no choice. As a choice it would also count for hitsounds
            // that come to osu! later, and that dawsu! cannot judge.
            if on && window.by_itself.contains(difficulty) {
                window.choices.difficulties.remove(difficulty);
            } else {
                window.choices.difficulties.insert(difficulty.to_owned(), on);
            }
        });
    }

    /// The project replaces the hits that changed in osu!, in one difficulty by its file name in the
    /// project, or they stay again. It counts for one Export.
    pub fn replace_in_osu(&mut self, difficulty: &str, on: bool) {
        self.change_to_osu(|window| {
            if on {
                window.choices.replace.insert(difficulty.to_owned());
            } else {
                window.choices.replace.remove(difficulty);
            }
        });
    }

    /// The mapper agrees to what the window shows now ([`Plan::to_agree`]), or takes that back.
    pub fn agree_in_osu(&mut self, on: bool) {
        self.change_to_osu(|window| {
            window.choices.agreed = window.plan.as_ref().filter(|_| on).map(Plan::to_agree).unwrap_or_default();
        });
    }

    fn change_to_osu(&mut self, change: impl FnOnce(&mut ToOsu)) {
        let Some(window) = self.doc_session.project_to_osu.as_mut().filter(|window| !window.is_writing()) else { return };
        (window.error, window.done) = (None, None);
        change(window);
        self.bump_view_revision();
    }

    /// Checks again, also when nothing changed here: osu! can have changed.
    pub fn check_to_osu_again(&mut self) {
        self.change_to_osu(|window| window.checked = None);
    }

    /// The window shows a check of what is saved now, so it can be written.
    pub fn can_export_to_osu(&self) -> bool {
        self.to_osu()
            .is_some_and(|window| window.checked.is_some() && window.checked == self.to_osu_key(window) && window.plan.as_ref().is_some_and(Plan::can_export))
            && !self.is_mapset_busy()
    }

    /// Writes what the window shows.
    pub fn export_to_osu(&mut self) {
        self.check_project_now();
        if !self.can_export_to_osu() {
            return;
        }
        let Some(job) = self.to_osu_job() else { return };
        let Some(plan) = self.doc_session.project_to_osu.as_mut().and_then(|window| window.plan.take()) else { return };
        let writes = said(&plan, &job.folder);
        let unsure: Vec<String> = plan.difficulties.iter().filter(|row| row.unsure).map(|row| row.file.clone()).collect();
        let backups = self.shell.data_root.join("backups");
        let progress = self.track_progress_with_unit("Exporting to osu!…", "files");
        let cancel = Arc::new(AtomicBool::new(false));
        self.jobs.cancel = cancel.clone();
        self.jobs.busy = true;
        let (send, receive) = mpsc::channel();
        std::thread::spawn(move || {
            let written = to_osu::write(&job.request(), &plan, &backups, &|| cancel.load(Ordering::Relaxed), &mut |done, total| progress.report(done, total));
            let _ = send.send(written);
        });
        if let Some(window) = &mut self.doc_session.project_to_osu {
            (window.write, window.writes, window.error, window.done) = (Some(receive), writes, None, None);
            // Replacing hitsounds that dawsu! does not know counts for this Export.
            window.choices.difficulties.retain(|difficulty, _| !unsure.contains(difficulty));
        }
        self.bump_view_revision();
    }

    pub(crate) fn poll_to_osu(&mut self) {
        if self.doc_session.project_to_osu.is_none() {
            return;
        }
        self.poll_to_osu_write();
        self.poll_to_osu_check();
        let Some(window) = &self.doc_session.project_to_osu else { return };
        let key = self.to_osu_key(window);
        if key == window.checked || window.is_writing() {
            return;
        }
        if key.is_some() && self.is_mapset_busy() {
            return;
        }
        let job = key.as_ref().and_then(|_| self.to_osu_job());
        let Some(window) = &mut self.doc_session.project_to_osu else { return };
        (window.check, window.plan) = (None, None);
        // After an Export, what it said stays. Anything else makes it old.
        if window.checked.is_some() {
            (window.error, window.done) = (None, None);
        }
        window.checked = key;
        if let Some(job) = job {
            let (cancel, choices) = (Arc::new(AtomicBool::new(false)), window.choices.clone());
            let (send, receive) = mpsc::channel();
            window.check = Some(Check { cancel: cancel.clone(), receive });
            std::thread::spawn(move || {
                let _ = send.send(to_osu::plan(&job.request(), &choices, &|| cancel.load(Ordering::Relaxed), &mut |_, _| {}));
            });
        }
        self.bump_view_revision();
    }

    fn poll_to_osu_check(&mut self) {
        let Some(window) = &mut self.doc_session.project_to_osu else { return };
        let Some(check) = &window.check else { return };
        let result = match check.receive.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            result => result.unwrap_or_else(|_| Err("The check stopped unexpectedly.".into())),
        };
        window.check = None;
        match result {
            Ok(plan) => {
                let on = plan.difficulties.iter().filter(|row| !plan.unknown_map && row.state != State::Missing && !row.unsure);
                window.by_itself = on.map(|row| row.file.clone()).collect();
                window.plan = Some(plan);
            }
            Err(error) => {
                window.error = Some(error.clone());
                let folder = window.folder.clone();
                self.look_after_refusal(&error, folder);
            }
        }
        self.bump_view_revision();
    }

    fn poll_to_osu_write(&mut self) {
        let Some(window) = &mut self.doc_session.project_to_osu else { return };
        let Some(receive) = &window.write else { return };
        let result = match receive.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            result => result.unwrap_or_else(|_| Err("The Export stopped unexpectedly.".into())),
        };
        window.write = None;
        // Checked again: the window then shows what is left to do, and the next Export asks again.
        window.checked = None;
        window.choices.agreed.clear();
        window.choices.replace.clear();
        let (refused, folder) = (result.clone().err(), window.folder.clone());
        self.shell.status = match result {
            Ok(()) => {
                // Those are in osu! now, and on by themselves.
                window.choices.difficulties.retain(|_, on| !*on);
                window.done = Some(std::mem::take(&mut window.writes));
                window.done.clone().unwrap_or_default()
            }
            Err(error) => {
                window.error = Some(error);
                "Export to osu! did not complete".into()
            }
        };
        self.jobs.busy = false;
        self.jobs.job_progress = None;
        if let Some(error) = refused {
            self.look_after_refusal(&error, folder);
        }
        self.bump_view_revision();
    }

    /// `None` while there is no folder, or the project has work that is not saved.
    fn to_osu_key(&self, window: &ToOsu) -> Option<Key> {
        let project = self.doc_session.project_file.as_ref()?;
        let folder = window.folder.clone()?;
        (!self.is_dirty()).then(|| Key { save_id: project.state.save_id.clone(), folder, choices: window.choices.clone() })
    }

    fn to_osu_job(&self) -> Option<Job> {
        let project = self.doc_session.project_file.as_ref()?;
        Some(Job {
            project: self.doc_session.document.as_ref()?.path.parent()?.to_path_buf(),
            open_keysounds: self.open_difficulty_name().zip(self.keysounds_elsewhere()),
            folder: self.to_osu()?.folder.clone()?,
            origin: project.state.origin.clone(),
            roots: self.project_roots()?,
            defaults: self.shell.preferences.default_samples.clone(),
        })
    }
}

fn count(n: usize, one: &str, more: &str) -> Option<String> {
    (n > 0).then(|| format!("{n} {}", if n == 1 { one } else { more }))
}

/// What the mapper reads after the Export.
fn said(plan: &Plan, folder: &Path) -> String {
    let replaced = plan.replaced.len() + plan.conflicts.len();
    let parts: Vec<String> = [
        count(plan.changed_difficulties(), "difficulty", "difficulties"),
        count(plan.added.len(), "new sound", "new sounds"),
        count(replaced, "replaced sound", "replaced sounds"),
    ]
    .into_iter()
    .flatten()
    .collect();
    let stay = what_stays(plan);
    let done = match (parts.is_empty(), stay.is_empty()) {
        (true, true) => "osu! already has everything.".into(),
        (true, false) => "Nothing was written to osu!.".into(),
        _ => format!("Exported {} to {}. If osu! has the map open, reload it there with Ctrl+L.", parts.join(", "), display_path(folder)),
    };
    std::iter::once(done).chain(stay).collect::<Vec<_>>().join(" ")
}

/// Hitsounds in osu! that the Export leaves alone, because they are newer or can be.
fn what_stays(plan: &Plan) -> Vec<String> {
    let kept: usize = plan.difficulties.iter().map(|row| row.kept).sum();
    let deleted: usize = plan.difficulties.iter().map(|row| row.timed_deleted).sum();
    let deleted = count(deleted, "timed sample that is gone in osu! stays away.", "timed samples that are gone in osu! stay away.");
    let unsure: Vec<&str> = plan.difficulties.iter().filter(|row| row.unsure && !row.chosen).map(|row| row.name.as_str()).collect();
    let names = match unsure.as_slice() {
        [] => None,
        [one] => Some(format!("{one} stays as it is.")),
        more => Some(format!("{} stay as they are.", more.join(", "))),
    };
    (kept > 0).then(|| hits_that_stay(kept)).into_iter().chain(deleted).chain(names).collect()
}

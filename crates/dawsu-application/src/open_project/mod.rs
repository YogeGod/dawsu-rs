//! The project file (`.dawsuhs`) that is open. The map being edited is then in the project's working
//! folder, so everything else in dawsu! treats it as a normal map, and Save also writes the file.

mod content;
mod load;
mod save;
#[cfg(test)]
#[path = "../../../../tests/crates/dawsu-application/unit/open_project/tests.rs"]
mod tests;
mod to_osu;

pub use load::ProjectQuestion;
use load::Work;
pub(crate) use load::{Belongs, Choice, Found, Here, OpenFailed, SaveAs};
pub(crate) use save::ProjectSave;
pub use to_osu::ToOsu;

use crate::app_state::Loaded;
use crate::project::SessionSettings;
use crate::project_file::working::{State, WorkingFolder};
use crate::project_file::{self, DataRoots, LocalPlaces};
use crate::{Application, OpenSource, recovery};
use content::{Content, Reading};
use dawsu_keysounding::KeysoundProject;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

/// How often a change is compared with the project file.
const CHECK_INTERVAL: Duration = Duration::from_secs(1);

/// [`DataRoots`] for a worker thread.
#[derive(Clone, Debug)]
pub(crate) struct Roots {
    pub(crate) data: PathBuf,
    pub(crate) projects: PathBuf,
    pub(crate) legacy: Option<PathBuf>,
}

impl Roots {
    pub(crate) fn as_ref(&self) -> DataRoots<'_> {
        DataRoots { data: &self.data, projects: &self.projects, legacy: self.legacy.as_deref() }
    }
}

pub(crate) struct OpenProject {
    folder: WorkingFolder,
    state: State,
    /// What the project file holds. `None` when that is not known: after a crash, and until a new
    /// project is saved. It then has unsaved work until the next Save.
    packed: Option<Content>,
    /// The working folder was made for this open, which removes it again if it fails.
    fresh: bool,
    /// The working folder with older work that the mapper chose to drop for this one.
    replaces: Option<PathBuf>,
    /// The mapper chose to drop the unsaved work.
    let_go: bool,
    check: Check,
}

#[derive(Default)]
struct Check {
    running: Option<mpsc::Receiver<Content>>,
    /// The view revision of the last check.
    seen: Option<u64>,
    last: Option<Instant>,
    /// A new folder in the map. Its worker holds the other end for as long as it runs.
    making_folder: Option<Arc<()>>,
}

impl Check {
    fn is_making_folder(&self) -> bool {
        self.making_folder.as_ref().is_some_and(|mark| Arc::strong_count(mark) > 1)
    }
}

impl OpenProject {
    fn new(folder: WorkingFolder, state: State) -> Self {
        Self { folder, state, packed: None, fresh: false, replaces: None, let_go: false, check: Check::default() }
    }

    fn name(&self) -> String {
        self.state.file.file_name().unwrap_or_default().to_string_lossy().into_owned()
    }

    /// For an open that did not go through.
    fn abandon(self, roots: &Roots) {
        if self.fresh {
            let _ = self.folder.remove(&roots.as_ref());
        }
    }
}

impl Belongs {
    pub(crate) fn abandon(self, roots: Option<&Roots>) {
        if let (Self::Project(project), Some(roots)) = (self, roots) {
            project.abandon(roots);
        }
    }
}

impl Application {
    /// The `.dawsuhs` that is open. The title and Recent show it instead of the map.
    pub fn project_file(&self) -> Option<&Path> {
        self.doc_session.project_file.as_ref().map(|project| project.state.file.as_path())
    }

    /// Stable across opens, unlike the path of a project's temporary map folder.
    pub(crate) fn project_id(&self) -> Option<&str> {
        self.doc_session.project_file.as_ref().map(|project| project.state.origin.project_id.as_str())
    }

    /// Its file name.
    pub fn project_name(&self) -> Option<String> {
        self.doc_session.project_file.as_ref().map(OpenProject::name)
    }

    /// The videos of the map in osu!, which no project has.
    pub fn left_out_videos(&self) -> &[String] {
        self.doc_session.project_file.as_ref().map_or(&[], |project| &project.state.origin.left_out_videos)
    }

    /// The project has work that is not in its file, besides unsaved hits and keysounds.
    pub fn project_unsaved(&self) -> bool {
        self.doc_session.project_file.as_ref().is_some_and(|project| project.state.unsaved)
    }

    /// The question about earlier unsaved work, while it waits for an answer.
    pub fn project_question(&self) -> Option<&ProjectQuestion> {
        self.doc_session.project_question.as_ref()
    }

    /// `Some(true)` goes on with the unsaved work, `Some(false)` drops it and opens the file. The
    /// recovery copy of a map then goes to the archive.
    pub fn answer_project_question(&mut self, go_on: Option<bool>) {
        if self.is_mapset_busy() {
            return;
        }
        let Some(ProjectQuestion { file, work, .. }) = self.doc_session.project_question.take() else { return };
        self.bump_view_revision();
        // A plug-in or a render can have changed the open map while this waited, after `begin_open`
        // looked. That is asked about first, and then this question comes again.
        if go_on.is_some() && !self.recovery.drop_restored_recovery && self.asks_before_opening(&file) {
            self.resume_open(file);
            return;
        }
        let data = &self.shell.data_root;
        let source = match (go_on, work) {
            (None, _) => {
                self.doc_session.switch = None;
                self.keep_project_work();
                return;
            }
            (Some(true), Work::Folder(folder)) => Ok(OpenSource::Project(file, Choice::Continue(folder))),
            (Some(false), Work::Folder(folder)) => Ok(OpenSource::Project(file, Choice::Saved(folder))),
            (Some(true), Work::Copy { id, .. }) => recovery::pending_path(data, &id).map(|path| OpenSource::Recovery(path, Some(file))),
            // An older copy that also fits is asked about next.
            (Some(false), Work::Copy { id, .. }) => recovery::archive(data, &id).map(|()| OpenSource::Map(file)),
        };
        match source {
            Ok(source) => self.open_now(source),
            Err(error) => {
                self.doc_session.switch = None;
                self.keep_project_work();
                self.shell.error = Some(error);
            }
        }
    }

    pub(crate) fn project_roots(&self) -> Option<Roots> {
        let legacy = self.shell.persist_preferences.then(crate::data_folder::legacy_editor_folder).flatten().map(|base| base.join("projects"));
        self.doc_session.project_root.clone().map(|projects| Roots { data: self.shell.data_root.clone(), projects, legacy })
    }

    pub(crate) fn project_place(&self) -> Here {
        Here {
            roots: self.project_roots(),
            plugins: self.plugins.vst3.scanned_plugins().to_vec(),
            own: self.doc_session.project_file.as_ref().map(|project| project.folder.path().to_path_buf()),
        }
    }

    /// Whether opening `path` stays in the open project.
    fn stays_in_project(&self, path: &Path) -> bool {
        self.doc_session.project_file.as_ref().is_some_and(|project| project.folder.holds(path))
    }

    /// Whether opening `path` would lose work, so that dawsu! asks first. Another difficulty of
    /// the same project keeps everything but the unsaved hits and keysounds.
    pub(crate) fn asks_before_opening(&mut self, path: &Path) -> bool {
        self.would_lose_work() && (self.has_unsaved_map() || self.take_waits() || !self.stays_in_project(path))
    }

    /// Before the open difficulty goes: what was recorded lands in it, and its project is compared with
    /// its file. True when there is unsaved work.
    pub fn would_lose_work(&mut self) -> bool {
        self.place_take_before_leaving();
        self.check_project_now();
        self.is_dirty() || self.take_waits()
    }

    /// The mapper drops the unsaved work: the next close, or open of something else, leaves it.
    pub fn drop_project_work(&mut self) {
        self.recovery.drop_restored_recovery = true;
        if let Some(project) = &mut self.doc_session.project_file {
            project.let_go = true;
        }
    }

    /// The close or open did not happen after all.
    pub(crate) fn keep_project_work(&mut self) {
        self.recovery.drop_restored_recovery = false;
        if let Some(project) = &mut self.doc_session.project_file {
            project.let_go = false;
        }
    }

    /// The map just opened belongs to this. Leaves the project that was open when it is another.
    pub(crate) fn enter_project(&mut self, belongs: Belongs) {
        let saving_as = matches!(self.doc_session.project_save, Some(ProjectSave::Opening));
        match belongs {
            // Only the hits and keysounds of the last difficulty are dropped. The rest of the
            // project's work stays.
            Belongs::SameProject => {
                if self.doc_session.project_file.as_ref().is_some_and(|project| project.let_go) {
                    self.archive_restored_copy();
                    self.keep_project_work();
                }
            }
            Belongs::Map => self.leave_project(),
            Belongs::Project(mut project) => {
                if saving_as {
                    if self.doc_session.project_file.is_none() {
                        self.copy_detected_defaults_into_project(&project.state.origin.project_id);
                        self.archive_restored_copy();
                    }
                    // Its unsaved work went along to the new project.
                    self.drop_project_work();
                }
                self.leave_project();
                self.recovery.drop_restored_recovery = false;
                if let Some(folder) = project.replaces.take() {
                    let_go(&self.shell.data_root, &folder);
                }
                project.fresh = false;
                self.doc_session.project_file = Some(*project);
            }
        }
        self.pause_live_sync(self.doc_session.project_file.is_some());
        if !saving_as {
            self.doc_session.project_save = None;
        }
    }

    /// The map closes, and its project with it. Live Sync rests until the next map opens: a window
    /// that closes must not start it again.
    pub(crate) fn close_project(&mut self) {
        self.leave_project();
        self.doc_session.project_save = None;
    }

    /// Lets the working folder go. Unsaved work is offered again at the next open, unless the
    /// mapper dropped it.
    fn leave_project(&mut self) {
        let Some(mut project) = self.doc_session.project_file.take() else { return };
        self.doc_session.project_to_osu = None;
        if project.let_go {
            self.archive_restored_copy();
            recovery::archive_copies(&self.shell.data_root, &project.folder.path().join("map"));
            project.state.unsaved = false;
            let _ = project.folder.write_state(&project.state);
        }
        self.bump_view_revision();
    }

    /// Puts the recovery copy that the open difficulty came from away, with those before it.
    pub(crate) fn archive_restored_copy(&mut self) {
        if let Some(id) = &self.recovery.restored_recovery
            && recovery::archive_line(&self.shell.data_root, id).is_ok()
        {
            self.recovery.restored_recovery = None;
        }
    }

    /// The open ended without a map. True when it was for Save project as….
    pub(crate) fn project_open_stopped(&mut self) -> bool {
        self.keep_project_work();
        let saving_as = matches!(self.doc_session.project_save, Some(ProjectSave::Opening));
        if saving_as {
            self.doc_session.project_save = None;
        }
        saving_as
    }

    /// The same, for a reason. Returns the error to show; a question shows none.
    pub(crate) fn project_open_failed(&mut self, failed: OpenFailed) -> Option<String> {
        match failed {
            OpenFailed::Error(error) if self.project_open_stopped() => Some(format!("The project was not saved: {error}")),
            OpenFailed::Error(error) => Some(error),
            // The open goes on after the answer, so what the mapper dropped for it stays dropped.
            OpenFailed::Ask(question) => {
                let what = if question.difficulty().is_some() { "difficulty" } else { "project" };
                self.shell.status = format!("This {what} has unsaved work.");
                self.doc_session.project_question = Some(question);
                None
            }
            OpenFailed::AskMoved(question) => {
                self.shell.status = question.title().into();
                self.doc_session.moved_question = Some(question);
                None
            }
        }
    }

    /// What was loaded is not opened after all. True when it was for Save project as…: its file is
    /// in place already, and the message says what is in it.
    pub(crate) fn give_up_open(&mut self, loaded: Loaded, why: &str) -> bool {
        let saving_as = self.project_open_stopped();
        if saving_as {
            if let Some(copy) = &loaded.recovery {
                recovery::remove_copy(&self.shell.data_root, copy.id());
            }
            self.shell.error =
                Some(format!("{why} The new project has the map as it was last saved. Your newest edits are only here: save the project again."));
        }
        loaded.belongs.abandon(self.project_roots().as_ref());
        saving_as
    }

    /// The outgoing difficulty was edited while the next one loaded: nothing is opened yet.
    pub(crate) fn put_off_open(&mut self, loaded: Loaded) {
        let next = match &loaded.belongs {
            Belongs::Project(project) => project.state.file.clone(),
            _ => loaded.document.path.clone(),
        };
        if self.give_up_open(loaded, "The map changed while the project was saved.") {
            return;
        }
        self.shell.pending_open = Some(next);
        self.doc_session.restore.reopening = false;
        self.shell.status = "The outgoing difficulty changed. Review your edits before switching.".into();
    }

    /// Puts what was opened in Recent: the project file, not the map in its working folder.
    pub(crate) fn remember_opened(&mut self, map: PathBuf) {
        let opened = self.project_file().map_or(map, Path::to_path_buf);
        crate::preferences::remember_recent(&mut self.shell.preferences.recent, opened);
    }

    /// Everything about the project that the opened difficulty changes, once its session is in
    /// place.
    pub(crate) fn project_difficulty_opened(&mut self) {
        if self.doc_session.project_file.is_none() {
            return;
        }
        let Some(open) = self.open_difficulty_name() else { return };
        let on_disk = self.doc_session.project.as_ref().filter(|session| session.has_saved_file);
        let on_disk = on_disk.and_then(|session| content::session_mark(&session.settings).ok());
        let live = self.live_session_mark();
        let revision = self.editor_view.view_revision;
        let Some(project) = &mut self.doc_session.project_file else { return };
        // Opening a difficulty fills in what its session did not say. That is not the mapper's work.
        if let (Some(packed), Some(live)) = (&mut project.packed, live)
            && packed.session(&open) == on_disk.as_ref()
        {
            packed.set_session(&open, live);
        }
        project.check.seen = Some(revision);
        project.check.last = Some(Instant::now());
        // The worker wrote the rest. After it wrote a big file, a write here would wait for the disk.
        if project.state.open_difficulty != open {
            project.state.open_difficulty = open;
            self.shell.warnings.extend(project.folder.write_state(&project.state).err());
        }
        self.shell.warnings.extend(self.missing_in_project());
    }

    fn open_difficulty_name(&self) -> Option<String> {
        self.doc_session.document.as_ref()?.path.file_name()?.to_str().map(str::to_owned)
    }

    fn live_session_mark(&self) -> Option<String> {
        self.session_settings(None, None, None, None).and_then(|settings| content::session_mark(&settings).ok())
    }

    /// Names the plug-ins, SoundFonts and stem of the open difficulty that are not on this computer.
    fn missing_in_project(&self) -> Option<String> {
        let (_, _, missing) = self.project_with_plugins()?;
        (!missing.is_empty()).then(|| format!("Not on this computer: {}. Their settings stay in the project.", missing.join(", ")))
    }

    /// The live session and keysounds with every plug-in that is on this computer now, and the names
    /// of what is not. The open looked for SoundFonts and the stem already, on its worker.
    fn project_with_plugins(&self) -> Option<(SessionSettings, KeysoundProject, Vec<String>)> {
        self.doc_session.project_file.as_ref()?;
        let here = LocalPlaces { plugins: self.plugins.vst3.scanned_plugins(), files: None };
        let (mut settings, mut keysounds) = (self.session_settings(None, None, None, None)?, self.keysound.keysounds.clone());
        let missing = project_file::find_missing(&mut settings, &mut keysounds, here);
        Some((settings, keysounds, missing))
    }

    /// After a plug-in scan: loads the plug-ins that the open map or project lacked and that are there now.
    pub(crate) fn find_project_plugins(&mut self) {
        if self.doc_session.project_file.is_none() {
            // Only opened keysounds can lack a plug-in there.
            if self.find_keysound_plugins() {
                self.spawn_keysound_vst3_restore();
            }
            return;
        }
        // The effects that are there load again too, and must not lose what was set in their windows.
        self.remember_vst3_instruments();
        let Some((settings, keysounds, _)) = self.project_with_plugins() else { return };
        let is_lacking = |path: &str| !path.is_empty() && !Path::new(path).is_absolute();
        if let Some(kit) = settings.drum_vst
            && self.plugins.drum_vst_saved.as_ref().is_some_and(|saved| is_lacking(&saved.plugin_path))
            && !is_lacking(&kit.plugin_path)
        {
            self.plugins.drum_vst_saved = Some(kit.clone());
            self.spawn_drum_vst_restore(kit);
        }
        let effects = self.session_settings(None, None, None, None).and_then(|now| now.mixer_fx);
        if settings.mixer_fx != effects {
            self.spawn_restore_mixer_fx_from_session(settings.mixer_fx);
        }
        if keysounds != self.keysound.keysounds {
            self.keysound.keysounds = keysounds;
            self.spawn_keysound_vst3_restore();
        }
        self.bump_view_revision();
    }

    fn project_reading(&self) -> Option<Reading> {
        self.doc_session.project_file.as_ref()?;
        let map = &self.doc_session.document.as_ref()?.path;
        Some(Reading {
            roots: self.project_roots()?,
            folder: map.parent()?.to_path_buf(),
            open: self.open_difficulty_name().zip(self.session_settings(None, None, None, None).map(Box::new)),
            open_keysounds: self.keysounds_elsewhere(),
        })
    }

    /// The open keysound project, when it is not in dawsu!'s own place for this map.
    fn keysounds_elsewhere(&self) -> Option<PathBuf> {
        let map = &self.doc_session.document.as_ref()?.path;
        let open = self.keysound.keysound_history.project_path.clone()?;
        (open != crate::keysound_session::default_dawsuks_path_for(&self.shell.data_root, map)).then_some(open)
    }

    /// Before a worker makes a new folder in the working folder: until it lets go of the mark, the
    /// project counts as unsaved, and then it is compared again. `None` when no project is open.
    pub(crate) fn project_folder_starts(&mut self) -> Result<Option<Arc<()>>, String> {
        let written = self.project_save_starts();
        let Some(project) = &mut self.doc_session.project_file else { return Ok(None) };
        project.check.seen = None;
        written?;
        let mark = Arc::new(());
        project.check.making_folder = Some(Arc::clone(&mark));
        Ok(Some(mark))
    }

    /// Compares the project with its file now, before a question depends on it.
    pub fn check_project_now(&mut self) {
        if self.doc_session.project_file.as_ref().is_none_or(|project| project.packed.is_none()) {
            return;
        }
        if self.doc_session.project_file.as_ref().is_some_and(|project| project.check.is_making_folder()) {
            if let Err(error) = self.set_project_unsaved(true) {
                self.shell.status = error;
            }
            return;
        }
        // What is set in a plug-in's own window is work, too.
        self.remember_vst3_instruments();
        let Some(reading) = self.project_reading() else { return };
        self.compare_project(&reading.read());
    }

    /// After a change, compares the project with its file on a worker, at most once a second.
    pub(crate) fn poll_project(&mut self) {
        self.poll_project_save();
        self.poll_to_osu();
        let revision = self.editor_view.view_revision;
        let idle = !self.jobs.busy && self.doc_session.project_save.is_none() && !self.is_stroke_open();
        let Some(project) = &mut self.doc_session.project_file else { return };
        if project.check.is_making_folder() {
            return;
        }
        if project.check.making_folder.take().is_some() {
            project.check.seen = None;
        }
        if let Some(running) = &project.check.running {
            match running.try_recv() {
                Ok(content) => {
                    project.check.running = None;
                    if idle {
                        self.compare_project(&content);
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => project.check.running = None,
            }
            return;
        }
        let due = project.packed.is_some() && project.check.seen != Some(revision) && project.check.last.is_none_or(|last| last.elapsed() >= CHECK_INTERVAL);
        if !idle || !due {
            return;
        }
        project.check.seen = Some(revision);
        project.check.last = Some(Instant::now());
        let Some(reading) = self.project_reading() else { return };
        let (send, receive) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = send.send(reading.read());
        });
        if let Some(project) = &mut self.doc_session.project_file {
            project.check.running = Some(receive);
        }
    }

    /// A change waits to be compared, so the window has to keep drawing.
    pub(crate) fn project_check_waits(&self) -> bool {
        self.doc_session.project_file.as_ref().is_some_and(|project| {
            let check = &project.check;
            let changed = project.packed.is_some() && check.seen != Some(self.editor_view.view_revision);
            check.running.is_some() || check.making_folder.is_some() || changed
        })
    }

    fn compare_project(&mut self, now: &Content) {
        let Some(packed) = self.doc_session.project_file.as_ref().and_then(|project| project.packed.as_ref()) else { return };
        let changed = packed != now;
        if let Err(error) = self.set_project_unsaved(changed) {
            self.shell.status = error;
        }
    }

    /// Also writes it down, so that a crash loses nothing.
    fn set_project_unsaved(&mut self, unsaved: bool) -> Result<(), String> {
        let before = self.editor_view.view_revision;
        let Some(project) = &mut self.doc_session.project_file else { return Ok(()) };
        if project.state.unsaved == unsaved {
            return Ok(());
        }
        project.state.unsaved = unsaved;
        let written = project.folder.write_state(&project.state);
        self.bump_view_revision();
        // The bump is not a change to compare again. What the mapper did since the check is.
        if let Some(project) = &mut self.doc_session.project_file
            && project.check.seen == Some(before)
        {
            project.check.seen = Some(self.editor_view.view_revision);
        }
        written
    }
}

/// Marks the work in `folder` as not wanted. A folder that another window took meanwhile stays.
fn let_go(data: &Path, folder: &Path) {
    if let Ok(Some((held, mut state))) = WorkingFolder::enter(folder) {
        recovery::archive_copies(data, &folder.join("map"));
        state.unsaved = false;
        let _ = held.write_state(&state);
    }
}

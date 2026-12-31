//! Opening a project file, and making one from the open map, both on the open worker. Everything
//! here gives a normal map in a working folder, which the caller then loads like any other.

use super::content::Reading;
use super::{OpenProject, Roots};
use crate::project_file::moved::MovedQuestion;
use crate::project_file::working::{self, Earlier, State, WorkingFolder};
use crate::project_file::{self, Expected, Finished, LocalPlaces, NeededFile, OpenRequest, Opened, Origin, PackRequest, links, records_of_map, to_osu};
use crate::recovery;
use crate::vst3::Vst3PluginInfo;
use dawsu_foundation::safe_write;
use dawsu_osu_format::OszLimits;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const OPEN_ELSEWHERE: &str = "This project is open in another dawsu! window.";

/// Asked before a project or a map opens that has work dawsu! never saved in its file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectQuestion {
    pub file: PathBuf,
    /// When that work was last written.
    pub written: SystemTime,
    pub(super) work: Work,
}

/// Where the unsaved work is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Work {
    /// The working folder of a project.
    Folder(PathBuf),
    /// The recovery copy of a map without a project.
    Copy { id: String, difficulty: String },
}

impl ProjectQuestion {
    pub(crate) fn of_map(map: PathBuf, copy: &recovery::RecoveryCopy) -> Self {
        let work = Work::Copy { id: copy.id().to_owned(), difficulty: copy.difficulty().to_owned() };
        Self { file: map, written: copy.written(), work }
    }

    /// The name of the difficulty, for a map without a project.
    pub fn difficulty(&self) -> Option<&str> {
        match &self.work {
            Work::Folder(_) => None,
            Work::Copy { difficulty, .. } => Some(difficulty),
        }
    }
}

/// What to do with work that is not in the file.
#[derive(Clone, Debug)]
pub(crate) enum Choice {
    Ask,
    /// Goes on in this working folder.
    Continue(PathBuf),
    /// Opens the file, and lets go of the work in this working folder.
    Saved(PathBuf),
}

/// Why an open ended without a map.
#[derive(Debug)]
pub(crate) enum OpenFailed {
    Error(String),
    Ask(ProjectQuestion),
    AskMoved(MovedQuestion),
}

impl From<String> for OpenFailed {
    fn from(error: String) -> Self {
        Self::Error(error)
    }
}

impl From<&str> for OpenFailed {
    fn from(error: &str) -> Self {
        Self::Error(error.into())
    }
}

/// What the opened map belongs to.
pub(crate) enum Belongs {
    Map,
    /// Another difficulty of the project that is open.
    SameProject,
    Project(Box<OpenProject>),
}

/// A map that is ready to load.
pub(crate) struct Found {
    pub(crate) map: PathBuf,
    /// The recovery copy with its unsaved hits.
    pub(crate) recovery: Option<PathBuf>,
    pub(crate) belongs: Belongs,
    /// The project file that Save project as… made, for when the map has loaded.
    new_file: Option<NewFile>,
    pub(crate) warning: Option<String>,
}

struct NewFile {
    finished: Finished,
    backups: PathBuf,
}

impl Found {
    pub(crate) fn new(map: PathBuf, recovery: Option<PathBuf>, belongs: Belongs) -> Self {
        Self { map, recovery, belongs, new_file: None, warning: None }
    }

    /// The map has loaded. The project file is put in place last, so whatever fails before leaves
    /// the file that was there.
    pub(crate) fn loaded(&mut self) -> Result<(), String> {
        if let Some(NewFile { finished, backups }) = &self.new_file {
            finished.put_in_place(&Expected::Anything, backups)?;
            // From now on there is a file that can offer the unsaved work that came along.
            if let Belongs::Project(project) = &mut self.belongs {
                project.state.unsaved = true;
                project.packed = None;
            }
        }
        // Written down only now: an open that fails leaves no question about work that is not there.
        if let Belongs::Project(project) = &self.belongs
            && project.state.unsaved
            && let Err(error) = project.folder.write_state(&project.state)
        {
            self.warning = Some(self.warning.take().map_or(error.clone(), |before| format!("{before}\n{error}")));
        }
        Ok(())
    }

    /// The map did not load: removes what was made for it.
    pub(crate) fn abandon(self, roots: Option<&Roots>) {
        if self.new_file.is_some()
            && let Some(copy) = &self.recovery
        {
            let _ = std::fs::remove_file(copy);
        }
        self.belongs.abandon(roots);
    }
}

/// What the worker needs to know of this window.
#[derive(Clone)]
pub(crate) struct Here {
    pub(crate) roots: Option<Roots>,
    pub(crate) plugins: Vec<Vst3PluginInfo>,
    /// The working folder that is open in this window.
    pub(crate) own: Option<PathBuf>,
}

/// The open map as Save project as… takes it: what is saved, and copies of what is not.
pub(crate) struct SaveAs {
    pub(crate) target: PathBuf,
    pub(crate) map: PathBuf,
    pub(crate) checkpoint: Option<recovery::Checkpoint>,
    pub(crate) kit: Option<KitCopy>,
    pub(crate) keysounds: Option<Vec<u8>>,
    pub(crate) open_keysounds: Option<PathBuf>,
    /// `None` when the map is not in a project yet.
    pub(crate) origin: Option<Origin>,
}

/// Save Project As copies the unsaved notes and samples through a recovery checkpoint.
/// Only the new working copy should see the drum rows and choices that go with them.
pub(crate) struct KitCopy {
    map: Option<String>,
    enabled: Option<bool>,
    silent: Option<crate::silent_rows::SavedSilentRows>,
    slots: BTreeMap<String, String>,
    hidden: std::collections::BTreeSet<String>,
}

impl KitCopy {
    pub(super) fn from_document(doc: &crate::Document) -> Option<Self> {
        use crate::project::lane_key;
        let hits = doc.composer.hitsounds();
        doc.has_unsaved_full_kit().then(|| Self {
            map: doc.drum_map_json.clone(),
            enabled: doc.drum_view_enabled,
            silent: doc.silent_rows.to_save(),
            slots: hits.lane_slots().map(|(lane, slot)| (lane_key(lane), lane_key(slot))).collect(),
            hidden: hits.hidden_lanes().map(lane_key).collect(),
        })
    }

    fn write(self, roots: &Roots, path: &Path) -> Result<(), String> {
        let mut project = crate::project::Project::load(&roots.projects, None, path)?;
        let mut settings = project.settings.clone();
        settings.drum_map_json = self.map;
        settings.drum_view_enabled = self.enabled;
        settings.silent_rows = self.silent;
        settings.lane_slots = Some(self.slots);
        settings.hidden_lanes = Some(self.hidden);
        project.save(settings)
    }
}

type Progress<'a> = &'a mut dyn FnMut(usize, usize);

impl Here {
    fn roots(&self) -> Result<&Roots, String> {
        self.roots.as_ref().ok_or_else(|| "Project files need dawsu!'s data folder.".into())
    }

    /// Opens a project file, or finds that there is something to ask first.
    pub(crate) fn open_file(&self, file: &Path, choice: Choice, cancel: &dyn Fn() -> bool, progress: Progress<'_>) -> Result<Found, OpenFailed> {
        let roots = self.roots()?;
        if let Choice::Continue(folder) = choice {
            let (held, mut state) = WorkingFolder::enter(&folder)?.ok_or(OPEN_ELSEWHERE)?;
            state.file = file.to_path_buf();
            state.unsaved = true;
            let map = held.path().join("map").join(&state.open_difficulty);
            let copies = recovery::restorable_copies(&roots.data, map.parent().ok_or("Missing mapset folder")?);
            let newest = copies.readable.iter().max_by_key(|copy| copy.created_ms());
            // Unsaved hits can be of another difficulty than the one that was open last.
            let map = newest.map_or(map, |copy| copy.source().to_path_buf());
            let recovery = newest.map(|copy| recovery::pending_path(&roots.data, copy.id())).transpose()?;
            let mut found = Found::new(map, recovery, Belongs::Project(Box::new(OpenProject::new(held, state))));
            found.warning = copies
                .unreadable
                .map(|copy| format!("The recovery copy {} could not be read. If it held unsaved hits of this project, they are missing here.", copy.display()));
            return Ok(found);
        }
        let ids = project_file::ids(file)?;
        let earlier = working::earlier(&roots.data, file, &ids.project, &ids.save, self.own.as_deref())?;
        match (earlier, &choice) {
            (Some(Earlier::Open), _) => return Err(OPEN_ELSEWHERE.into()),
            (Some(Earlier::Unsaved(folder, written)), Choice::Ask) => {
                return Err(OpenFailed::Ask(ProjectQuestion { file: file.to_path_buf(), written, work: Work::Folder(folder) }));
            }
            _ => {}
        }
        let places = links::read(&roots.data, &ids.project).map(|links| links.places()).unwrap_or_default();
        let (held, opened) = self.unpack(file, &ids.project, &places, cancel, progress)?;
        let mut project = self.finish(held, &opened, file.to_path_buf())?;
        if let Choice::Saved(folder) = choice {
            project.replaces = Some(folder);
        }
        Ok(Found::new(opened.map, None, Belongs::Project(Box::new(project))))
    }

    /// A map file that is opened directly: one in a working folder is opened with its project.
    pub(crate) fn belongs(&self, map: &Path, recovered: bool) -> Result<Belongs, String> {
        let Some(roots) = &self.roots else { return Ok(Belongs::Map) };
        let Some(folder) = working::containing(&roots.data, map) else { return Ok(Belongs::Map) };
        if self.own.as_ref().is_some_and(|own| own.file_name() == folder.file_name()) {
            return Ok(Belongs::SameProject);
        }
        let (held, mut state) = WorkingFolder::enter(&folder)?.ok_or(OPEN_ELSEWHERE)?;
        state.unsaved |= recovered;
        let mut project = OpenProject::new(held, state);
        if !project.state.unsaved {
            project.packed = Some(read_content(roots, map)?);
        }
        Ok(Belongs::Project(Box::new(project)))
    }

    /// Packs the open map as it was last saved, and opens that with the unsaved work. The map and
    /// its records are only read. Once the map has loaded, the file goes to its place: from then on
    /// a crash leaves something to open, which offers the work.
    pub(crate) fn save_as(&self, request: SaveAs, cancel: &dyn Fn() -> bool, progress: Progress<'_>) -> Result<Found, String> {
        let roots = self.roots()?;
        let source = request.map.parent().ok_or("Missing mapset folder")?;
        if working::is_open_elsewhere(&roots.data, &request.target, self.own.as_deref()) {
            return Err(format!("{} is open in another dawsu! window. Choose another name.", dawsu_foundation::display_path(&request.target)));
        }
        // A file that is replaced goes to the backups of the project it is of.
        let replaced = project_file::ids(&request.target).map_or_else(|_| "replaced".to_owned(), |ids| ids.project);
        let backups = roots.data.join("backups").join("projects").join(replaced);
        let (packed, finished) = {
            let _lock = crate::original_snapshot::lock(&roots.data, source)?;
            if let Some(copy) = &request.checkpoint
                && !copy.fits(&std::fs::read(&request.map).map_err(|e| e.to_string())?)
            {
                return Err("The map changed on disk since you opened it. Press Keep my edits or Reload from disk at the bottom first.".into());
            }
            let open_keysounds = request.open_keysounds.as_deref();
            let pack = PackRequest { map: &request.map, roots: roots.as_ref(), open_keysounds, origin: request.origin.as_ref(), plugins: &self.plugins };
            project_file::pack_beside(&pack, &request.target, cancel, progress)?
        };
        let id = packed.origin.project_id.clone();
        let mut places = links::read(&roots.data, &id).map(|links| links.places()).unwrap_or_default();
        places.extend(packed.places);
        let (held, opened) = self.unpack(finished.path(), &id, &places, cancel, progress)?;
        let project = self.finish(held, &opened, request.target)?;
        let made = (|| {
            if let Some(kit) = request.kit {
                kit.write(roots, &opened.map)?;
            }
            if let Some(keysounds) = &request.keysounds {
                let [record, _] = records_of_map(&roots.as_ref(), &opened.map);
                std::fs::create_dir_all(record.parent().ok_or("A record has no folder.")?).map_err(|e| e.to_string())?;
                safe_write::write_new(&record, keysounds).map_err(|e| e.to_string())?;
            }
            links::remember(&roots.data, &id, &places)?;
            if request.origin.is_none() {
                let working = opened.map.parent().ok_or("Missing mapset folder")?;
                links::remember_export(&roots.data, &id, to_osu::made_from(source, working, &opened.origin)?)?;
            }
            request.checkpoint.map(|copy| copy.moved_to(&opened.map).write(&roots.data)).transpose()
        })();
        match made {
            Ok(offer) => {
                let recovery = offer.map(|offer| recovery::pending_path(&roots.data, &offer.id)).transpose()?;
                let mut found = Found::new(opened.map, recovery, Belongs::Project(Box::new(project)));
                found.new_file = Some(NewFile { finished, backups });
                Ok(found)
            }
            Err(error) => {
                project.abandon(roots);
                Err(error)
            }
        }
    }

    fn unpack(
        &self,
        file: &Path,
        project_id: &str,
        places: &BTreeMap<NeededFile, PathBuf>,
        cancel: &dyn Fn() -> bool,
        progress: Progress<'_>,
    ) -> Result<(WorkingFolder, Opened), String> {
        let roots = self.roots()?;
        let held = WorkingFolder::reserve(&roots.data, project_id)?;
        let places = LocalPlaces { plugins: &self.plugins, files: Some(places) };
        let request = OpenRequest { file, folder: held.path(), roots: roots.as_ref(), places, limits: OszLimits::default() };
        match project_file::open_project(&request, cancel, progress) {
            Ok(opened) => Ok((held, opened)),
            Err(error) => {
                let _ = held.remove(&roots.as_ref());
                Err(error)
            }
        }
    }

    /// Writes the state of a folder that was just unpacked.
    fn finish(&self, held: WorkingFolder, opened: &Opened, file: PathBuf) -> Result<OpenProject, String> {
        let roots = self.roots()?;
        let open = opened.map.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let mut project = OpenProject::new(held, State::new(file, opened.save_id.clone(), opened.origin.clone(), open));
        project.fresh = true;
        let written = project.folder.write_state(&project.state).and_then(|()| read_content(roots, &opened.map));
        match written {
            Ok(content) => {
                project.packed = Some(content);
                Ok(project)
            }
            Err(error) => {
                project.abandon(roots);
                Err(error)
            }
        }
    }
}

fn read_content(roots: &Roots, map: &Path) -> Result<super::content::Content, String> {
    let folder = map.parent().ok_or("Missing mapset folder")?.canonicalize().map_err(|e| e.to_string())?;
    Ok(Reading { roots: roots.clone(), folder, open: None, open_keysounds: None }.read())
}

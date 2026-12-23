//! Opening a project file, and making one from the open map, both on the open worker. Everything
//! here gives a normal map in a working folder, which the caller then loads like any other.

use super::content::Reading;
use super::{OpenProject, Roots};
use crate::project_file::working::{self, Earlier, State, WorkingFolder};
use crate::project_file::{self, Expected, LocalPlaces, NeededFile, OpenRequest, Opened, Origin, PackRequest, links, records_of_map};
use crate::recovery;
use crate::vst3::Vst3PluginInfo;
use dawsu_foundation::safe_write;
use dawsu_osu_format::OszLimits;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const OPEN_ELSEWHERE: &str = "This project is open in another dawsu! window.";

/// Asked before a project opens that has work dawsu! never saved in its file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectQuestion {
    pub file: PathBuf,
    /// When that work was last written.
    pub written: SystemTime,
    pub(super) folder: PathBuf,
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
    pub(crate) keysounds: Option<Vec<u8>>,
    pub(crate) open_keysounds: Option<PathBuf>,
    /// `None` when the map is not in a project yet.
    pub(crate) origin: Option<Origin>,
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
            let recovery = newest_copy(&roots.data, &map)?;
            // Unsaved hits can be of another difficulty than the one that was open last.
            let map = recovery.as_ref().map_or(map, |copy| copy.1.clone());
            return Ok(Found { map, recovery: recovery.map(|copy| copy.0), belongs: Belongs::Project(Box::new(OpenProject::new(held, state))) });
        }
        let ids = project_file::ids(file)?;
        let earlier = working::earlier(&roots.data, file, &ids.project, &ids.save, self.own.as_deref())?;
        match (earlier, &choice) {
            (Some(Earlier::Open), _) => return Err(OPEN_ELSEWHERE.into()),
            (Some(Earlier::Unsaved(folder, written)), Choice::Ask) => {
                return Err(OpenFailed::Ask(ProjectQuestion { file: file.to_path_buf(), written, folder }));
            }
            _ => {}
        }
        let places = links::read(&roots.data, &ids.project).map(|links| links.places()).unwrap_or_default();
        let (held, opened) = self.unpack(file, &ids.project, &places, cancel, progress)?;
        let mut project = self.finish(held, &opened, file.to_path_buf(), false)?;
        if let Choice::Saved(folder) = choice {
            project.replaces = Some(folder);
        }
        Ok(Found { map: opened.map, recovery: None, belongs: Belongs::Project(Box::new(project)) })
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

    /// Saves the open map as a project file, as it was last saved, and opens that with the unsaved
    /// work. The map and its records are only read. The file comes first: from then on a crash
    /// leaves something to open, which offers the work.
    pub(crate) fn save_as(&self, request: SaveAs, cancel: &dyn Fn() -> bool, progress: Progress<'_>) -> Result<Found, String> {
        let roots = self.roots()?;
        let source = request.map.parent().ok_or("Missing mapset folder")?;
        if working::is_open_elsewhere(&roots.data, &request.target, self.own.as_deref()) {
            return Err(format!("{} is open in another dawsu! window. Choose another name.", dawsu_foundation::display_path(&request.target)));
        }
        // A file that is replaced goes to the backups of the project it is of.
        let replaced = project_file::ids(&request.target).map_or_else(|_| "replaced".to_owned(), |ids| ids.project);
        let backups = roots.data.join("backups").join("projects").join(replaced);
        let packed = {
            let _lock = crate::original_snapshot::lock(&roots.data, source)?;
            let open_keysounds = request.open_keysounds.as_deref();
            let pack = PackRequest { map: &request.map, roots: roots.as_ref(), open_keysounds, origin: request.origin.as_ref(), plugins: &self.plugins };
            project_file::save_project(&pack, &request.target, &Expected::Anything, &backups, cancel, progress)?.0
        };
        let id = packed.origin.project_id.clone();
        let mut places = links::read(&roots.data, &id).map(|links| links.places()).unwrap_or_default();
        places.extend(packed.places);
        let (held, opened) = self.unpack(&request.target, &id, &places, cancel, progress)?;
        let project = self.finish(held, &opened, request.target, true)?;
        let made = (|| {
            if let Some(keysounds) = &request.keysounds {
                let [record, _] = records_of_map(&roots.as_ref(), &opened.map);
                std::fs::create_dir_all(record.parent().ok_or("A record has no folder.")?).map_err(|e| e.to_string())?;
                safe_write::write_new(&record, keysounds).map_err(|e| e.to_string())?;
            }
            let map_folder = request.origin.is_none().then_some(source);
            links::remember(&roots.data, &id, &places, map_folder)?;
            request.checkpoint.map(|copy| copy.moved_to(&opened.map).write(&roots.data)).transpose()
        })();
        match made {
            Ok(offer) => {
                let recovery = offer.map(|offer| recovery::pending_path(&roots.data, &offer.id)).transpose()?;
                Ok(Found { map: opened.map, recovery, belongs: Belongs::Project(Box::new(project)) })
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

    /// Writes the state of a folder that was just unpacked. `unsaved` when work goes into it that
    /// the file does not have.
    fn finish(&self, held: WorkingFolder, opened: &Opened, file: PathBuf, unsaved: bool) -> Result<OpenProject, String> {
        let roots = self.roots()?;
        let open = opened.map.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let mut project = OpenProject::new(held, State::new(file, opened.save_id.clone(), opened.origin.clone(), open));
        project.state.unsaved = unsaved;
        project.fresh = true;
        let written = project.folder.write_state(&project.state).and_then(|()| read_content(roots, &opened.map));
        match written {
            Ok(content) => {
                project.packed = (!project.state.unsaved).then_some(content);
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

/// The newest recovery copy of a difficulty beside `map`: its file, and the map it is of.
fn newest_copy(data: &Path, map: &Path) -> Result<Option<(PathBuf, PathBuf)>, String> {
    let folder = map.parent().ok_or("Missing mapset folder")?;
    let copies = recovery::restorable_copies(data, folder)?;
    let Some(newest) = copies.iter().max_by_key(|copy| copy.created_ms()) else { return Ok(None) };
    Ok(Some((recovery::pending_path(data, newest.id())?, newest.source().to_path_buf())))
}

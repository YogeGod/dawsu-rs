//! New folder in the Media Pool: which places allow one, and the worker that makes it.

use crate::Application;
use crate::media_pool::{MediaLocation, MediaPoolCache, resolve_location_root};
use dawsu_media_pool::{create_media_folder, normalize_root_key};
use std::path::PathBuf;
use std::sync::mpsc;

pub use dawsu_media_pool::folder_name_problem;

/// Why `location` takes no new folder now.
pub fn new_folder_block(app: &Application, location: &MediaLocation) -> Option<&'static str> {
    // Such a task can be writing the mapset or packing the project.
    let waits = matches!(location, MediaLocation::Mapset) && (app.is_busy() || app.is_mapset_busy());
    waits.then_some("Wait for the task to finish.")
}

/// The media folder as it was when the mapper asked for a new folder in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderPlace {
    location: MediaLocation,
    root: PathBuf,
    root_key: String,
    /// Mapset: the open difficulty and its generation, for a reopened one has the same path.
    map: Option<(PathBuf, u64)>,
}

impl FolderPlace {
    pub fn now(app: &Application, location: &MediaLocation) -> Result<Self, String> {
        let root = resolve_location_root(app, location)?;
        Ok(Self { location: location.clone(), root_key: normalize_root_key(&root), root, map: Self::map(app, location) })
    }

    fn map(app: &Application, location: &MediaLocation) -> Option<(PathBuf, u64)> {
        app.document().filter(|_| matches!(location, MediaLocation::Mapset)).map(|d| (d.path.clone(), app.document_generation()))
    }

    /// Whether `location` still is this folder.
    pub fn is_current(&self, app: &Application, location: &MediaLocation) -> bool {
        *location == self.location && self.map == Self::map(app, location) && resolve_location_root(app, location).is_ok_and(|root| root == self.root)
    }
}

/// A folder being made on a worker.
pub struct NewFolderJob {
    rx: mpsc::Receiver<Result<String, String>>,
}

impl NewFolderJob {
    /// Makes `name` in `parent` (a path under the place, empty for the place itself), then reads
    /// the place again while its list stays on show.
    pub fn start(app: &mut Application, place: &FolderPlace, parent: String, name: String, pool: MediaPoolCache) -> Result<Self, String> {
        if let Some(problem) = folder_name_problem(&name).or_else(|| new_folder_block(app, &place.location)) {
            return Err(problem.into());
        }
        if !place.is_current(app, &place.location) {
            return Err("The sample folder changed. Open New folder again.".into());
        }
        // In a project the folder is work that its file does not have yet.
        let mark = if place.location == MediaLocation::Mapset { app.project_folder_starts()? } else { None };
        let (tx, rx) = mpsc::channel();
        let (root, key) = (place.root.clone(), place.root_key.clone());
        let work = move || {
            let made = create_media_folder(&root, &key, &parent, &name);
            // From here, so that the folder also shows when the mapper went to another place meanwhile.
            // Before the answer, so that whoever gets it sees the new reading under way.
            if made.is_ok() {
                pool.refresh(root);
            }
            let _ = tx.send(made);
            drop(mark);
        };
        std::thread::Builder::new().name("dawsu-new-folder".into()).spawn(work).map_err(|e| format!("The folder could not be made: {e}"))?;
        Ok(Self { rx })
    }

    /// The new folder's path under the place, once it is made. `None` while it runs.
    pub fn try_take(&self) -> Option<Result<String, String>> {
        match self.rx.try_recv() {
            Ok(made) => Some(made),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err("Making the folder stopped. Press Refresh and look whether it is there.".into())),
        }
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/media_pool_folders.rs"]
mod tests;

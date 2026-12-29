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
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn wait<T>(mut ready: impl FnMut() -> Option<T>) -> T {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            if let Some(value) = ready() {
                return value;
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_new_folder_goes_only_into_a_place_that_is_still_set_up() {
        let scratch = dawsu_test_support::Scratch::new("new-folder-places");
        let (lib, own, stranger) = (scratch.path("lib"), scratch.path("own"), scratch.path("stranger"));
        for dir in [&lib, &own, &stranger] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.update_preferences(|p| {
            p.hitsound_library = Some(lib.clone());
            p.custom_media_folders = vec![own.clone()];
        });
        let pool = MediaPoolCache::new(scratch.path("cache"));
        assert!(FolderPlace::now(&app, &MediaLocation::Mapset).is_err(), "no map is open");
        assert!(FolderPlace::now(&app, &MediaLocation::Custom { path: stranger.clone() }).is_err(), "never added by the user");

        for (location, root) in [(MediaLocation::HitsoundLibrary, &lib), (MediaLocation::Custom { path: own.clone() }, &own)] {
            let place = FolderPlace::now(&app, &location).unwrap();
            let job = NewFolderJob::start(&mut app, &place, String::new(), "New".into(), pool.clone()).unwrap();
            assert_eq!(wait(|| job.try_take()), Ok("New".into()));
            assert!(root.join("New").is_dir());
            // The list has it with no further call.
            wait(|| pool.snapshot(root).index.filter(|index| index.folders() == ["New"]));
        }

        let place = FolderPlace::now(&app, &MediaLocation::HitsoundLibrary).unwrap();
        app.update_preferences(|p| p.hitsound_library = Some(stranger.clone()));
        assert!(!place.is_current(&app, &MediaLocation::HitsoundLibrary));
        assert!(NewFolderJob::start(&mut app, &place, String::new(), "Late".into(), pool).is_err());
        assert_eq!(std::fs::read_dir(&stranger).unwrap().count(), 0);
        assert!(!lib.join("Late").exists());
    }
}

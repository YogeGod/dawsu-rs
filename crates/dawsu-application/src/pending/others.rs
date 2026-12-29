//! What the rest of the mapset needs, as a worker last read it: a new drum sound looks here, so the
//! editor thread reads no difficulty, project or recovery copy. It can be out of date. The write looks
//! at the files themselves (`shared::check_replacements`, `check_indexes_free`), and a refusal there
//! brings this up to date.

use super::shared::{Mapset, Needs};
use super::{Pending, listing};
use crate::layers;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// One look at the mapset.
#[derive(Debug)]
pub(crate) struct Seen {
    pub(crate) needs: Needs,
    pub(crate) files: Vec<String>,
    /// The indexes and names that all difficulties and storyboards use.
    pub(crate) reserved: (BTreeSet<u32>, BTreeSet<String>),
}

#[derive(Debug)]
struct Place {
    data_root: PathBuf,
    projects: Option<PathBuf>,
    /// The open difficulty.
    open: PathBuf,
}

impl Place {
    fn read(&self) -> Result<Seen, String> {
        let root = self.open.parent().ok_or("Missing mapset folder")?;
        let files = listing(root, &Pending::default())?;
        let read = layers::read_beatmap_files(root, &files)?;
        let reserved = layers::reservations_in(read.iter().map(|(name, read)| (name.as_str(), read)))?;
        let mapset = Mapset { root, data_root: &self.data_root, projects: self.projects.as_deref(), written: &[self.open.as_path()] };
        Ok(Seen { needs: mapset.needs(&files, &read), files, reserved })
    }
}

#[derive(Debug, Default)]
struct Shelf {
    place: Option<Arc<Place>>,
    seen: Option<Result<Arc<Seen>, String>>,
    /// Looks are numbered, so an older one that ends late does not take the place of a newer one.
    started: u64,
    kept: u64,
    in_background: bool,
    followed: Option<u64>,
}

/// Shared by all clones of the open mapset's [`Pending`], so a write job can look again, too.
#[derive(Clone, Debug, Default)]
pub(crate) struct Others(Arc<Mutex<Shelf>>);

struct InBackground(Others);

impl Drop for InBackground {
    fn drop(&mut self) {
        self.0.shelf().in_background = false;
    }
}

impl Others {
    fn shelf(&self) -> MutexGuard<'_, Shelf> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn place(&self, data_root: &Path, projects: Option<&Path>, open: &Path) {
        self.shelf().place = Some(Arc::new(Place { data_root: data_root.to_owned(), projects: projects.map(Path::to_owned), open: open.to_owned() }));
    }

    /// Reads the mapset. For a worker.
    pub(crate) fn look(&self) {
        let (place, turn) = {
            let mut shelf = self.shelf();
            let Some(place) = shelf.place.clone() else { return };
            shelf.started += 1;
            (place, shelf.started)
        };
        let seen = place.read().map(Arc::new);
        let mut shelf = self.shelf();
        if turn > shelf.kept {
            shelf.kept = turn;
            shelf.seen = Some(seen);
        }
    }

    /// Looks again on a thread of its own, unless one does already.
    fn look_in_background(&self) {
        if std::mem::replace(&mut self.shelf().in_background, true) {
            return;
        }
        let done = InBackground(self.clone());
        std::thread::spawn(move || done.0.look());
    }

    /// Looks again in the background when the difficulties changed since `revision` of the watch.
    pub(crate) fn follow(&self, revision: u64) {
        {
            let mut shelf = self.shelf();
            if shelf.in_background || shelf.followed == Some(revision) {
                return;
            }
            shelf.followed = Some(revision);
        }
        self.look_in_background();
    }

    /// The last look. When that one failed, the next try can find the mapset repaired.
    pub(crate) fn seen(&self) -> Result<Arc<Seen>, String> {
        let seen = self.shelf().seen.clone();
        let seen = seen.unwrap_or_else(|| Err("dawsu! is still reading the other difficulties. Try again in a moment.".into()));
        if seen.is_err() {
            self.look_in_background();
        }
        seen
    }
}

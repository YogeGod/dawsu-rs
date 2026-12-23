//! Export to osu!: puts what a saved project plays into its map in osu!. [`plan`] only reads and
//! lists every difficulty and sound, [`write`] writes exactly that plan.
//!
//! A difficulty that osu! did not change is replaced by the project's file. One that changed there
//! keeps its objects, and only takes the hitsounds. A sound is replaced only when it is still the
//! one the project came with or put there itself.

mod copy;
mod plan;
mod sounds;
mod write;

pub(crate) use plan::plan;
pub(crate) use write::write;

use super::links::Exported;
use super::{DataRoots, Origin};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// What the mapper chose in the window.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choices {
    /// Difficulties switched on or off by hand, by their file name in the project.
    pub difficulties: BTreeMap<String, bool>,
    /// Also replace the sounds in osu! that are not the project's ([`Plan::conflicts`]).
    pub replace_sounds: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// osu! has the file the project came with or last wrote: the whole file is written.
    Same,
    /// osu! has other objects or settings: only the hitsounds are written.
    Changed,
    /// osu! does not have it.
    Missing,
    /// The project does not have it. It stays as it is.
    OnlyInOsu,
}

/// One difficulty of the project or of the map in osu!.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// The file name in the project, or in osu! for [`State::OnlyInOsu`].
    pub file: String,
    pub name: String,
    pub state: State,
    pub chosen: bool,
    /// Exporting it changes the file in osu!.
    pub changes: bool,
    /// Hits of the project with no object at their time in osu!.
    pub no_object: usize,
    /// Hits that do not fit the object there, which keeps its sound.
    pub left_out: usize,
    /// Why it cannot be exported.
    pub problem: Option<String>,
}

/// Everything an Export would do.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub difficulties: Vec<Row>,
    /// Sounds that osu! gets, by name.
    pub added: Vec<String>,
    pub replaced: Vec<String>,
    /// Sounds in osu! with other content than the project came with or put there.
    pub conflicts: Vec<String>,
    /// Sounds in osu! that the exported difficulties play there, but not in the project.
    pub still_play: Vec<String>,
    /// Earlier sounds of the project that are still in osu!.
    pub leftovers: Vec<String>,
    replace_sounds: bool,
    writes: Vec<FileWrite>,
    /// The difficulties written as a whole: the file name in the project, and the path in osu!.
    whole: Vec<(String, PathBuf)>,
    exported: Exported,
}

impl Plan {
    /// Sounds in osu! are in the way, and the mapper has not chosen to replace them.
    pub fn blocked(&self) -> bool {
        !self.conflicts.is_empty() && !self.replace_sounds
    }

    pub fn can_export(&self) -> bool {
        !self.blocked() && self.difficulties.iter().any(|row| row.chosen)
    }

    /// How many difficulties change in osu!.
    pub fn changed_difficulties(&self) -> usize {
        self.difficulties.iter().filter(|row| row.chosen && row.changes).count()
    }
}

/// A file in osu! as it is, and as it will be.
#[derive(Clone, Debug)]
struct FileWrite {
    path: PathBuf,
    before: Option<Vec<u8>>,
    after: Vec<u8>,
}

#[derive(Clone, Copy)]
pub(crate) struct Request<'a> {
    /// The canonical folder with the project's map.
    pub(crate) project: &'a Path,
    /// The canonical folder of the map in osu!.
    pub(crate) folder: &'a Path,
    pub(crate) origin: &'a Origin,
    pub(crate) roots: DataRoots<'a>,
    /// The osu! default sounds, for a hit that needs a new mixed sound.
    pub(crate) defaults: &'a Path,
}

type Cancel<'a> = &'a dyn Fn() -> bool;

const CANCELLED: &str = "Export was cancelled.";

/// The canonical `folder`, when it is there and not one that dawsu! keeps for itself. [`plan`]
/// refuses one without a difficulty.
pub(crate) fn check_folder(data: &Path, folder: &Path) -> Result<PathBuf, String> {
    let folder = folder.canonicalize().map_err(|_| format!("The folder is not there: {}", dawsu_foundation::display_path(folder)))?;
    if data.canonicalize().is_ok_and(|data| folder.starts_with(data)) {
        return Err("That is one of dawsu!'s own folders. Choose the map's folder in osu!'s Songs folder.".into());
    }
    Ok(folder)
}

fn is_difficulty(name: &str) -> bool {
    !name.contains('/') && Path::new(name).extension().is_some_and(|e| e.eq_ignore_ascii_case("osu"))
}

//! Export to osu!: puts what a saved project plays into its map in osu!. [`plan`] only reads and
//! lists every difficulty and sound, [`write`] writes exactly that plan.
//!
//! A difficulty that osu! did not change is replaced by the project's file. One that changed there
//! keeps its objects, and only takes the hitsounds. Hits that changed there since the last Export
//! stay, unless the mapper gives the project the say. A sound is replaced only when it is still the
//! one the project came with or put there itself. Whatever else would sound different in osu! is
//! named first, and the mapper has to agree.

mod copy;
mod newer;
mod plan;
mod sounds;
mod write;

pub(crate) use plan::plan;
pub(crate) use write::write;

use super::links::{Exported, ExportedDifficulty};
use super::{DataRoots, Origin};
use dawsu_foundation::digest::sha256_hex;
use dawsu_hitsounding::copy::own_changes::OwnChanges;
use dawsu_osu_format::OsuFile;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// What the mapper chose in the window.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choices {
    /// Difficulties switched on or off by hand, by their file name in the project.
    pub difficulties: BTreeMap<String, bool>,
    /// What the mapper agreed to, of [`Plan::to_agree`]. Anything new asks again.
    pub agreed: BTreeSet<String>,
    /// Difficulties where the project replaces the hits and timed sounds that changed in osu!, by their
    /// file name in the project.
    pub replace: BTreeSet<String>,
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
    /// Timed sounds that only osu! has. They stay.
    pub timed_in_osu: usize,
    /// Timed sounds of the project that the mapper took away in osu!. They stay away.
    pub timed_deleted: usize,
    /// Hits that changed in osu! since the last Export, and stay.
    pub kept: usize,
    /// It has such hits or timed sounds, and the mapper lets the project replace them.
    pub replaced: bool,
    /// It has hitsounds in osu! that the project's would replace, and dawsu! does not know which are
    /// newer. It is off until the mapper switches it on.
    pub unsure: bool,
    /// Why it cannot be exported.
    pub problem: Option<String>,
}

impl Row {
    /// A difficulty that nothing happens to.
    pub fn new(file: String, name: String, state: State) -> Self {
        Self {
            file,
            name,
            state,
            chosen: false,
            changes: false,
            no_object: 0,
            left_out: 0,
            timed_in_osu: 0,
            timed_deleted: 0,
            kept: 0,
            replaced: false,
            unsure: false,
            problem: None,
        }
    }
}

/// "12 hits changed in osu! stay."
pub fn hits_that_stay(count: usize) -> String {
    if count == 1 { "1 hit changed in osu! stays.".into() } else { format!("{count} hits changed in osu! stay.") }
}

/// A difficulty or storyboard that is not exported, but plays a sound that is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Affected {
    pub difficulty: String,
    pub sounds: Vec<String>,
}

/// Everything an Export would do.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub difficulties: Vec<Row>,
    /// Nothing in the folder is known from the project, so it can be another map. No difficulty is
    /// switched on by itself then.
    pub unknown_map: bool,
    /// Sounds that osu! gets, by name.
    pub added: Vec<String>,
    pub replaced: Vec<String>,
    /// Sounds in osu! with other content than the project came with or put there. The Export
    /// replaces them.
    pub conflicts: Vec<String>,
    /// Difficulties that stay as they are, but will sound different.
    pub affected: Vec<Affected>,
    /// Sounds in osu! that the exported difficulties play there, but not in the project.
    pub still_play: Vec<String>,
    /// Earlier sounds of the project that are still in osu!.
    pub leftovers: Vec<String>,
    agreed: BTreeSet<String>,
    writes: Vec<FileWrite>,
    /// The difficulties and storyboards in osu! that are not written, with the SHA-256 they had. What
    /// the window says about them holds only for that.
    stays: Vec<(PathBuf, String)>,
    /// The difficulties written as a whole: the file name in the project, and the path in osu!.
    whole: Vec<(String, PathBuf)>,
    exported: Exported,
}

impl Plan {
    /// What the Export changes in osu! besides the project's own things. The mapper has to agree.
    pub fn to_agree(&self) -> BTreeSet<String> {
        let affected = self.affected.iter().flat_map(|other| other.sounds.iter().map(move |sound| format!("{sound} in {}", other.difficulty)));
        self.conflicts.iter().cloned().chain(affected).collect()
    }

    pub fn blocked(&self) -> bool {
        !self.to_agree().is_subset(&self.agreed)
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
    /// The open difficulty, when its keysound project is not in dawsu!'s own place.
    pub(crate) open_keysounds: Option<(&'a str, &'a Path)>,
}

type Cancel<'a> = &'a dyn Fn() -> bool;

const CANCELLED: &str = "Export was cancelled.";

/// What `folder` holds when its map becomes the project in `project`: the same as after an Export,
/// so that the first one knows which timed sounds there are the project's, and what changed since.
pub(crate) fn made_from(folder: &Path, project: &Path, origin: &Origin) -> Result<Exported, String> {
    let (mut difficulties, mut versions) = (BTreeMap::new(), BTreeMap::new());
    for (name, sha256) in origin.imported.iter().filter(|(name, _)| is_difficulty(name)) {
        let bytes = std::fs::read(project.join(name)).map_err(|e| format!("Reading {name}: {e}"))?;
        let timed = copy::timed(&OsuFile::read(bytes.clone()).file);
        versions.insert(sha256_hex(&bytes), (bytes, OwnChanges::default()));
        difficulties.insert(name.clone(), ExportedDifficulty { sha256: sha256.clone(), whole: true, timed });
    }
    Ok(Exported { folder: folder.to_path_buf(), difficulties, sounds: BTreeMap::new(), versions })
}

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
    has_ending(name, "osu")
}

fn is_storyboard(name: &str) -> bool {
    has_ending(name, "osb")
}

/// A file right in the map's folder.
fn has_ending(name: &str, ending: &str) -> bool {
    !name.contains('/') && Path::new(name).extension().is_some_and(|e| e.eq_ignore_ascii_case(ending))
}

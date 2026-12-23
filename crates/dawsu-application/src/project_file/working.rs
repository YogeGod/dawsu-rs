//! The folder a project is worked on in, `open-projects/<project ID>-<random>/`: the mapset in
//! `map/`, and `state.json`. A lock file beside the folder is held for as long as the project is
//! open, so two windows never share one folder and the clean-up leaves a folder in use alone.
//!
//! The lock is beside the folder, not in it, so that it can be taken before the folder is made.

use super::{DataRoots, Origin, stores, valid_id};
use crate::practice::same_normalized_path;
use crate::recovery;
use dawsu_foundation::safe_write;
use dawsu_sound_sets::library::new_id;
use serde::{Deserialize, Serialize};
use std::fs::{File, OpenOptions, TryLockError};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const FOLDER: &str = "open-projects";
const STATE: &str = "state.json";
const VERSION: u32 = 1;
/// How many folders without unsaved work are kept.
const KEPT: usize = 5;
/// The ending of a [`ScratchFile`].
const SCRATCH: &str = "copy";
/// A temporary file this old was left by a crash: a save that runs keeps writing to its own.
pub(super) const LEFT_BEHIND: Duration = Duration::from_secs(60 * 60);

/// What a working folder belongs to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct State {
    version: u32,
    /// The project file.
    pub(crate) file: PathBuf,
    /// The version of the file this folder was opened from or last saved to. `None` until a new
    /// project is saved for the first time.
    pub(crate) save_id: Option<String>,
    pub(crate) origin: Origin,
    /// The `.osu` file that is open.
    pub(crate) open_difficulty: String,
    /// The folder has work that is not in the file.
    pub(crate) unsaved: bool,
}

impl State {
    pub(crate) fn new(file: PathBuf, save_id: Option<String>, origin: Origin, open_difficulty: String) -> Self {
        let unsaved = save_id.is_none();
        Self { version: VERSION, file, save_id, origin, open_difficulty, unsaved }
    }
}

/// A working folder this window holds. Dropping it lets the folder go.
#[derive(Debug)]
pub(crate) struct WorkingFolder {
    folder: PathBuf,
    _lock: File,
}

/// Earlier work on a project file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Earlier {
    /// It is open in another window now.
    Open,
    /// This folder has work that is not in the file, last written at this time.
    Unsaved(PathBuf, SystemTime),
}

fn lock_path(folder: &Path) -> PathBuf {
    let mut name = folder.file_name().unwrap_or_default().to_owned();
    name.push(".lock");
    folder.with_file_name(name)
}

/// The folder's lock, or `None` while another window holds it.
fn try_lock(folder: &Path) -> Result<Option<File>, String> {
    let path = lock_path(folder);
    let failed = |e: std::io::Error| format!("Locking {}: {e}", path.display());
    let file = OpenOptions::new().create(true).truncate(false).read(true).write(true).open(&path).map_err(failed)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(e)) => Err(failed(e)),
    }
}

/// The folder's lock, or `None` when another window has the folder open. The clean-up of another
/// window takes each lock for a moment, so this asks a few times.
fn take_lock(folder: &Path) -> Result<Option<File>, String> {
    for wait in [20, 80, 200] {
        if let Some(lock) = try_lock(folder)? {
            return Ok(Some(lock));
        }
        std::thread::sleep(Duration::from_millis(wait));
    }
    try_lock(folder)
}

/// `None` when the folder has no state yet: it was never finished.
fn read_state(folder: &Path) -> Result<Option<State>, String> {
    let Some(bytes) = stores::read(&folder.join(STATE))? else { return Ok(None) };
    let state: State = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if state.version != VERSION { Err(format!("Unsupported version {}.", state.version)) } else { Ok(Some(state)) }
}

/// The folders in `open-projects`, held or not.
fn folders(data: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(data.join(FOLDER)) else { return Vec::new() };
    entries.filter_map(Result::ok).filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir())).map(|entry| entry.path()).collect()
}

impl WorkingFolder {
    /// Takes a new folder name for the project. The folder itself is not made yet.
    pub(crate) fn reserve(data: &Path, project_id: &str) -> Result<Self, String> {
        if !valid_id(project_id) {
            return Err("The project has no valid ID.".into());
        }
        let root = data.join(FOLDER);
        std::fs::create_dir_all(&root).map_err(|e| format!("Creating {}: {e}", root.display()))?;
        let folder = root.join(format!("{project_id}-{}", &new_id("open")[..8]));
        match try_lock(&folder)? {
            Some(lock) if !folder.exists() => Ok(Self { folder, _lock: lock }),
            _ => Err(format!("{} is there already.", folder.display())),
        }
    }

    /// Takes a folder that is there, or `None` while another window has it open.
    pub(crate) fn enter(folder: &Path) -> Result<Option<(Self, State)>, String> {
        let missing = || format!("The project's working folder {} is gone.", dawsu_foundation::display_path(folder));
        if !folder.is_dir() {
            return Err(missing());
        }
        let Some(lock) = take_lock(folder)? else { return Ok(None) };
        let held = Self { folder: folder.to_path_buf(), _lock: lock };
        // Asked again under the lock: the clean-up may just have removed it.
        let state = read_state(folder).map_err(|e| format!("The project's working folder could not be read: {e}"))?.ok_or_else(missing)?;
        Ok(Some((held, state)))
    }

    pub(crate) fn path(&self) -> &Path {
        &self.folder
    }

    pub(crate) fn write_state(&self, state: &State) -> Result<(), String> {
        safe_write::write_new(&self.folder.join(STATE), &stores::encode(state)?).map_err(|e| format!("Writing the project's state: {e}"))
    }

    /// Whether `path` is in this folder.
    pub(crate) fn holds(&self, path: &Path) -> bool {
        containing_in(self.folder.parent(), path).is_some_and(|folder| folder.file_name() == self.folder.file_name())
    }

    /// Removes the folder and every record dawsu! keeps for it.
    pub(crate) fn remove(self, roots: &DataRoots<'_>) -> Result<(), String> {
        // Without a state nobody opens the folder, and the next clean-up finishes what this one can't.
        let state = self.folder.join(STATE);
        gone(std::fs::remove_file(&state), &state)?;
        // Then the records: they are named after the folder, and without it nothing finds them.
        if let Ok(map) = self.folder.join("map").canonicalize() {
            for record in stores::records(roots, &map) {
                gone(if record.is_dir() { std::fs::remove_dir_all(&record) } else { std::fs::remove_file(&record) }, &record)?;
            }
        }
        gone(std::fs::remove_dir_all(&self.folder), &self.folder)?;
        let lock = lock_path(&self.folder);
        gone(std::fs::remove_file(&lock), &lock)
    }
}

fn gone(removed: std::io::Result<()>, path: &Path) -> Result<(), String> {
    match removed {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(format!("Removing {}: {e}", path.display())),
        _ => Ok(()),
    }
}

/// A file beside the working folders that is removed again when this is dropped.
pub(crate) struct ScratchFile(pub(crate) PathBuf);

impl Drop for ScratchFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// A free name for one. The file is not made yet.
pub(crate) fn scratch_file(data: &Path) -> Result<ScratchFile, String> {
    let root = data.join(FOLDER);
    std::fs::create_dir_all(&root).map_err(|e| format!("Creating {}: {e}", root.display()))?;
    Ok(ScratchFile(root.join(format!("{}.{SCRATCH}", new_id("copy")))))
}

/// Whether the canonical `folder` is where the working folders are, or in one of them.
pub(crate) fn is_inside(data: &Path, folder: &Path) -> bool {
    data.join(FOLDER).canonicalize().is_ok_and(|root| folder.starts_with(root))
}

/// The working folder that `path` is in.
pub(crate) fn containing(data: &Path, path: &Path) -> Option<PathBuf> {
    containing_in(Some(&data.join(FOLDER)), path)
}

fn containing_in(root: Option<&Path>, path: &Path) -> Option<PathBuf> {
    let root = root?;
    let inside = path.canonicalize().ok()?;
    let name = inside.strip_prefix(root.canonicalize().ok()?).ok()?.components().next()?;
    Some(root.join(name))
}

/// Earlier work on `file`, which is version `save_id` of its project. It can have been moved or
/// renamed since. `own` is the folder this window has open, which does not count.
pub(crate) fn earlier(data: &Path, file: &Path, project_id: &str, save_id: &str, own: Option<&Path>) -> Result<Option<Earlier>, String> {
    let mut unsaved: Option<(PathBuf, SystemTime)> = None;
    for folder in folders(data) {
        let ours = folder.file_name().is_some_and(|name| name.to_string_lossy().starts_with(project_id));
        if !ours || own == Some(folder.as_path()) {
            continue;
        }
        // One that can't be read is left alone, by the clean-up too.
        let Ok(Some(state)) = read_state(&folder) else { continue };
        let same_file = same_normalized_path(&state.file, file);
        if !same_file && state.save_id.as_deref() != Some(save_id) {
            continue;
        }
        if take_lock(&folder)?.is_none() {
            // A copy of the file can be open beside this one. A folder that lost its state is being
            // removed.
            if same_file && !matches!(read_state(&folder), Ok(None)) {
                return Ok(Some(Earlier::Open));
            }
            continue;
        }
        // After a crash the unsaved hits are in a recovery copy, which the state does not know of.
        let copies = recovery::mapset_copies(data, &folder.join("map")).unwrap_or_default();
        let copied = copies.iter().map(|copy| SystemTime::UNIX_EPOCH + Duration::from_millis(copy.created_ms())).max();
        let written = copied.map_or_else(|| written(&folder), |copied| copied.max(written(&folder)));
        if (state.unsaved || copied.is_some()) && unsaved.as_ref().is_none_or(|(_, newest)| written > *newest) {
            unsaved = Some((folder, written));
        }
    }
    Ok(unsaved.map(|(folder, written)| Earlier::Unsaved(folder, written)))
}

/// Whether another window has the project file at `file` open.
pub(crate) fn is_open_elsewhere(data: &Path, file: &Path, own: Option<&Path>) -> bool {
    folders(data)
        .iter()
        .filter(|folder| own != Some(folder.as_path()))
        .any(|folder| read_state(folder).is_ok_and(|s| s.is_some_and(|s| same_normalized_path(&s.file, file))) && take_lock(folder).is_ok_and(|l| l.is_none()))
}

fn written(folder: &Path) -> SystemTime {
    std::fs::metadata(folder.join(STATE)).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH)
}

/// Removes old working folders. One that is open, has unsaved work or a recovery copy, or can't
/// be read, always stays; of the others the five newest stay.
pub(crate) fn clean_up(roots: &DataRoots<'_>) {
    remove_left_behind(&roots.data.join(FOLDER), |name| name.strip_suffix(SCRATCH).and_then(|id| id.strip_suffix('.')).is_some_and(valid_id));
    let mut done = Vec::new();
    for folder in folders(roots.data) {
        // Held for this one question only: a window that opens the project now must not find it taken.
        let free = try_lock(&folder).is_ok_and(|lock| lock.is_some());
        if !free || still_needed(roots, &folder.join("map")) {
            continue;
        }
        match read_state(&folder) {
            Ok(Some(state)) if !state.unsaved => done.push((written(&folder), folder)),
            // Never finished: dawsu! stopped while it was made, and its source is untouched.
            Ok(None) => remove_unwanted(roots, folder),
            _ => {}
        }
    }
    done.sort_by_key(|(written, _)| std::cmp::Reverse(*written));
    for (_, folder) in done.into_iter().skip(KEPT) {
        remove_unwanted(roots, folder);
    }
}

/// Removes a folder, unless another window took it or worked in it since it was listed.
fn remove_unwanted(roots: &DataRoots<'_>, folder: PathBuf) {
    let Ok(Some(lock)) = try_lock(&folder) else { return };
    let held = WorkingFolder { folder, _lock: lock };
    let unsaved = read_state(&held.folder).map_or(true, |state| state.is_some_and(|state| state.unsaved));
    if !unsaved && !still_needed(roots, &held.folder.join("map")) {
        let _ = held.remove(roots);
    }
}

/// Removes the files in `folder` that dawsu! named itself, by `ours`, and that a crash left there.
pub(super) fn remove_left_behind(folder: &Path, ours: impl Fn(&str) -> bool) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().filter_map(Result::ok) {
        let path = entry.path();
        let old = || std::fs::metadata(&path).and_then(|m| m.modified()).is_ok_and(|time| time.elapsed().is_ok_and(|age| age >= LEFT_BEHIND));
        if entry.file_name().to_str().is_some_and(&ours) && entry.file_type().is_ok_and(|kind| kind.is_file()) && old() {
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// A recovery copy or an interrupted Save still needs the mapset. A copy that can't be read could
/// be about any mapset.
fn still_needed(roots: &DataRoots<'_>, map: &Path) -> bool {
    let Ok(map) = map.canonicalize() else { return false };
    let interrupted = stores::lock_files(roots, &map)[1].exists();
    interrupted || recovery::mapset_copies(roots.data, &map).map_or(true, |copies| !copies.is_empty())
}

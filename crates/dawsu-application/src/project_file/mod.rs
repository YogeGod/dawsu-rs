//! The `.dawsuhs` project file: one zip with the whole mapset (without videos) and everything
//! dawsu! keeps about it in its data folder. Packing only reads the map and the data folder.
//! Opening checks the whole file before anything is written, then unpacks into a new folder and
//! puts the data in its places for that folder.
//!
//! No full path is ever in the file ([`paths`] takes them out when packing and again when
//! opening), and [`stores`] is the one list of what goes in.

pub(crate) mod links;
mod local_file;
pub(crate) mod moved;
mod open;
mod pack;
mod paths;
mod stores;
#[cfg(test)]
#[path = "../../../../tests/crates/dawsu-application/unit/project_file/tests/mod.rs"]
mod tests;
pub mod to_osu;
pub(crate) mod working;

pub(crate) use open::inspect;
pub use open::{OpenRequest, Opened, open_project};
pub use pack::{Expected, PackRequest, Packed, pack_project, save_project};
pub(crate) use pack::{Finished, check_target, pack_beside};
pub(crate) use paths::{
    clean_opened_keysounds, find_missing, is_missing_file, keep_places, keysounds_lack_files, keysounds_without_paths, session_without_paths,
};
pub(crate) use stores::{last_export_path, records_of_map, records_of_mapset, records_without_map, rename_row};

use crate::vst3::Vst3PluginInfo;
use dawsu_osu_format::{ArchiveError, OszLimits, ProjectArchive};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const EXTENSION: &str = "dawsuhs";
/// Raised whenever an older dawsu! would lose something by opening and saving the file.
pub const FORMAT: u32 = 4;
const PERFORMANCE_FORMAT: u32 = 3;
const SECOND_FORMAT: u32 = 2;
/// The format of a project without anything that only the newer ones hold, so that an older dawsu!
/// still opens it.
const FIRST_FORMAT: u32 = 1;

const MANIFEST: &str = "dawsuhs.json";
const MAP: &str = "map/";
const MAX_MANIFEST_BYTES: u64 = 32 * 1024 * 1024;
/// As much as the largest record dawsu! reads from its own data folder (a session).
const MAX_DATA_BYTES: u64 = 192 * 1024 * 1024;
/// How many earlier versions of a project file are kept.
pub const KEPT_VERSIONS: usize = 5;

/// Where dawsu! keeps its own data.
#[derive(Clone, Copy, Debug)]
pub struct DataRoots<'a> {
    pub data: &'a Path,
    pub projects: &'a Path,
    /// The old editor's sessions, read when a difficulty was never saved in this one.
    pub legacy: Option<&'a Path>,
}

/// What a project remembers about the map it was made from. It stays the same at every save, but
/// for a video that was added later.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Origin {
    pub project_id: String,
    /// SHA-256 of every map file as it came in, by its path in the mapset.
    pub imported: BTreeMap<String, String>,
    pub left_out_videos: Vec<String>,
}

/// A plug-in the project plays, by its ID and name. The plug-in itself is not in the file.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct NeededPlugin {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uid: Option<String>,
    pub name: String,
}

/// A SoundFont or drum stem the project plays. The file itself is not in the project.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct NeededFile {
    pub name: String,
    pub size: u64,
}

/// The plug-ins and files of this computer that a project's names can stand for.
#[derive(Clone, Copy, Debug, Default)]
pub struct LocalPlaces<'a> {
    /// The plug-ins dawsu! scanned here. A project can start no other.
    pub plugins: &'a [Vst3PluginInfo],
    /// Where the user's SoundFonts and stems are, from this computer's own records.
    pub files: Option<&'a BTreeMap<NeededFile, PathBuf>>,
}

/// `dawsuhs.json`, the table of contents.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Manifest {
    format: u32,
    dawsu_version: String,
    project_id: String,
    /// New at every save: tells this version of the file from any other.
    save_id: String,
    /// The `.osu` file that was open.
    open_difficulty: String,
    difficulties: Vec<Difficulty>,
    /// The folders of the map without any file, which are no entries of their own. From format 2.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    empty_folders: Vec<String>,
    /// SHA-256 of every map file when it came in.
    imported: BTreeMap<String, String>,
    left_out_videos: Vec<String>,
    needed_plugins: Vec<NeededPlugin>,
    needed_files: Vec<NeededFile>,
}

/// One difficulty and the names of its data entries.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Difficulty {
    file: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    session: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    keysounds: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    generated: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_export: Option<String>,
    /// dawsu! made this difficulty: the SHA-256 of the file as it wrote it. From format 2.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    created: Option<String>,
}

fn valid_sha256(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())
}

/// An ID as `new_id` makes it. It names folders, so nothing else is accepted from a file.
fn valid_id(id: &str) -> bool {
    id.len() == 36 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

/// The name of a sound's kept copy in `pending-samples`, as `Pending` gives it, or `None` when the
/// checksum or the ending is not one.
pub(crate) fn kept_name(sha256: &str, name: &str) -> Option<String> {
    let extension = Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or("wav").to_ascii_lowercase();
    let valid = valid_sha256(sha256) && extension.bytes().all(|b| b.is_ascii_alphanumeric());
    valid.then(|| format!("{}.{extension}", sha256.to_ascii_lowercase()))
}

fn text(error: ArchiveError) -> String {
    error.to_string()
}

fn damaged(what: impl std::fmt::Display) -> String {
    format!("The project file is damaged ({what}).")
}

/// Reads the table of contents. The format number comes first: a newer file may hold anything else.
fn read_manifest(archive: &mut ProjectArchive, cancel: &dyn Fn() -> bool) -> Result<Manifest, String> {
    #[derive(Deserialize)]
    struct Format {
        format: u32,
    }
    if !archive.contains(MANIFEST) {
        return Err("This is not a dawsu! project file, or it is damaged.".into());
    }
    let bytes = archive.read_cancellable(MANIFEST, MAX_MANIFEST_BYTES, cancel).map_err(text)?;
    let Format { format } = serde_json::from_slice(&bytes).map_err(|_| damaged(MANIFEST))?;
    if format > FORMAT {
        return Err("This project was saved by a newer dawsu!. Update dawsu! to open it.".into());
    }
    let manifest: Manifest = serde_json::from_slice(&bytes).map_err(|_| damaged(MANIFEST))?;
    let made: Vec<&String> = manifest.difficulties.iter().filter_map(|difficulty| difficulty.created.as_ref()).collect();
    let is_first = format == FIRST_FORMAT && manifest.empty_folders.is_empty() && made.is_empty();
    if format == 0
        || !is_first && format < SECOND_FORMAT
        || !valid_id(&manifest.project_id)
        || !valid_id(&manifest.save_id)
        || !made.iter().all(|hash| valid_sha256(hash))
    {
        return Err(damaged(MANIFEST));
    }
    Ok(manifest)
}

/// A session with stop rules takes precedence over performance keysounds.
fn check_edit_format(format: u32, has_performance: bool, has_rules: bool) -> Result<(), String> {
    if (format == FORMAT) != has_rules || !has_rules && (format == PERFORMANCE_FORMAT) != has_performance {
        return Err(damaged(MANIFEST));
    }
    Ok(())
}

/// Which project a file holds, and which version of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Ids {
    pub(crate) project: String,
    pub(crate) save: String,
}

pub(crate) fn ids(path: &Path) -> Result<Ids, String> {
    let mut archive = ProjectArchive::open(path, OszLimits::default()).map_err(text)?;
    let manifest = read_manifest(&mut archive, &|| false)?;
    Ok(Ids { project: manifest.project_id, save: manifest.save_id })
}

/// The save ID of the project file at `path`: which version of the project it is.
pub fn save_id(path: &Path) -> Result<String, String> {
    Ok(ids(path)?.save)
}

pub fn is_project_file(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION))
}

//! What this computer knows about a project, in `project-links/<project ID>.json`: where its map is
//! in osu!, what the last Export wrote there, and where the SoundFonts and the stem it plays are.
//! The project file never holds these.
//!
//! The folder `project-links/<project ID>` beside it has each difficulty as osu! had it after an
//! Export, `<sha256>.last`, so the next one can tell which hitsounds changed there since.

use super::{NeededFile, stores, valid_id};
use crate::export::last_export;
use dawsu_foundation::{digest::sha256_hex, safe_write};
use dawsu_hitsounding::copy::own_changes::OwnChanges;
use dawsu_osu_format::OsuFile;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const VERSION: u32 = 1;
/// How many versions of difficulties stay besides those of the last Export.
const OLDER_VERSIONS: usize = 40;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Links {
    version: u32,
    /// The osu! mapset folder the project was made from, or that the mapper chose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) map_folder: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) exported: Option<Exported>,
    #[serde(default)]
    files: Vec<LocalFile>,
}

/// What Export to osu! last wrote. Before the first one, the map that the project was made from.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Exported {
    /// The osu! folder it went to. It says nothing about another folder.
    pub(crate) folder: PathBuf,
    /// By the difficulty's file name in the project.
    pub(crate) difficulties: BTreeMap<String, ExportedDifficulty>,
    /// SHA-256 of every sound the project put or found there, by its lowercase name.
    pub(crate) sounds: BTreeMap<String, String>,
    /// The difficulties that osu! has now, by their SHA-256, with the hits in them that are the
    /// mapper's own there. [`remember_export`] gives them files of their own.
    #[serde(skip)]
    pub(crate) versions: BTreeMap<String, (Vec<u8>, OwnChanges)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ExportedDifficulty {
    pub(crate) sha256: String,
    /// The whole file, not only its hitsounds.
    pub(crate) whole: bool,
    /// The project's timed sounds in it. Any other one there is the mapper's own.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) timed: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct LocalFile {
    #[serde(flatten)]
    file: NeededFile,
    path: PathBuf,
}

/// The versions of the project's difficulties that dawsu! knows from osu!.
fn versions_folder(data: &Path, project_id: &str) -> Result<PathBuf, String> {
    Ok(path(data, project_id)?.with_extension(""))
}

pub(crate) fn path(data: &Path, project_id: &str) -> Result<PathBuf, String> {
    if !valid_id(project_id) {
        return Err("The project has no valid ID.".into());
    }
    Ok(data.join("project-links").join(format!("{project_id}.json")))
}

impl Links {
    /// The files that are still where they were.
    pub(crate) fn places(&self) -> BTreeMap<NeededFile, PathBuf> {
        self.files.iter().filter(|here| here.path.is_file()).map(|here| (here.file.clone(), here.path.clone())).collect()
    }
}

/// Nothing is known about a project that was never open here.
pub(crate) fn read(data: &Path, project_id: &str) -> Result<Links, String> {
    let Some(bytes) = stores::read(&path(data, project_id)?)? else {
        return Ok(Links { version: VERSION, map_folder: None, exported: None, files: Vec::new() });
    };
    let links: Links = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if links.version != VERSION { Err(format!("Unsupported version {}.", links.version)) } else { Ok(links) }
}

/// Remembers where the project's files are.
pub(crate) fn remember(data: &Path, project_id: &str, places: &BTreeMap<NeededFile, PathBuf>) -> Result<(), String> {
    change(data, project_id, |links| {
        for (file, path) in places {
            links.files.retain(|here| here.file != *file);
            links.files.push(LocalFile { file: file.clone(), path: path.clone() });
        }
    })
}

/// Remembers an Export to osu!, and its folder as the project's map.
pub(crate) fn remember_export(data: &Path, project_id: &str, mut exported: Exported) -> Result<(), String> {
    let versions = std::mem::take(&mut exported.versions);
    let current: BTreeSet<String> = exported.difficulties.values().map(|difficulty| format!("{}.last", difficulty.sha256)).collect();
    let folder = versions_folder(data, project_id)?;
    // The versions come first: a record that names one without its file says that no hit is the mapper's.
    for (sha256, (content, own)) in &versions {
        // Without its file, a version counts as one without hits of the mapper. That must not happen
        // to one that has some.
        keep_version(&folder.join(format!("{sha256}.last")), content, own).or_else(|error| if own.is_empty() { Ok(()) } else { Err(error) })?;
    }
    change(data, project_id, |links| {
        links.map_folder = Some(exported.folder.clone());
        links.exported = Some(exported);
    })?;
    tidy(&folder, &current);
    Ok(())
}

fn keep_version(path: &Path, content: &[u8], own: &OwnChanges) -> Result<(), String> {
    let record = last_export::encode(content, own)?;
    if stores::read(path).is_ok_and(|there| there.as_ref() == Some(&record)) {
        return Ok(());
    }
    std::fs::create_dir_all(path.parent().ok_or("A record has no folder.")?).map_err(|e| e.to_string())?;
    safe_write::write_new(path, &record).map_err(|e| e.to_string())
}

/// Removes the oldest versions that are not `current`. One that stays by mistake does no harm.
fn tidy(folder: &Path, current: &BTreeSet<String>) {
    let files = std::fs::read_dir(folder).into_iter().flatten().filter_map(Result::ok).map(|entry| entry.path());
    let mut older: Vec<_> = files
        .filter(|path| path.extension().is_some_and(|e| e == "last"))
        .filter(|path| path.file_name().and_then(|name| name.to_str()).is_some_and(|name| !current.contains(name)))
        .filter_map(|path| Some((std::fs::metadata(&path).and_then(|file| file.modified()).ok()?, path)))
        .collect();
    older.sort();
    for (_, path) in older.iter().rev().skip(OLDER_VERSIONS) {
        let _ = std::fs::remove_file(path);
    }
}

/// The difficulty with this SHA-256 as osu! had it, and which hits in it are the mapper's own.
/// `None` when dawsu! did not keep it, and an error when what it kept is damaged.
pub(crate) fn known(data: &Path, project_id: &str, sha256: &str) -> Result<Option<(OsuFile, OwnChanges)>, String> {
    // The project file names some, and that can come from anybody.
    if sha256.len() != 64 || !sha256.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Ok(None);
    }
    let Some(record) = stores::read(&versions_folder(data, project_id)?.join(format!("{sha256}.last")))? else { return Ok(None) };
    let version = last_export::decode(&record).filter(|(file, _)| sha256_hex(&file.to_bytes()) == sha256);
    version.map(Some).ok_or_else(|| "The version of the last Export is damaged.".into())
}

fn change(data: &Path, project_id: &str, edit: impl FnOnce(&mut Links)) -> Result<(), String> {
    let before = read(data, project_id)?;
    let mut links = before.clone();
    edit(&mut links);
    if links == before {
        return Ok(());
    }
    std::fs::create_dir_all(data.join("project-links")).map_err(|e| e.to_string())?;
    safe_write::write_new(&path(data, project_id)?, &stores::encode(&links)?).map_err(|e| e.to_string())
}

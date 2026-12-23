//! What this computer knows about a project, in `project-links/<project ID>.json`: where its map is
//! in osu!, what the last Export wrote there, and where the SoundFonts and the stem it plays are.
//! The project file never holds these.

use super::{NeededFile, stores, valid_id};
use dawsu_foundation::safe_write;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const VERSION: u32 = 1;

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

/// What Export to osu! last wrote.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Exported {
    /// The osu! folder it went to. It says nothing about another folder.
    pub(crate) folder: PathBuf,
    /// By the difficulty's file name in the project.
    pub(crate) difficulties: BTreeMap<String, ExportedDifficulty>,
    /// SHA-256 of every sound the project put or found there, by its lowercase name.
    pub(crate) sounds: BTreeMap<String, String>,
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

/// Remembers where the project's files and, when given, its map are.
pub(crate) fn remember(data: &Path, project_id: &str, places: &BTreeMap<NeededFile, PathBuf>, map_folder: Option<&Path>) -> Result<(), String> {
    change(data, project_id, |links| {
        for (file, path) in places {
            links.files.retain(|here| here.file != *file);
            links.files.push(LocalFile { file: file.clone(), path: path.clone() });
        }
        if let Some(folder) = map_folder {
            links.map_folder = Some(folder.to_path_buf());
        }
    })
}

/// Remembers an Export to osu!, and its folder as the project's map.
pub(crate) fn remember_export(data: &Path, project_id: &str, exported: Exported) -> Result<(), String> {
    change(data, project_id, |links| {
        links.map_folder = Some(exported.folder.clone());
        links.exported = Some(exported);
    })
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

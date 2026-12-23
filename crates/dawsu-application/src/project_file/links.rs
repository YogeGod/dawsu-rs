//! What this computer knows about a project, in `project-links/<project ID>.json`: where its map is
//! in osu!, and where the SoundFonts and the stem it plays are. The project file never holds these.

use super::{NeededFile, stores, valid_id};
use dawsu_foundation::safe_write;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Links {
    version: u32,
    /// The osu! mapset folder the project was made from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) map_folder: Option<PathBuf>,
    #[serde(default)]
    files: Vec<LocalFile>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct LocalFile {
    #[serde(flatten)]
    file: NeededFile,
    path: PathBuf,
}

fn path(data: &Path, project_id: &str) -> Result<PathBuf, String> {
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
        return Ok(Links { version: VERSION, map_folder: None, files: Vec::new() });
    };
    let links: Links = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if links.version != VERSION { Err(format!("Unsupported version {}.", links.version)) } else { Ok(links) }
}

/// Remembers where the project's files and, when given, its map are.
pub(crate) fn remember(data: &Path, project_id: &str, places: &BTreeMap<NeededFile, PathBuf>, map_folder: Option<&Path>) -> Result<(), String> {
    let before = read(data, project_id)?;
    let mut links = before.clone();
    for (file, path) in places {
        links.files.retain(|here| here.file != *file);
        links.files.push(LocalFile { file: file.clone(), path: path.clone() });
    }
    if let Some(folder) = map_folder {
        links.map_folder = Some(folder.to_path_buf());
    }
    if links == before {
        return Ok(());
    }
    std::fs::create_dir_all(data.join("project-links")).map_err(|e| e.to_string())?;
    safe_write::write_new(&path(data, project_id)?, &stores::encode(&links)?).map_err(|e| e.to_string())
}

//! What the dawsu! projects of a mapset name. A project that cannot be read could name any file, so
//! it is an error, never a project that names nothing.

use super::*;
use crate::project::{Project, SessionSettings};
use std::io::ErrorKind;

/// Which hidden rows count as a use.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum HiddenRows {
    /// Every one: for the mapper's own samples.
    All,
    /// Only rows of sounds with their own names: for files that dawsu! wrote. A Save lists the row of
    /// a mix it retired as hidden, and would keep that mix for ever. A hidden row has no hits, and
    /// its slot, volume and name are listed apart from it.
    OnlyImported,
}

/// The files and folders in `dir`. A folder that is not there is empty.
pub(crate) fn entries(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let failed = |e: std::io::Error| format!("The folder {} could not be read: {e}", dir.display());
    match std::fs::read_dir(dir) {
        Ok(entries) => entries.map(|entry| entry.map(|entry| entry.path()).map_err(failed)).collect(),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(failed(e)),
    }
}

/// The raw text of the project of the difficulty at `path`, lowercased.
pub(super) fn project_text(project_root: &Path, path: &Path, rows: HiddenRows) -> Result<String, String> {
    let failed = |e: String| format!("The dawsu! project of {} could not be read: {e}", path.file_name().unwrap_or_default().to_string_lossy());
    let mut settings = Project::load(project_root, None, path).map_err(failed)?.settings;
    if rows == HiddenRows::OnlyImported {
        forget_hidden_mixes(&mut settings);
    }
    serde_json::to_string(&settings).map(|text| text.to_ascii_lowercase()).map_err(|e| failed(e.to_string()))
}

/// An entry that is no lane key stays: nothing says what it means.
fn forget_hidden_mixes(settings: &mut SessionSettings) {
    if let Some(hidden) = &mut settings.hidden_lanes {
        hidden.retain(|key| match project::lane_identity(key) {
            Some(SampleIdentity::Standard { .. }) => false,
            Some(SampleIdentity::File(name)) => !name.to_ascii_lowercase().starts_with(mixes::PREFIX),
            None => true,
        });
    }
}

/// The raw text of every project of the mapset's difficulties but `except`, lowercased: a file
/// any of them names stays where it is. A difficulty that osu! renamed counts under its old name.
pub(crate) fn project_texts(project_root: Option<&Path>, data: &Path, root: &Path, except: Option<&Path>, rows: HiddenRows) -> Result<Vec<String>, String> {
    let Some(project_root) = project_root else { return Ok(Vec::new()) };
    // Read named difficulties first so an error identifies the map, even if its session header is gone.
    let read = |maps: Vec<PathBuf>| {
        maps.into_iter().filter(|path| Some(path.as_path()) != except).map(|path| project_text(project_root, &path, rows)).collect::<Result<Vec<_>, _>>()
    };
    let mut texts = read(entries(root)?.into_iter().filter(|path| has_extension(path, "osu")).collect())?;
    texts.extend(read(gone_difficulties(project_root, data, root)?)?);
    Ok(texts)
}

fn has_extension(path: &Path, extension: &str) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case(extension))
}

/// As `moved::gone_difficulties`, but a record that cannot be read is an error: it could be of a
/// difficulty of this mapset.
pub(crate) fn gone_difficulties(projects: &Path, data: &Path, root: &Path) -> Result<Vec<PathBuf>, String> {
    use crate::project_file::moved::is_same_path;
    let mut maps = Vec::new();
    // The folder also has records of whole mapsets and backups.
    let is_session = |path: &PathBuf| {
        let stem = path.file_stem().and_then(|stem| stem.to_str());
        has_extension(path, "json") && stem.is_some_and(|stem| stem.len() == 64 && stem.bytes().all(|b| b.is_ascii_hexdigit()))
    };
    for file in entries(projects)?.into_iter().filter(is_session) {
        match Project::map_of(&file) {
            Some(map) if map.parent().is_some_and(|parent| is_same_path(parent, root)) => maps.push(map),
            Some(_) => {}
            // One of an older dawsu! does not name its map; a damaged one cannot.
            None => {
                Project::check_unnamed(&file).map_err(|e| format!("The dawsu! project {} could not be read: {e}", file.display()))?;
            }
        }
    }
    for original in entries(&crate::original_snapshot::snapshot_dir(data, root))?.into_iter().filter(|path| has_extension(path, "osu")) {
        let Some(map) = original.file_name().map(|name| root.join(name)) else { continue };
        if !maps.iter().any(|known| is_same_path(known, &map)) {
            maps.push(map);
        }
    }
    let mut gone = Vec::new();
    for map in maps {
        if !map.try_exists().map_err(|e| format!("{} could not be checked: {e}", map.display()))? {
            gone.push(map);
        }
    }
    Ok(gone)
}

/// Whether `text` names the file `stem`: `soft-hitclap20` does not name `soft-hitclap2`.
pub(super) fn names(text: &str, stem: &str) -> bool {
    let ends_whole = |at: usize| !text[..at].ends_with(char::is_alphanumeric) && !text[at + stem.len()..].starts_with(char::is_alphanumeric);
    text.contains(stem) && text.char_indices().any(|(at, _)| text[at..].starts_with(stem) && ends_whole(at))
}

//! The difficulties dawsu! made itself, as a project file takes them along. A name or a missing
//! original proves nothing: only the record of exactly this file does.

use super::*;

/// Where the record of a mapset is.
pub(crate) fn path(data: &Path, folder: &Path) -> PathBuf {
    snapshot_dir(data, folder).join("created.json")
}

/// The difficulties of `folder` that dawsu! made and that still are as it wrote them. `hashes` has
/// the SHA-256 of each file by its name. What can't be read proves nothing.
///
/// In a project's working folder (`is_working`) the first copy holds every difficulty the project
/// came with. Anywhere else one that is in the first copy was there before dawsu! wrote anything.
pub(crate) fn proven(data: &Path, folder: &Path, hashes: &BTreeMap<String, String>, is_working: bool) -> BTreeMap<String, String> {
    let mut made = created_maps(data, folder).unwrap_or_default();
    made.retain(|name, hash| hashes.get(name) == Some(hash));
    if !made.is_empty() && !is_working {
        let dir = snapshot_dir(data, folder);
        let Ok(first) = osu_entries(&dir).and_then(|files| verified_meta(&dir, &files)) else { return BTreeMap::new() };
        made.retain(|name, _| find_entry(&first.files, name).is_none());
    }
    made
}

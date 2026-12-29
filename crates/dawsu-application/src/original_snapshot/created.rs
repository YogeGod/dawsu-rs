//! The difficulties dawsu! made itself, as a project file takes them along. A name or a missing
//! original proves nothing: only the record of exactly this file does.

use super::*;

/// Where the record of a mapset is.
pub(crate) fn path(data: &Path, folder: &Path) -> PathBuf {
    snapshot_dir(data, folder).join("created.json")
}

/// The two sides of one verified write. Only exclusive creation has no prior file.
pub(crate) struct Write {
    pub(crate) before: Option<String>,
    pub(crate) after: String,
}

impl Write {
    pub(crate) fn new(expected: Option<&[u8]>, written: &[u8]) -> Self {
        Self { before: expected.map(sha256_hex), after: sha256_hex(written) }
    }

    pub(crate) fn record(&self, data: &Path, map: &Path) -> Result<(), String> {
        let folder = map.parent().ok_or("Missing mapset folder")?;
        let name = map.file_name().and_then(|n| n.to_str()).ok_or("Invalid difficulty name")?;
        let mut maps = created_maps(data, folder)?;
        let known = find_entry(&maps, name);
        let history = snapshot_dir(data, folder).join("after-revert.json");
        let undo = recovery_set::optional(&history)?;
        let tracked = self.before.is_none() || known.is_some();
        if (tracked || undo.is_some()) && recovery_set::optional(map)?.as_deref().map(sha256_hex).as_ref() != Some(&self.after) {
            return Err(format!("{name} changed during the write. Its new contents were kept."));
        }
        if let Some(b) = undo {
            let mut state: recovery_set::Expected = serde_json::from_slice(&b).map_err(err)?;
            state.maps.retain(|n, _| !n.eq_ignore_ascii_case(name));
            state.maps.insert(name.to_owned(), Some(self.after.clone()));
            safe_write::write_new(&history, &serde_json::to_vec(&state).map_err(err)?).map_err(err)?;
        }
        recovery_set::update_records(data, folder)?;
        if tracked && known != Some(&self.after) {
            // An outside replacement at the same path ends the proof of creation. A journal
            // replay whose after image was recorded already leaves the receipt alone.
            let ours = self.before.is_none() || self.before.as_ref() == known;
            maps.retain(|n, _| !n.eq_ignore_ascii_case(name));
            if ours {
                maps.insert(name.to_owned(), self.after.clone());
            }
            safe_write::write_new(&path(data, folder), &serde_json::to_vec(&maps).map_err(err)?).map_err(err)?;
        }
        Ok(())
    }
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

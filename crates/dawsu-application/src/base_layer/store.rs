use super::{BaseRule, RelinkMapsetResult, SHARED_BASE_VERSION, SharedBaseLayer, canonical_mapset_folder, mapset_base_digest};
use crate::project_file::{moved::difficulty_name, rename_row};
use crate::{Application, songs_index};
use dawsu_foundation::safe_write;
use dawsu_hitsounding::volume_envelope::VolumeEnvelope;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Debug, Default)]
pub(crate) struct BaseLayerCache {
    pub mapset_root: Option<PathBuf>,
    pub base_path: Option<PathBuf>,
    pub disk_mtime: Option<SystemTime>,
    pub layer_revision: u64,
    pub cached_layer: Option<SharedBaseLayer>,
}

impl BaseLayerCache {
    pub(crate) fn invalidate(&mut self) {
        let had_state = self.mapset_root.is_some() || self.base_path.is_some() || self.disk_mtime.is_some() || self.cached_layer.is_some();
        self.mapset_root = None;
        self.base_path = None;
        self.disk_mtime = None;
        self.cached_layer = None;
        if had_state {
            self.layer_revision = self.layer_revision.wrapping_add(1);
        }
    }

    pub(super) fn matches(&self, mapset_root: &Path, base_path: &Path) -> bool {
        self.mapset_root.as_deref() == Some(mapset_root) && self.base_path.as_deref() == Some(base_path)
    }

    pub(super) fn record_loaded(&mut self, mapset_root: PathBuf, base_path: PathBuf, disk_mtime: Option<SystemTime>, layer: Option<SharedBaseLayer>) {
        let changed = self.mapset_root.as_ref() != Some(&mapset_root)
            || self.base_path.as_ref() != Some(&base_path)
            || self.disk_mtime != disk_mtime
            || self.cached_layer != layer;
        self.mapset_root = Some(mapset_root);
        self.base_path = Some(base_path);
        self.disk_mtime = disk_mtime;
        self.cached_layer = layer;
        if changed {
            self.layer_revision = self.layer_revision.wrapping_add(1);
        }
    }

    pub(super) fn record_saved(&mut self, mapset_root: PathBuf, base_path: PathBuf, disk_mtime: Option<SystemTime>, layer: SharedBaseLayer) {
        self.mapset_root = Some(mapset_root);
        self.base_path = Some(base_path);
        self.disk_mtime = disk_mtime;
        self.cached_layer = Some(layer);
        self.layer_revision = self.layer_revision.wrapping_add(1);
    }

    pub(super) fn record_deleted(&mut self, mapset_root: PathBuf, base_path: PathBuf) {
        self.mapset_root = Some(mapset_root);
        self.base_path = Some(base_path);
        self.disk_mtime = None;
        self.cached_layer = None;
        self.layer_revision = self.layer_revision.wrapping_add(1);
    }
}

#[cfg(test)]
pub(crate) fn storage_path(projects_root: &Path, map_path: &Path) -> Result<PathBuf, String> {
    Ok(folder_storage_path(projects_root, &canonical_mapset_folder(map_path)?))
}

/// The Shared Base file of the canonical mapset folder `folder`.
pub(crate) fn folder_storage_path(projects_root: &Path, folder: &Path) -> PathBuf {
    projects_root.join(format!("base-{}.json", mapset_base_digest(folder)))
}

/// Where the layer waits while another program holds its file.
fn waiting_file(path: &Path) -> PathBuf {
    path.with_extension("waiting")
}

/// The file with the newest layer. One that waits goes to its place as soon as nothing holds that.
pub(crate) fn settle(path: &Path) -> PathBuf {
    let waiting = waiting_file(path);
    let date = |file: &Path| fs::metadata(file).and_then(|meta| meta.modified()).ok();
    // An older dawsu! knows nothing of a layer that waits. What it saved or cleared since counts.
    let goes_there = match (date(path), date(&waiting)) {
        (Some(saved), Some(waits)) => saved <= waits || join_waiting(path, &waiting),
        _ => false,
    };
    if !goes_there {
        return path.to_path_buf();
    }
    match fs::rename(&waiting, path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound && waiting.exists() => waiting,
        _ => path.to_path_buf(),
    }
}

/// Of a layer that waits only the hits changed by hand are new. Puts them together with those of the
/// layer that was saved since. False when that is in its place then, or when one cannot be read.
fn join_waiting(path: &Path, waiting: &Path) -> bool {
    let read = |file: &Path| parse_base(&fs::read(file).ok()?).ok();
    let (Some(mut layer), Some(waits)) = (read(path), read(waiting)) else { return false };
    for (difficulty, times) in waits.overrides_by_diff {
        layer.overrides_by_diff.entry(difficulty).or_default().extend(times);
    }
    let Ok(bytes) = serde_json::to_vec_pretty(&layer) else { return false };
    if safe_write::write_new_at_once(waiting, &bytes).is_ok() {
        return true;
    }
    // Something holds the one that waits.
    let _ = safe_write::write_new_at_once(path, &bytes);
    false
}

/// Reads the newest layer, also when it goes to its place meanwhile.
fn read_newest<T>(path: &Path, read: impl Fn(&Path) -> io::Result<T>) -> io::Result<T> {
    let newest = settle(path);
    match read(&newest) {
        Err(error) if error.kind() == io::ErrorKind::NotFound && newest != path => read(path),
        done => done,
    }
}

pub(super) fn read_mtime(path: &Path) -> Result<Option<SystemTime>, String> {
    match read_newest(path, |file| fs::metadata(file)) {
        Ok(meta) => Ok(meta.modified().ok()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(format!("Could not inspect Shared Base file: {err}")),
    }
}

pub(super) fn normalize_layer_keys(layer: &mut SharedBaseLayer) {
    let mut normalized_overrides: BTreeMap<String, BTreeSet<i64>> = BTreeMap::new();
    for (k, times) in std::mem::take(&mut layer.overrides_by_diff) {
        normalized_overrides.entry(k.to_ascii_lowercase()).or_default().extend(times);
    }
    layer.overrides_by_diff = normalized_overrides;

    let mut normalized_rules: BTreeMap<String, Vec<BaseRule>> = BTreeMap::new();
    for (k, rules) in std::mem::take(&mut layer.rules_by_diff) {
        let entry = normalized_rules.entry(k.to_ascii_lowercase()).or_default();
        for rule in rules {
            if !entry.contains(&rule) {
                entry.push(rule);
            }
        }
    }
    layer.rules_by_diff = normalized_rules;

    let mut normalized_envelopes: BTreeMap<String, VolumeEnvelope> = BTreeMap::new();
    for (k, env) in std::mem::take(&mut layer.volume_envelopes_by_diff) {
        if env.is_empty() {
            continue;
        }
        normalized_envelopes.entry(k.to_ascii_lowercase()).or_insert(env);
    }
    layer.volume_envelopes_by_diff = normalized_envelopes;
}

pub(super) fn load_base(path: &Path) -> Result<Option<SharedBaseLayer>, String> {
    let bytes = match read_newest(path, |file| fs::read(file)) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(format!("Could not read Shared Base file: {err}")),
    };
    parse_base(&bytes).map(Some)
}

pub(crate) fn parse_base(bytes: &[u8]) -> Result<SharedBaseLayer, String> {
    let mut layer: SharedBaseLayer = serde_json::from_slice(bytes).map_err(|err| format!("Could not parse Shared Base file: {err}"))?;
    if layer.version != SHARED_BASE_VERSION {
        return Err(format!("Unsupported Shared Base file version {}.", layer.version));
    }
    normalize_layer_keys(&mut layer);
    Ok(layer)
}

/// The file `bytes` with the rows of one difficulty under its new file name. `None` when it has none.
pub(crate) fn rename_difficulty(bytes: &[u8], old: &str, new: &str) -> Option<Vec<u8>> {
    let mut layer = parse_base(bytes).ok()?;
    let (old, new) = (old.to_ascii_lowercase(), new.to_ascii_lowercase());
    let renamed = [
        rename_row(&mut layer.overrides_by_diff, &old, &new),
        rename_row(&mut layer.rules_by_diff, &old, &new),
        rename_row(&mut layer.volume_envelopes_by_diff, &old, &new),
    ];
    if renamed.contains(&true) { serde_json::to_vec_pretty(&layer).ok() } else { None }
}

fn could_not_save(error: impl std::fmt::Display) -> String {
    format!("Could not save Shared Base file: {error}")
}

/// Waits a while for a program that holds the file, and fails when that goes on.
pub(super) fn save_base(path: &Path, layer: &SharedBaseLayer) -> Result<(), String> {
    let bytes = encode(path, layer)?;
    let newest = settle(path);
    if newest != path
        && let Err(error) = safe_write::rename_waiting(&newest, path)
        && newest.exists()
    {
        return Err(could_not_save(error));
    }
    safe_write::write_new(path, &bytes).map_err(could_not_save)
}

/// Never waits for a program that holds the file: the layer then waits beside it.
pub(super) fn keep_base(path: &Path, layer: &SharedBaseLayer) -> Result<(), String> {
    let bytes = encode(path, layer)?;
    let waiting = waiting_file(path);
    safe_write::write_new_at_once(&waiting, &bytes).map_err(could_not_save)?;
    let _ = fs::rename(waiting, path);
    Ok(())
}

/// The bytes of the file at `path`, whose folder is there then.
fn encode(path: &Path, layer: &SharedBaseLayer) -> Result<Vec<u8>, String> {
    let Some(parent) = path.parent() else {
        return Err("Invalid Shared Base storage path.".into());
    };
    fs::create_dir_all(parent).map_err(|err| format!("Could not create Shared Base folder: {err}"))?;
    serde_json::to_vec_pretty(layer).map_err(|err| format!("Could not encode Shared Base data: {err}"))
}

pub(super) fn delete_base(path: &Path) -> Result<(), String> {
    for file in [path.to_path_buf(), waiting_file(path)] {
        match fs::remove_file(file) {
            Err(err) if err.kind() != io::ErrorKind::NotFound => return Err(format!("Could not remove Shared Base file: {err}")),
            _ => {}
        }
    }
    Ok(())
}

impl Application {
    pub(super) fn shared_base_projects_root(&self) -> PathBuf {
        self.doc_session.project_root.clone().unwrap_or_else(|| self.shell.data_root.join("projects"))
    }

    pub(super) fn shared_base_location(&self) -> Result<(PathBuf, PathBuf), String> {
        let document = self.doc_session.document.as_ref().ok_or("Open a difficulty first.")?;
        let folder = canonical_mapset_folder(&document.path)?;
        let hash = mapset_base_digest(&folder);
        Ok((folder, self.shared_base_projects_root().join(format!("base-{hash}.json"))))
    }

    pub(super) fn load_base_for_write(&mut self) -> Result<(PathBuf, PathBuf, Option<SharedBaseLayer>), String> {
        let (mapset_root, base_path) = self.shared_base_location()?;
        let mtime = read_mtime(&base_path)?;
        let cache = &self.doc_session.base_layer.cache;
        let is_as_read = cache.matches(&mapset_root, &base_path) && cache.disk_mtime == mtime;
        if is_as_read && mtime.is_none() {
            return Ok((mapset_root, base_path, None));
        }
        let layer = match load_base(&base_path) {
            // Another program can keep the file from being read.
            Err(_) if is_as_read => cache.cached_layer.clone(),
            read => read?,
        };
        self.doc_session.base_layer.cache.record_loaded(mapset_root.clone(), base_path.clone(), mtime, layer.clone());
        Ok((mapset_root, base_path, layer))
    }

    pub(super) fn save_base_and_update_cache(&mut self, mapset_root: PathBuf, base_path: PathBuf, layer: SharedBaseLayer) -> Result<(), String> {
        save_base(&base_path, &layer)?;
        let mtime = read_mtime(&base_path).unwrap_or(None);
        self.doc_session.base_layer.cache.record_saved(mapset_root, base_path, mtime, layer);
        Ok(())
    }

    /// The same for what follows from an edit, with [`keep_base`].
    pub(super) fn keep_base_and_update_cache(&mut self, mapset_root: PathBuf, base_path: PathBuf, layer: SharedBaseLayer) -> Result<(), String> {
        keep_base(&base_path, &layer)?;
        let mtime = read_mtime(&base_path).unwrap_or(None);
        self.doc_session.base_layer.cache.record_saved(mapset_root, base_path, mtime, layer);
        Ok(())
    }

    pub(super) fn delete_base_and_update_cache(&mut self, mapset_root: PathBuf, base_path: PathBuf) -> Result<(), String> {
        delete_base(&base_path)?;
        self.doc_session.base_layer.cache.record_deleted(mapset_root, base_path);
        Ok(())
    }

    /// Finds the difficulty of a mapset that moved, by its file name in the Songs folder or in
    /// `explicit_new_folder`. The open of the new path then brings along what dawsu! keeps for the
    /// whole mapset ([`crate::project_file::moved`]), and Recent follows.
    pub fn relink_moved_mapset(&mut self, missing_osu_path: &Path, explicit_new_folder: Option<&Path>) -> Result<RelinkMapsetResult, String> {
        let missing_file = missing_osu_path.file_name().and_then(|n| n.to_str()).ok_or("Missing difficulty filename.")?;
        let old_folder = missing_osu_path.parent().ok_or("Missing old mapset folder.")?;

        let new_osu_path = if let Some(folder) = explicit_new_folder {
            let direct = folder.join(missing_file);
            if direct.is_file() {
                direct
            } else {
                return Err(format!(
                    "[{}] is not in that folder under its old name. Open the difficulty you want from the song list.",
                    difficulty_name(missing_osu_path)
                ));
            }
        } else {
            let songs_dir = &self.shell.preferences.songs_folder;
            if !songs_dir.is_dir() {
                return Err("Set your osu! Songs folder in Preferences or pick the moved folder directly.".into());
            }
            let index = songs_index::load_or_build_songs_index(songs_dir, &self.shell.data_root, false);
            index.find_relink_candidate(missing_osu_path).ok_or_else(|| format!("Could not locate {missing_file} in the Songs folder."))?
        };

        Ok(self.finish_relink_moved_mapset(missing_osu_path, old_folder, new_osu_path))
    }

    /// Relinks a moved mapset directly to an already-resolved `.osu` difficulty path
    /// (used by the Tauri command after searching `SongsIndexCache` off the editor thread).
    pub fn relink_moved_mapset_to_osu_path(&mut self, missing_osu_path: &Path, new_osu_path: &Path) -> Result<RelinkMapsetResult, String> {
        let missing_file = missing_osu_path.file_name().and_then(|n| n.to_str()).ok_or("Missing difficulty filename.")?;
        let old_folder = missing_osu_path.parent().ok_or("Missing old mapset folder.")?;
        if !new_osu_path.is_file() {
            return Err(format!("Could not locate {missing_file} in the Songs folder."));
        }
        Ok(self.finish_relink_moved_mapset(missing_osu_path, old_folder, new_osu_path.to_path_buf()))
    }

    fn finish_relink_moved_mapset(&mut self, missing_osu_path: &Path, old_folder: &Path, new_osu_path: PathBuf) -> RelinkMapsetResult {
        let projects_root = self.shared_base_projects_root();
        let new_folder = canonical_mapset_folder(&new_osu_path).unwrap_or_default();
        let comes_along = |old: PathBuf, new: PathBuf| old != new && old.is_file() && !new.exists();
        let session = |map: &Path| projects_root.join(format!("{}.json", mapset_base_digest(map)));
        let migrated_base = comes_along(folder_storage_path(&projects_root, old_folder), folder_storage_path(&projects_root, &new_folder));
        let migrated_project = comes_along(session(missing_osu_path), session(&new_folder.join(new_osu_path.file_name().unwrap_or_default())));
        self.doc_session.located = Some((old_folder.to_path_buf(), new_folder));

        RelinkMapsetResult {
            old_path: missing_osu_path.to_string_lossy().into_owned(),
            new_path: new_osu_path.to_string_lossy().into_owned(),
            migrated_base,
            migrated_project,
        }
    }
}

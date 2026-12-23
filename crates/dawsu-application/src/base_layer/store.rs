use super::{BaseRule, RelinkMapsetResult, SHARED_BASE_VERSION, SharedBaseLayer, canonical_mapset_folder, mapset_base_digest};
use crate::{Application, songs_index};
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

pub(crate) fn storage_path(projects_root: &Path, map_path: &Path) -> Result<PathBuf, String> {
    Ok(folder_storage_path(projects_root, &canonical_mapset_folder(map_path)?))
}

/// The Shared Base file of the canonical mapset folder `folder`.
pub(crate) fn folder_storage_path(projects_root: &Path, folder: &Path) -> PathBuf {
    projects_root.join(format!("base-{}.json", mapset_base_digest(folder)))
}

pub(super) fn read_mtime(path: &Path) -> Result<Option<SystemTime>, String> {
    match fs::metadata(path) {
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
    let bytes = match fs::read(path) {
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

pub(super) fn save_base(path: &Path, layer: &SharedBaseLayer) -> Result<(), String> {
    let Some(parent) = path.parent() else {
        return Err("Invalid Shared Base storage path.".into());
    };
    fs::create_dir_all(parent).map_err(|err| format!("Could not create Shared Base folder: {err}"))?;
    let bytes = serde_json::to_vec_pretty(layer).map_err(|err| format!("Could not encode Shared Base data: {err}"))?;
    dawsu_foundation::safe_write::write_new(path, &bytes).map_err(|err| format!("Could not save Shared Base file: {err}"))
}

pub(super) fn delete_base(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(format!("Could not remove Shared Base file: {err}")),
    }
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

    pub(super) fn refresh_base_layer_cache_from_disk(&mut self) -> Result<(PathBuf, PathBuf), String> {
        let (mapset_root, base_path) = self.shared_base_location()?;
        let mtime = read_mtime(&base_path)?;
        let layer = load_base(&base_path)?;
        self.doc_session.base_layer.cache.record_loaded(mapset_root.clone(), base_path.clone(), mtime, layer);
        Ok((mapset_root, base_path))
    }

    pub(super) fn load_base_for_write(&mut self) -> Result<(PathBuf, PathBuf, Option<SharedBaseLayer>), String> {
        let (mapset_root, base_path) = self.shared_base_location()?;
        let mtime = read_mtime(&base_path)?;
        if self.doc_session.base_layer.cache.matches(&mapset_root, &base_path) && mtime.is_none() && self.doc_session.base_layer.cache.disk_mtime.is_none() {
            return Ok((mapset_root, base_path, None));
        }
        let layer = load_base(&base_path)?;
        self.doc_session.base_layer.cache.record_loaded(mapset_root.clone(), base_path.clone(), mtime, layer.clone());
        Ok((mapset_root, base_path, layer))
    }

    pub(super) fn save_base_and_update_cache(&mut self, mapset_root: PathBuf, base_path: PathBuf, layer: SharedBaseLayer) -> Result<(), String> {
        save_base(&base_path, &layer)?;
        let mtime = read_mtime(&base_path).unwrap_or(None);
        self.doc_session.base_layer.cache.record_saved(mapset_root, base_path, mtime, layer);
        Ok(())
    }

    pub(super) fn delete_base_and_update_cache(&mut self, mapset_root: PathBuf, base_path: PathBuf) -> Result<(), String> {
        delete_base(&base_path)?;
        self.doc_session.base_layer.cache.record_deleted(mapset_root, base_path);
        Ok(())
    }

    /// Locates a moved mapset folder using `songs_folder` (matching exact folder name or
    /// difficulty filename) or relinks directly to `explicit_new_folder`, migrating any stored
    /// Shared Base and recent-file entry cleanly so work is never lost when a folder moves.
    pub fn relink_moved_mapset(&mut self, missing_osu_path: &Path, explicit_new_folder: Option<&Path>) -> Result<RelinkMapsetResult, String> {
        let missing_file = missing_osu_path.file_name().and_then(|n| n.to_str()).ok_or("Missing difficulty filename.")?;
        let old_folder = missing_osu_path.parent().ok_or("Missing old mapset folder.")?;

        let new_osu_path = if let Some(folder) = explicit_new_folder {
            let direct = folder.join(missing_file);
            if direct.is_file() {
                direct
            } else {
                // Fall back to first `.osu` file in the chosen folder if the diff was renamed.
                fs::read_dir(folder)
                    .map_err(|e| format!("Could not read folder: {e}"))?
                    .flatten()
                    .map(|e| e.path())
                    .find(|p| p.is_file() && p.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("osu")))
                    .ok_or("No .osu difficulty found in the chosen folder.")?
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
        let mut migrated_base = false;
        let old_base_path = projects_root.join(format!("base-{}.json", mapset_base_digest(old_folder)));
        if let Ok(new_base_path) = storage_path(&projects_root, &new_osu_path)
            && old_base_path.is_file()
            && old_base_path != new_base_path
            && let Ok(Some(layer)) = load_base(&old_base_path)
            && save_base(&new_base_path, &layer).is_ok()
        {
            migrated_base = true;
            if self.doc_session.base_layer.cache.base_path.as_ref() == Some(&new_base_path) {
                let mtime = read_mtime(&new_base_path).unwrap_or(None);
                let mapset_root = canonical_mapset_folder(&new_osu_path).unwrap_or_else(|_| new_osu_path.to_path_buf());
                self.doc_session.base_layer.cache.record_saved(mapset_root, new_base_path, mtime, layer);
            }
        }

        let mut migrated_project = false;
        let old_proj_path = projects_root.join(format!("{}.json", mapset_base_digest(missing_osu_path)));
        let new_proj_path = projects_root.join(format!("{}.json", mapset_base_digest(&new_osu_path)));
        if old_proj_path.is_file() && old_proj_path != new_proj_path && !new_proj_path.exists() && fs::copy(&old_proj_path, &new_proj_path).is_ok() {
            migrated_project = true;
        }

        // Replace missing path in recent maps list if present.
        for recent in &mut self.shell.preferences.recent {
            if *recent == missing_osu_path {
                *recent = new_osu_path.clone();
            }
        }
        self.save_preferences();

        RelinkMapsetResult {
            old_path: missing_osu_path.to_string_lossy().into_owned(),
            new_path: new_osu_path.to_string_lossy().into_owned(),
            migrated_base,
            migrated_project,
        }
    }
}

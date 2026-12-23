//! The one list of what dawsu! keeps about a map in its data folder, and whether a project file
//! holds it. A new store must be added here: `tests/store_list.rs` fails until it is.

use super::{DataRoots, MAX_DATA_BYTES};
use crate::project::Project;
use crate::{base_layer, export::last_export, export_manifest, generate_receipt, keysound_session, mapset_overview::volume_curves, original_snapshot, pending};
use dawsu_foundation::safe_write;
use dawsu_osu_format::check_map_path;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Folders and files of the data folder that a project file does not hold, and why.
#[cfg(test)]
pub(super) const NOT_PACKED: &[(&str, &str)] = &[
    ("pending-names", "made again when the map opens"),
    ("sessions", "made again when the map opens"),
    ("mapset-locks", "made again when the map opens"),
    ("original-snapshots", "belongs to this computer"),
    ("recovery", "belongs to this computer"),
    ("removed-samples", "belongs to this computer"),
    ("removed-samples.lock", "belongs to this computer"),
    ("renders", "belongs to this computer"),
    ("backups", "belongs to this computer"),
    ("stems", "belongs to this computer; the project names the stem it plays"),
    ("instrument-mappings", "belongs to the user"),
    ("open-projects", "belongs to this computer"),
    ("project-links", "belongs to this computer"),
    ("preferences.json", "belongs to the user"),
    ("drum-maps", "belongs to the user"),
];

/// Folders and files of the data folder that a project file does hold.
#[cfg(test)]
pub(super) const PACKED: &[&str] = &["projects", "keysounds-projects", "created-samples", "export-manifests", "sound-set-snapshots", "pending-samples"];

/// A record about the whole mapset.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum MapsetStore {
    SharedBase,
    VolumeCurves,
    CreatedSamples,
    ExportManifest,
    SavedHits,
}

impl MapsetStore {
    pub(super) const ALL: [Self; 5] = [Self::SharedBase, Self::VolumeCurves, Self::CreatedSamples, Self::ExportManifest, Self::SavedHits];

    /// Its name in the project file.
    pub(super) fn entry(self) -> &'static str {
        match self {
            Self::SharedBase => "data/base.json",
            Self::VolumeCurves => "data/volume-curves.json",
            Self::CreatedSamples => "data/created-samples.json",
            Self::ExportManifest => "data/export-manifest.json",
            Self::SavedHits => "data/saved-hits.json",
        }
    }

    /// Its place in the data folder for the canonical mapset folder `folder`.
    pub(super) fn path(self, roots: &DataRoots<'_>, folder: &Path) -> PathBuf {
        match self {
            Self::SharedBase => base_layer::folder_storage_path(roots.projects, folder),
            Self::VolumeCurves => volume_curves::storage_path(roots.projects, folder),
            Self::CreatedSamples => pending::ledger_path(roots.data, folder),
            Self::ExportManifest => export_manifest::manifest_path(roots.data, folder),
            Self::SavedHits => dawsu_sound_sets::snapshot::record_path(roots.data, folder),
        }
    }

    /// Reads the record as dawsu! itself does and writes it out again, so a field this dawsu!
    /// does not know is dropped. Refuses a damaged or newer record, and a file name in it that
    /// could leave the mapset folder.
    pub(super) fn checked(self, bytes: &[u8]) -> Result<Vec<u8>, String> {
        match self {
            Self::SharedBase => encode(&base_layer::parse_base(bytes)?),
            Self::VolumeCurves => volume_curves::encode(&volume_curves::parse(bytes).into_result()?),
            Self::CreatedSamples => {
                let files = pending::parse_ledger(bytes)?;
                files.iter().try_for_each(|file| pending::bare_name(&file.name))?;
                pending::encode_ledger(files)
            }
            Self::ExportManifest => {
                let manifest: export_manifest::ExportOwnershipManifest = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
                if manifest.version > export_manifest::MANIFEST_VERSION {
                    return Err(format!("Unsupported version {}.", manifest.version));
                }
                manifest.owned_samples.keys().try_for_each(|name| check_map_path(name).map_err(|e| crate::refusals::file_name(&e)))?;
                encode(&manifest)
            }
            Self::SavedHits => {
                let record: dawsu_sound_sets::SnapshotRecord = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
                record.entries.iter().flat_map(|entry| &entry.files).try_for_each(|file| pending::bare_name(&file.name))?;
                encode(&record)
            }
        }
    }
}

/// Everything in the data folder that is named after the canonical mapset folder `folder`, packed or
/// not. The kept copies in `pending-samples` belong to all maps, and backups stay.
pub(super) fn records(roots: &DataRoots<'_>, folder: &Path) -> Vec<PathBuf> {
    let mut records: Vec<PathBuf> = MapsetStore::ALL.iter().map(|store| store.path(roots, folder)).collect();
    records.push(MapsetStore::CreatedSamples.path(roots, folder).with_extension("lock"));
    records.push(original_snapshot::snapshot_dir(roots.data, folder));
    records.push(last_export::folder(roots.data, folder));
    let key = pending::mapset_key(folder);
    records.extend(["pending-names", "sessions"].map(|store| roots.data.join(store).join(&key)));
    records.extend(lock_files(roots, folder));
    let files = std::fs::read_dir(folder).into_iter().flatten().filter_map(Result::ok).map(|entry| entry.path());
    for map in files.filter(|path| path.extension().is_some_and(|e| e.eq_ignore_ascii_case("osu"))) {
        records.extend(Project::files(roots.projects, &map));
        records.extend([keysounds_path(roots, &map), generated_path(roots, &map)]);
    }
    records
}

/// The records about the whole mapset, by their name in the project file.
pub(crate) fn records_of_mapset(roots: &DataRoots<'_>, folder: &Path) -> Vec<(&'static str, PathBuf)> {
    MapsetStore::ALL.iter().map(|store| (store.entry(), store.path(roots, folder))).collect()
}

/// The keysound project and the Generate record of one difficulty.
pub(crate) fn records_of_map(roots: &DataRoots<'_>, map: &Path) -> [PathBuf; 2] {
    [keysounds_path(roots, map), generated_path(roots, map)]
}

/// The mapset's lock, and the journal an interrupted Save leaves beside it.
pub(super) fn lock_files(roots: &DataRoots<'_>, folder: &Path) -> [PathBuf; 2] {
    let lock = roots.data.join("mapset-locks").join(pending::mapset_key(folder));
    let journal = lock.with_extension("journal");
    [lock, journal]
}

/// The record of the difficulty Generate made from `map`.
pub(super) fn generated_path(roots: &DataRoots<'_>, map: &Path) -> PathBuf {
    generate_receipt::path(roots.projects, map)
}

pub(super) fn checked_generated(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let receipt = generate_receipt::parse(bytes)?;
    // Generate names its difficulty after the song, so unlike a sample's name it can have a comma.
    receipt.names().try_for_each(|name| pending::bare_name(&name.replace(',', "_")))?;
    encode(&receipt)
}

/// The record of the last Export into `map`: without it, every hit it wrote counts as unknown.
pub(crate) fn last_export_path(roots: &DataRoots<'_>, map: &Path) -> Result<PathBuf, String> {
    last_export::path(roots.data, map)
}

pub(super) fn keysounds_path(roots: &DataRoots<'_>, map: &Path) -> PathBuf {
    keysound_session::default_dawsuks_path_for(roots.data, map)
}

pub(super) fn encode<T: serde::Serialize>(value: &T) -> Result<Vec<u8>, String> {
    serde_json::to_vec_pretty(value).map_err(|e| e.to_string())
}

/// A record's bytes, or `None` when there is none.
pub(super) fn read(path: &Path) -> Result<Option<Vec<u8>>, String> {
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    let mut bytes = Vec::new();
    file.take(MAX_DATA_BYTES + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_DATA_BYTES { Err("it is too large".into()) } else { Ok(Some(bytes)) }
}

/// Puts a record in its place, never over an existing one.
pub(super) fn create(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let folder = path.parent().ok_or("A record has no folder.")?;
    std::fs::create_dir_all(folder).map_err(|e| format!("Creating {}: {e}", folder.display()))?;
    safe_write::create(path, bytes).map_err(|e| e.to_string())
}

//! The one list of what dawsu! keeps about a map in its data folder, and whether a project file
//! holds it. A new store must be added here: `tests/crates/dawsu-application/unit/project_file/tests/store_list.rs` fails until it is.

use super::{DataRoots, MAX_DATA_BYTES};
use crate::original_snapshot::recovery_set::{Change, optional};
use crate::project::Project;
use crate::{base_layer, export::last_export, export_manifest, generate_receipt, keysound_session, mapset_overview::volume_curves, original_snapshot, pending};
use dawsu_foundation::safe_write;
use dawsu_osu_format::{OsuFile, check_map_path};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Folders and files of the data folder that a project file does not hold, and why.
#[cfg(test)]
pub(super) const NOT_PACKED: &[(&str, &str)] = &[
    ("local-notes", "private modding feedback and reminders belong only to this computer"),
    ("pending-names", "made again when the map opens"),
    ("sessions", "made again when the map opens"),
    ("mapset-locks", "made again when the map opens"),
    ("original-snapshots", "belongs to this computer; the project names the difficulties dawsu! made"),
    ("recovery", "belongs to this computer"),
    ("removed-samples", "belongs to this computer"),
    ("removed-samples.lock", "belongs to this computer"),
    ("renders", "belongs to this computer"),
    ("exports", "hitsound-only exports are local output and can be made again"),
    ("backups", "belongs to this computer"),
    ("stems", "belongs to this computer; the project names the stem it plays"),
    ("instrument-mappings", "belongs to the user"),
    ("open-projects", "belongs to this computer"),
    ("project-links", "belongs to this computer"),
    ("project-offers", "remembers first visits on this computer"),
    ("preferences.json", "belongs to the user"),
    ("drum-maps", "belongs to the user"),
    ("drum-kits", "saved Drum Kits belong to the user, each map keeps its loaded assignments"),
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
            Self::SharedBase => base_layer::settle(&base_layer::folder_storage_path(roots.projects, folder)),
            Self::VolumeCurves => volume_curves::storage_path(roots.projects, folder),
            Self::CreatedSamples => pending::ledger_path(roots.data, folder),
            Self::ExportManifest => export_manifest::manifest_path(roots.data, folder),
            Self::SavedHits => dawsu_sound_sets::snapshot::record_path(roots.data, folder),
        }
    }

    /// The record's bytes, or `None` when there is none.
    pub(super) fn read(self, roots: &DataRoots<'_>, folder: &Path) -> Result<Option<Vec<u8>>, String> {
        let bytes = read(&self.path(roots, folder))?;
        // A Shared Base that waits beside its file can go to its place between the two steps.
        if bytes.is_none() { read(&self.path(roots, folder)) } else { Ok(bytes) }
    }

    /// As [`Self::path`], for a folder that is gone: nothing can tell its spelling any more.
    fn old_path(self, roots: &DataRoots<'_>, folder: &Path) -> PathBuf {
        match self {
            Self::VolumeCurves => volume_curves::path_as_is(roots.projects, folder),
            Self::ExportManifest => export_manifest::path_as_is(roots.data, folder),
            _ => self.path(roots, folder),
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

/// How the path of a map or folder that is gone can have been written when a record was named after
/// it. Some names count upper and lower case and the prefix of a long path, others do not.
fn spellings(path: &Path) -> Vec<PathBuf> {
    let plain = dawsu_foundation::path::plain_os_path(path);
    let mut all = vec![path.to_path_buf()];
    if cfg!(windows) {
        let text = plain.to_string_lossy().into_owned();
        // `\\server\share` is `\\?\UNC\server\share`.
        all.push(if text.starts_with(r"\\") { format!(r"\\?\UNC\{}", text.trim_start_matches('\\')) } else { format!(r"\\?\{text}") }.into());
        all.push(plain);
    }
    all
}

/// Where the record of a map or folder that is gone is, by how it is named.
fn old_place(path: &Path, named: impl Fn(&Path) -> PathBuf) -> PathBuf {
    spellings(path).iter().map(|path| named(path)).find(|record| record.exists()).unwrap_or_else(|| named(path))
}

/// The original files of a mapset that can be gone.
pub(super) fn snapshot(roots: &DataRoots<'_>, folder: &Path) -> PathBuf {
    old_place(folder, |folder| roots.data.join("original-snapshots").join(pending::mapset_key(folder)))
}

/// Where the windows that have a mapset open, which can be gone, leave their mark.
pub(super) fn open_marks(roots: &DataRoots<'_>, folder: &Path) -> Vec<PathBuf> {
    spellings(folder).iter().map(|folder| roots.data.join("sessions").join(pending::mapset_key(folder))).collect()
}

/// The records of the last Exports into a mapset that is gone.
pub(super) fn last_exports(roots: &DataRoots<'_>, folder: &Path) -> PathBuf {
    last_export::folder_as_is(roots.data, folder)
}

/// Where the records of the mapset that was in `old` are, and where they belong now that it is in
/// `new`. Locks and the journal of a cut-off write stay: they are about files that were there.
pub(super) fn places_of_mapset(roots: &DataRoots<'_>, old: &Path, new: &Path) -> Vec<(PathBuf, PathBuf)> {
    let names = |folder: &Path| roots.data.join("pending-names").join(pending::mapset_key(folder));
    let mut places = vec![(snapshot(roots, old), original_snapshot::snapshot_dir(roots.data, new)), (old_place(old, names), names(new))];
    places.extend(MapsetStore::ALL.map(|store| (old_place(old, |folder| store.old_path(roots, folder)), store.path(roots, new))));
    places
}

/// The same for one difficulty, without its session.
pub(super) fn places_of_map(roots: &DataRoots<'_>, old: &Path, new: &Path) -> Result<[(PathBuf, PathBuf); 3], String> {
    Ok([
        (old_place(old, |map| keysounds_path(roots, map)), keysounds_path(roots, new)),
        (generated_path(roots, old), generated_path(roots, new)),
        (last_export::path_as_is(roots.data, old)?, last_export_path(roots, new)?),
    ])
}

/// The record of the last Export into a difficulty that can be gone.
pub(super) fn export_of(roots: &DataRoots<'_>, map: &Path) -> Option<PathBuf> {
    last_export::path_as_is(roots.data, map).ok()
}

/// The file as the last Export wrote it.
pub(super) fn exported_file(roots: &DataRoots<'_>, map: &Path) -> Option<OsuFile> {
    last_export::written(&read(&export_of(roots, map)?).ok()??)
}

/// The records of the last Exports into the mapset that was in `old`, without those of `pairs`. A
/// record is named after the file name alone, which it keeps.
pub(super) fn places_of_exports(roots: &DataRoots<'_>, old: &Path, new: &Path, pairs: &[(PathBuf, PathBuf)]) -> Result<Vec<(PathBuf, PathBuf)>, String> {
    let to = last_export::folder(roots.data, new);
    let paired: Vec<PathBuf> = pairs.iter().filter_map(|(from, _)| export_of(roots, from)).collect();
    let records = last_export::all_in(&last_exports(roots, old))?.into_iter().filter(|record| !paired.contains(record));
    Ok(records.filter_map(|record| Some((record.clone(), to.join(record.file_name()?)))).collect())
}

/// The same for its session, which comes last: until it moved, the old name counts as the one
/// with the work.
pub(super) fn places_of_session(roots: &DataRoots<'_>, old: &Path, new: &Path) -> Vec<(PathBuf, PathBuf)> {
    let [old, new] = [old, new].map(|map| Project::files(roots.projects, map));
    old.into_iter().zip(new).rev().collect()
}

/// Gives the rows of one difficulty in the records of its mapset its new file name.
pub(super) fn rename_rows(roots: &DataRoots<'_>, folder: &Path, old: &Path, new: &Path) -> Result<(), String> {
    let name = |map: &Path| map.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let (old, new) = (name(old), name(new));
    if old.to_lowercase() == new.to_lowercase() {
        return Ok(());
    }
    type Rename = fn(&[u8], &str, &str) -> Option<Vec<u8>>;
    let stores: [(MapsetStore, Rename); 3] = [
        (MapsetStore::SharedBase, base_layer::rename_difficulty),
        (MapsetStore::VolumeCurves, volume_curves::rename_difficulty),
        (MapsetStore::ExportManifest, export_manifest::rename_difficulty),
    ];
    for (store, rename) in stores {
        // A damaged or newer record stays as it is.
        if let Some(renamed) = store.read(roots, folder)?.and_then(|bytes| rename(&bytes, &old, &new)) {
            // After a Revert, the sample names are only trusted while this file is as it was.
            let is_trusted = store == MapsetStore::ExportManifest && pending::ownership::Ownership::read(roots.data, folder).is_ok();
            safe_write::write_new(&store.path(roots, folder), &renamed).map_err(|e| e.to_string())?;
            if is_trusted {
                original_snapshot::recovery_set::update_records(roots.data, folder)?;
            }
        }
    }
    Ok(())
}

/// What a delete of the difficulty `map` changes in the records: those about it go, and those of the
/// mapset lose its rows. Changes nothing itself. A record that can't be read is an error.
pub(crate) fn records_without_map(roots: &DataRoots<'_>, map: &Path) -> Result<Vec<Change>, String> {
    let folder = map.parent().ok_or("Missing mapset folder")?;
    let name = map.file_name().and_then(|name| name.to_str()).ok_or("The difficulty has no usable file name.")?;
    let mut gone = Project::files(roots.projects, map);
    gone.extend(records_of_map(roots, map));
    gone.push(last_export_path(roots, map)?);
    let unreadable = |path: &Path, error: String| format!("{} can't be read, so nothing was deleted. {error}", dawsu_foundation::display_path(path));
    // Generate made it from one of the others. Its record would be taken for a new one of that name.
    for entry in std::fs::read_dir(folder).map_err(|e| e.to_string())? {
        let source = entry.map_err(|e| e.to_string())?.path();
        if source == map || !source.extension().is_some_and(|e| e.eq_ignore_ascii_case("osu")) {
            continue;
        }
        let record = generated_path(roots, &source);
        if let Some(bytes) = optional(&record)?
            && generate_receipt::parse(&bytes).map_err(|e| unreadable(&record, e))?.made(name)
        {
            gone.push(record);
        }
    }
    let mut changes = Vec::new();
    for path in gone {
        if let Some(bytes) = optional(&path)? {
            changes.push((path, Some(bytes), None));
        }
    }
    type Without = fn(&[u8], &str) -> Result<Option<Vec<u8>>, String>;
    let stores: [(MapsetStore, Without); 3] = [
        (MapsetStore::SharedBase, base_layer::without_difficulty),
        (MapsetStore::VolumeCurves, volume_curves::without_difficulty),
        (MapsetStore::ExportManifest, export_manifest::without_difficulty),
    ];
    for (store, without) in stores {
        let path = store.path(roots, folder);
        if let Some(bytes) = optional(&path)?
            && let Some(after) = without(&bytes, name).map_err(|e| unreadable(&path, e))?
        {
            changes.push((path, Some(bytes), Some(after)));
        }
    }
    Ok(changes)
}

/// Gives a row another name, never over one that is there. True when there was one to rename.
pub(crate) fn rename_row<T>(rows: &mut BTreeMap<String, T>, old: &str, new: &str) -> bool {
    if rows.contains_key(new) {
        return false;
    }
    let Some(row) = rows.remove(old) else { return false };
    rows.insert(new.to_owned(), row);
    true
}

/// A record by its name in the project file, with its bytes when there is one.
type Record = (&'static str, Result<Option<Vec<u8>>, String>);

/// The records about the whole mapset.
pub(crate) fn records_of_mapset(roots: &DataRoots<'_>, folder: &Path) -> [Record; 5] {
    MapsetStore::ALL.map(|store| (store.entry(), store.read(roots, folder)))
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

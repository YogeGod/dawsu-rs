//! Opens a project file into a new folder. The file can come from anyone: everything in it is
//! checked before the first byte is written, and a refused file leaves nothing behind.

use super::paths::{Cleaner, Direction};
use super::stores::{self, MapsetStore};
use super::working;
use super::{DataRoots, LocalPlaces, MANIFEST, MAP, MAX_DATA_BYTES, Manifest, NeededFile, NeededPlugin, Origin, damaged, read_manifest, text};
use crate::export::last_export;
use crate::original_snapshot::created;
use crate::pending;
use crate::project::{Project, SessionSettings};
use dawsu_foundation::safe_write;
use dawsu_keysounding::KeysoundProject;
use dawsu_osu_format::{ArchiveRefusal, OszLimits, ProjectArchive, check_map_path};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug)]
pub struct OpenRequest<'a> {
    pub file: &'a Path,
    /// The working folder to make. It must not be there yet; its own folder is made when missing.
    pub folder: &'a Path,
    pub roots: DataRoots<'a>,
    pub places: LocalPlaces<'a>,
    pub limits: OszLimits,
}

/// An opened project: a normal map in the working folder, with its data in dawsu!'s own places.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opened {
    /// The difficulty that was open, ready for `request_open`.
    pub map: PathBuf,
    pub origin: Origin,
    pub save_id: String,
    /// Plug-ins that are not on this computer. Their settings are kept.
    pub missing_plugins: Vec<NeededPlugin>,
    /// SoundFonts and stems that this computer has no place for.
    pub missing_files: Vec<NeededFile>,
}

/// The checked data of one difficulty.
struct DifficultyData {
    file: String,
    session: Option<SessionSettings>,
    keysounds: Option<Vec<u8>>,
    generated: Option<Vec<u8>>,
    last_export: Option<Vec<u8>>,
}

/// Everything in the file, checked, before anything is written.
pub(super) struct Checked {
    manifest: Manifest,
    map_files: Vec<String>,
    difficulties: Vec<DifficultyData>,
    mapset: BTreeMap<MapsetStore, Vec<u8>>,
    /// The difficulties dawsu! made, with the SHA-256 each still has.
    made: BTreeMap<String, String>,
    /// The kept copies, by their name in `pending-samples`.
    sounds: Vec<String>,
    missing_plugins: Vec<NeededPlugin>,
    missing_files: Vec<NeededFile>,
}

/// Inspect the active difficulty using Open's validation, without creating a working folder.
pub(crate) fn inspect(archive: &mut ProjectArchive, cancel: &dyn Fn() -> bool) -> Result<crate::working_copies::Summary, String> {
    let checked = check(archive, LocalPlaces::default(), cancel)?;
    let active = checked.manifest.open_difficulty;
    let mut others: BTreeMap<_, _> = checked.difficulties.into_iter().map(|d| (d.file, d.session)).collect();
    let session = others.remove(&active).flatten();
    Ok(crate::working_copies::Summary { active, names: checked.map_files, session, others, save_id: checked.manifest.save_id })
}

pub(super) fn check(archive: &mut ProjectArchive, places: LocalPlaces<'_>, cancel: &dyn Fn() -> bool) -> Result<Checked, String> {
    let manifest = read_manifest(archive, cancel)?;
    if let Some(outside) = manifest.imported.keys().find(|name| check_map_path(name).is_err()) {
        return Err(damaged(outside));
    }
    archive.check_empty_folders(MAP, &manifest.empty_folders).map_err(text)?;
    let mut left: BTreeSet<String> = archive.names().filter(|name| *name != MANIFEST).map(str::to_owned).collect();
    let map_files: Vec<String> = left.iter().filter_map(|name| name.strip_prefix(MAP)).map(str::to_owned).collect();
    left.retain(|name| !name.starts_with(MAP));
    // Each data entry is read once, by the one difficulty or record that names it.
    let mut take = |archive: &mut ProjectArchive, name: &str| -> Result<Vec<u8>, String> {
        if !left.remove(name) {
            return Err(damaged(name));
        }
        archive.read_cancellable(name, MAX_DATA_BYTES, cancel).map_err(text)
    };

    let mut has_second = false;
    let mut cleaner = Cleaner::new(Direction::Open(places));
    let (mut difficulties, mut seen, mut named, mut made) = (Vec::new(), BTreeSet::new(), BTreeSet::new(), BTreeMap::new());
    for entry in &manifest.difficulties {
        let file = entry.file.clone();
        let is_osu = Path::new(&file).extension().is_some_and(|e| e.eq_ignore_ascii_case("osu"));
        if !is_osu || file.contains('/') || !map_files.contains(&file) || !seen.insert(file.to_lowercase()) {
            return Err(damaged(&file));
        }
        // One that another program changed in the file is not dawsu!'s any more. It still opens.
        if let Some(hash) = &entry.created
            && archive.sha256(&format!("{MAP}{file}"), cancel).map_err(text)? == *hash
        {
            made.insert(file.clone(), hash.clone());
        }
        let mut data = DifficultyData { file, session: None, keysounds: None, generated: None, last_export: None };
        if let Some(name) = &entry.session {
            let mut settings = crate::project::parse(&take(archive, name)?).map_err(|e| inner(name, &e))?;
            for sound in settings.pending_samples.iter().flatten() {
                pending::bare_name(&sound.name).map_err(|_| damaged(name))?;
                named.insert(super::kept_name(&sound.sha256, &sound.name).ok_or_else(|| damaged(name))?);
            }
            cleaner.session(&mut settings);
            data.session = Some(settings);
        }
        if let Some(name) = &entry.keysounds {
            let json = String::from_utf8(take(archive, name)?).map_err(|_| damaged(name))?;
            let mut keysounds = KeysoundProject::from_json(&json).map_err(|e| inner(name, &e.to_string()))?;
            has_second |= keysounds.version == 2;
            cleaner.keysounds(&mut keysounds);
            data.keysounds = Some(keysounds.to_json().map_err(|e| e.to_string())?.into_bytes());
        }
        if let Some(name) = &entry.generated {
            data.generated = Some(stores::checked_generated(&take(archive, name)?).map_err(|e| inner(name, &e))?);
        }
        if let Some(name) = &entry.last_export {
            data.last_export = Some(last_export::checked(&take(archive, name)?).map_err(|e| inner(name, &e))?);
        }
        difficulties.push(data);
    }
    let has_rules = difficulties.iter().any(|d| d.session.as_ref().is_some_and(SessionSettings::has_stop_rules));
    super::check_edit_format(manifest.format, has_second, has_rules)?;
    if !difficulties.iter().any(|d| d.file == manifest.open_difficulty) {
        return Err(damaged(MANIFEST));
    }
    let mut mapset = BTreeMap::new();
    for store in MapsetStore::ALL {
        if archive.contains(store.entry()) {
            let bytes = take(archive, store.entry())?;
            mapset.insert(store, store.checked(&bytes).map_err(|e| inner(store.entry(), &e))?);
        }
    }
    // What is left can only be the sounds the sessions name, each with the content its name says.
    let mut sounds = Vec::new();
    for name in left {
        let kept = name.strip_prefix("data/pending/").filter(|kept| named.contains(*kept)).ok_or_else(|| damaged(&name))?;
        let sha256 = kept.split('.').next().unwrap_or_default();
        if archive.sha256(&name, cancel).map_err(text)? != sha256 {
            return Err(damaged(&name));
        }
        sounds.push(kept.to_owned());
    }
    let missing = cleaner.needed;
    Ok(Checked {
        manifest,
        map_files,
        difficulties,
        mapset,
        made,
        sounds,
        missing_plugins: missing.plugins.into_iter().collect(),
        missing_files: missing.files.into_iter().collect(),
    })
}

/// A data entry that is damaged, or that a newer dawsu! wrote. Every record's own reader says
/// "unsupported" for a version it does not know; `tests/crates/dawsu-application/unit/project_file/tests/bad_files.rs` holds each one to that.
fn inner(name: &str, error: &str) -> String {
    if error.contains("nsupported") {
        return "This project was saved by a newer dawsu!. Update dawsu! to open it.".into();
    }
    damaged(name)
}

/// The files made so far; dropped before [`Made::keep`], they are removed again.
#[derive(Default)]
struct Made {
    folder: Option<PathBuf>,
    records: Vec<PathBuf>,
    /// The folder made for the record of the difficulties that dawsu! made.
    snapshot: Option<PathBuf>,
}

impl Made {
    fn keep(mut self) {
        self.folder = None;
        self.snapshot = None;
        self.records.clear();
    }
}

impl Drop for Made {
    fn drop(&mut self) {
        for record in &self.records {
            let _ = std::fs::remove_file(record);
        }
        if let Some(snapshot) = &self.snapshot {
            // Never with anything in it: that would not be from this open.
            let _ = std::fs::remove_dir(snapshot);
        }
        if let Some(folder) = &self.folder {
            let _ = std::fs::remove_dir_all(folder);
        }
    }
}

/// Opens `request.file` into the new folder `request.folder`. On any error, that folder and
/// every record made for it are gone again and nothing else has changed.
pub fn open_project(request: &OpenRequest<'_>, cancel: &dyn Fn() -> bool, progress: &mut dyn FnMut(usize, usize)) -> Result<Opened, String> {
    let mut archive = ProjectArchive::open(request.file, request.limits).map_err(text)?;
    let checked = check(&mut archive, request.places, cancel)?;

    let making = |e: std::io::Error| format!("Making {}: {e}", request.folder.display());
    if let Some(parent) = request.folder.parent() {
        std::fs::create_dir_all(parent).map_err(making)?;
    }
    std::fs::create_dir(request.folder).map_err(making)?;
    let mut made = Made { folder: Some(request.folder.to_path_buf()), records: Vec::new(), snapshot: None };

    let folder = request.folder.join("map");
    std::fs::create_dir(&folder).map_err(making)?;
    let folder = folder.canonicalize().map_err(making)?;
    let total = checked.map_files.len() + checked.sounds.len();
    for (done, name) in checked.map_files.iter().enumerate() {
        archive.unpack(&format!("{MAP}{name}"), &folder.join(name), cancel).map_err(text)?;
        progress(done + 1, total);
    }
    for name in &checked.manifest.empty_folders {
        if cancel() {
            return Err(ArchiveRefusal::Cancelled.to_string());
        }
        std::fs::create_dir_all(folder.join(name)).map_err(|e| format!("Making the folder {name}: {e}"))?;
    }
    let staged = request.folder.join("sounds");
    for (done, kept) in checked.sounds.iter().enumerate() {
        archive.unpack(&format!("data/pending/{kept}"), &staged.join(kept), cancel).map_err(text)?;
        progress(checked.map_files.len() + done + 1, total);
    }

    write_records(&checked, request.roots, &folder, &mut made)?;
    keep_sounds(&checked.sounds, &staged, request.roots.data)?;
    if !checked.sounds.is_empty() {
        let _ = std::fs::remove_dir_all(&staged);
    }
    made.keep();
    let manifest = checked.manifest;
    Ok(Opened {
        map: folder.join(&manifest.open_difficulty),
        origin: Origin { project_id: manifest.project_id, imported: manifest.imported, left_out_videos: manifest.left_out_videos },
        save_id: manifest.save_id,
        missing_plugins: checked.missing_plugins,
        missing_files: checked.missing_files,
    })
}

/// Puts the records in their places for the new folder, and notes each one once it is made. One
/// that is there already belongs to another folder: it is refused and never removed.
fn write_records(checked: &Checked, roots: DataRoots<'_>, folder: &Path, made: &mut Made) -> Result<(), String> {
    // Only for a working folder: a project file never says who made a difficulty anywhere else.
    if !checked.made.is_empty() && working::is_inside(roots.data, folder) {
        let record = created::path(roots.data, folder);
        let snapshot = record.parent().ok_or("A record has no folder.")?;
        let making = |e: std::io::Error| format!("Making {}: {e}", snapshot.display());
        std::fs::create_dir_all(snapshot.parent().ok_or("A record has no folder.")?).map_err(making)?;
        // Fails when it is there: then it is about another folder.
        std::fs::create_dir(snapshot).map_err(making)?;
        made.snapshot = Some(snapshot.to_path_buf());
        stores::create(&record, &stores::encode(&checked.made)?)?;
        made.records.push(record);
    }
    let mut create = |path: PathBuf, bytes: &[u8]| {
        stores::create(&path, bytes)?;
        made.records.push(path);
        Ok::<_, String>(())
    };
    for data in &checked.difficulties {
        let map = folder.join(&data.file);
        if let Some(bytes) = &data.keysounds {
            create(stores::keysounds_path(&roots, &map), bytes)?;
        }
        if let Some(bytes) = &data.generated {
            create(stores::generated_path(&roots, &map), bytes)?;
        }
        if let Some(bytes) = &data.last_export {
            create(stores::last_export_path(&roots, &map)?, bytes)?;
        }
    }
    for (store, bytes) in &checked.mapset {
        create(store.path(&roots, folder), bytes)?;
    }
    for data in &checked.difficulties {
        let Some(settings) = &data.session else { continue };
        let map = folder.join(&data.file);
        let mut project = Project::load(roots.projects, None, &map)?;
        if project.has_saved_file {
            return Err("A session for this folder is there already.".into());
        }
        // An earlier session can have left its marker files, which are not ours to remove. A
        // failed save makes none.
        let new: Vec<PathBuf> = Project::files(roots.projects, &map).into_iter().filter(|file| !file.exists()).collect();
        project.save(settings.clone())?;
        made.records.extend(new);
    }
    Ok(())
}

/// Adds the sounds to the store all maps share. A file that is there is never replaced. One that
/// was added before a failure stays: it is named by its content, and dawsu! prunes unused ones.
fn keep_sounds(sounds: &[String], staged: &Path, data: &Path) -> Result<(), String> {
    if sounds.is_empty() {
        return Ok(());
    }
    let store = data.join("pending-samples");
    std::fs::create_dir_all(&store).map_err(|e| format!("Creating {}: {e}", store.display()))?;
    let _lock = pending::removed_samples_lock(data)?;
    for kept in sounds {
        let (from, to) = (staged.join(kept), store.join(kept));
        let same = || same_content(&from, &to);
        if same() {
            pending::touch(&to);
            continue;
        }
        match safe_write::copy_new(&from, &to) {
            Ok(()) => {}
            Err(_) if same() => {}
            Err(e) => return Err(format!("Could not keep a sound of the project: {e}")),
        }
    }
    Ok(())
}

fn same_content(a: &Path, b: &Path) -> bool {
    std::fs::read(a).is_ok_and(|a| std::fs::read(b).is_ok_and(|b| a == b))
}

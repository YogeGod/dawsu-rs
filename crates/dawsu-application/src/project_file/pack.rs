//! Packs a mapset and its data into a project file. The map and the data folder are only read.

use super::paths::{Cleaner, Direction};
use super::stores::{self, MapsetStore};
use super::working;
use super::{
    DataRoots, Difficulty, EXTENSION, FIRST_FORMAT, FORMAT, KEPT_VERSIONS, LocalPlaces, MANIFEST, MAP, Manifest, NeededFile, NeededPlugin, Origin, text,
};
use crate::export::last_export;
use crate::original_snapshot::created;
use crate::pending::PendingSample;
use crate::project::Project;
use crate::vst3::Vst3PluginInfo;
use dawsu_foundation::safe_write::{self, BackupPolicy, WriteOutcome};
use dawsu_keysounding::KeysoundProject;
use dawsu_osu_format::{ArchiveWriter, MapsetTree, OsuFile, OszLimits, ProjectArchive, mapset_tree};
use dawsu_sound_sets::library::new_id;
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};

/// What lazer plays as a video, and the containers mappers also use.
const VIDEOS: [&str; 10] = ["mp4", "mov", "avi", "flv", "mpg", "mpeg", "wmv", "m4v", "mkv", "webm"];

#[derive(Clone, Copy, Debug)]
pub struct PackRequest<'a> {
    /// The open difficulty. Its folder is what gets packed.
    pub map: &'a Path,
    pub roots: DataRoots<'a>,
    /// The open keysound project, when it is kept somewhere else than dawsu!'s own place for it.
    pub open_keysounds: Option<&'a Path>,
    /// `None` when this map becomes a project now.
    pub origin: Option<&'a Origin>,
    /// The scanned plug-ins, to name the ones the map plays.
    pub plugins: &'a [Vst3PluginInfo],
}

/// What was packed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Packed {
    pub origin: Origin,
    pub save_id: String,
    pub needed_plugins: Vec<NeededPlugin>,
    pub needed_files: Vec<NeededFile>,
    /// Where those files are on this computer. Not in the file.
    pub places: BTreeMap<NeededFile, PathBuf>,
    /// Sounds a session names whose kept copy was gone already, so they are not in the file.
    pub missing_sounds: Vec<String>,
}

/// Which file [`save_project`] may replace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expected {
    /// The project that was opened or last saved, by its save ID.
    Save(String),
    /// Nothing is there, or the user agreed to replace what is.
    Anything,
}

fn has_extension(name: &str, extensions: &[&str]) -> bool {
    Path::new(name).extension().and_then(|e| e.to_str()).is_some_and(|e| extensions.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// Writes the project to the new file `out` and reads it back fully. A failure leaves no file.
pub fn pack_project(request: &PackRequest<'_>, out: &Path, cancel: &dyn Fn() -> bool, progress: &mut dyn FnMut(usize, usize)) -> Result<Packed, String> {
    let writer = ArchiveWriter::create(out, OszLimits::default()).map_err(text)?;
    let packed = write_entries(request, writer, cancel, progress)?;
    match read_back(out, cancel) {
        Ok(()) => Ok(packed),
        Err(error) => {
            let _ = std::fs::remove_file(out);
            Err(error)
        }
    }
}

/// Reads every entry, then checks them as an open does: a project that would be refused later is
/// never saved.
fn read_back(out: &Path, cancel: &dyn Fn() -> bool) -> Result<(), String> {
    let mut archive = ProjectArchive::open(out, OszLimits::default()).map_err(text)?;
    archive.verify(cancel, &mut |_, _| {}).map_err(text)?;
    match super::open::check(&mut archive, LocalPlaces::default(), cancel) {
        Ok(_) => Ok(()),
        Err(error) if cancel() => Err(error),
        Err(error) => Err(format!("The project could not be opened again, so nothing was saved: {error}")),
    }
}

fn write_entries(
    request: &PackRequest<'_>,
    mut writer: ArchiveWriter,
    cancel: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<Packed, String> {
    let map = request.map.canonicalize().map_err(|e| format!("Opening {}: {e}", dawsu_foundation::display_path(request.map)))?;
    let folder = map.parent().ok_or("Missing mapset folder")?;
    let open_difficulty = file_name(&map)?;
    let MapsetTree { files, empty_folders } = mapset_tree(folder).map_err(|e| e.to_string())?;
    let difficulties: Vec<&String> = files.iter().filter(|name| !name.contains('/') && has_extension(name, &["osu"])).collect();

    let songs = songs(folder, &difficulties)?;
    let (videos, map_files): (Vec<&String>, Vec<&String>) =
        files.iter().partition(|name| has_extension(name, &VIDEOS) && !songs.contains(&name.to_lowercase()));
    let mut hashes = BTreeMap::new();
    for (done, name) in map_files.iter().enumerate() {
        let sha256 = writer.add_file(&format!("{MAP}{name}"), &folder.join(name), cancel).map_err(text)?;
        hashes.insert((*name).clone(), sha256);
        progress(done + 1, map_files.len());
    }

    let mut cleaner = Cleaner::new(Direction::Pack(LocalPlaces { plugins: request.plugins, files: None }));
    let (mut listed, mut sounds) = (Vec::new(), BTreeSet::new());
    let mut made = created::proven(request.roots.data, folder, &hashes, working::is_inside(request.roots.data, folder));
    let mut has_picked_drums = false;
    let mut has_performance = false;
    for (n, name) in difficulties.into_iter().enumerate() {
        let path = folder.join(name);
        let reading = |what: &str, error: String| format!("{what} of {name} could not be read, so nothing was saved: {error}");
        let mut entry = Difficulty { file: name.clone(), created: made.remove(name), ..Default::default() };

        let project = Project::load(request.roots.projects, request.roots.legacy, &path).map_err(|e| reading("The session", e))?;
        if project.has_saved_file {
            let mut settings = project.settings;
            has_picked_drums |= settings.silent_rows.is_some();
            sounds.extend(settings.pending_samples.iter().flatten().map(|PendingSample { name, sha256 }| (sha256.to_ascii_lowercase(), name.clone())));
            cleaner.session(&mut settings);
            let entry_name = format!("data/sessions/{n}.json");
            writer.add_bytes(&entry_name, &crate::project::encode(&settings)?).map_err(text)?;
            entry.session = Some(entry_name);
        }

        let bound = stores::keysounds_path(&request.roots, &path);
        let opened = request.open_keysounds.filter(|_| *name == open_difficulty);
        let bytes = stores::read(opened.unwrap_or(&bound)).map_err(|e| reading("The keysound project", e))?;
        if let (Some(gone), None) = (opened, &bytes) {
            return Err(reading("The keysound project", format!("{} is not there any more.", dawsu_foundation::display_path(gone))));
        }
        if let Some(bytes) = bytes {
            let json = String::from_utf8(bytes).map_err(|e| reading("The keysound project", e.to_string()))?;
            let mut keysounds = KeysoundProject::from_json(&json).map_err(|e| reading("The keysound project", e.to_string()))?;
            has_performance |= keysounds.document.has_performance_edits();
            cleaner.keysounds(&mut keysounds);
            let entry_name = format!("data/keysounds/{n}.dawsuks");
            writer.add_bytes(&entry_name, keysounds.to_json().map_err(|e| e.to_string())?.as_bytes()).map_err(text)?;
            entry.keysounds = Some(entry_name);
        }

        if let Some(bytes) = stores::read(&stores::generated_path(&request.roots, &path)).map_err(|e| reading("The Generate record", e))? {
            let bytes = stores::checked_generated(&bytes).map_err(|e| reading("The Generate record", e))?;
            let entry_name = format!("data/generated/{n}.json");
            writer.add_bytes(&entry_name, &bytes).map_err(text)?;
            entry.generated = Some(entry_name);
        }

        let record = stores::last_export_path(&request.roots, &path).and_then(|path| stores::read(&path));
        // dawsu! itself takes a damaged one for none, so it is no reason to stop.
        if let Some(Ok(bytes)) = record.map_err(|e| reading("The Export record", e))?.map(|bytes| last_export::checked(&bytes)) {
            let entry_name = format!("data/last-exports/{n}.last");
            writer.add_bytes(&entry_name, &bytes).map_err(text)?;
            entry.last_export = Some(entry_name);
        }
        listed.push(entry);
    }

    for store in MapsetStore::ALL {
        let path = store.path(&request.roots, folder);
        let reading = |error: String| format!("{} could not be read, so nothing was saved: {error}", path.display());
        if let Some(bytes) = store.read(&request.roots, folder).map_err(reading)? {
            writer.add_bytes(store.entry(), &store.checked(&bytes).map_err(reading)?).map_err(text)?;
        }
    }

    let missing_sounds = add_sounds(&mut writer, request.roots.data, &sounds, cancel)?;

    let mut origin = request.origin.cloned().unwrap_or_else(|| Origin { project_id: new_id("project"), imported: hashes, left_out_videos: Vec::new() });
    for video in videos {
        if !origin.left_out_videos.contains(video) {
            origin.left_out_videos.push(video.clone());
        }
    }
    let needed = cleaner.needed;
    let packed = Packed {
        origin,
        save_id: new_id("save"),
        needed_plugins: needed.plugins.into_iter().collect(),
        needed_files: needed.files.into_iter().collect(),
        places: needed.places,
        missing_sounds,
    };
    let needs_second = has_picked_drums || !empty_folders.is_empty() || listed.iter().any(|entry| entry.created.is_some());
    let manifest = Manifest {
        format: if has_performance {
            FORMAT
        } else if needs_second {
            super::SECOND_FORMAT
        } else {
            FIRST_FORMAT
        },
        dawsu_version: env!("CARGO_PKG_VERSION").into(),
        project_id: packed.origin.project_id.clone(),
        save_id: packed.save_id.clone(),
        open_difficulty,
        difficulties: listed,
        empty_folders,
        imported: packed.origin.imported.clone(),
        left_out_videos: packed.origin.left_out_videos.clone(),
        needed_plugins: packed.needed_plugins.clone(),
        needed_files: packed.needed_files.clone(),
    };
    writer.add_bytes(MANIFEST, &stores::encode(&manifest)?).map_err(text)?;
    writer.finish().map_err(text)?;
    Ok(packed)
}

fn file_name(path: &Path) -> Result<String, String> {
    Ok(path.file_name().and_then(|n| n.to_str()).ok_or("The difficulty has no usable file name.")?.to_owned())
}

/// The files the difficulties name as their song, lowercased, with `/`: a video can be one.
fn songs(folder: &Path, difficulties: &[&String]) -> Result<BTreeSet<String>, String> {
    let mut songs = BTreeSet::new();
    for name in difficulties {
        let bytes = std::fs::read(folder.join(name)).map_err(|e| format!("Reading {name}: {e}"))?;
        songs.extend(OsuFile::from_bytes(bytes).general("AudioFilename").map(|song| song.trim().replace('\\', "/").to_lowercase()));
    }
    Ok(songs)
}

/// The kept copies the sessions still play. Returns the names of those that are gone.
fn add_sounds(writer: &mut ArchiveWriter, data: &Path, sounds: &BTreeSet<(String, String)>, cancel: &dyn Fn() -> bool) -> Result<Vec<String>, String> {
    let (mut added, mut missing) = (BTreeSet::new(), Vec::new());
    for (sha256, name) in sounds {
        let kept = super::kept_name(sha256, name).ok_or_else(|| format!("The kept copy of {name} has no valid checksum."))?;
        let path = data.join("pending-samples").join(&kept);
        if added.contains(&kept) {
            continue;
        }
        if !path.is_file() {
            missing.push(name.clone());
            continue;
        }
        if writer.add_file(&format!("data/pending/{kept}"), &path, cancel).map_err(text)? != *sha256 {
            return Err(format!("The kept copy of {name} changed, so nothing was saved."));
        }
        added.insert(kept);
    }
    Ok(missing)
}

/// A finished project file beside the place it is for. It is removed when nobody puts it there.
pub(crate) struct Finished {
    temp: PathBuf,
    target: PathBuf,
}

impl Drop for Finished {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.temp);
    }
}

impl Finished {
    pub(crate) fn path(&self) -> &Path {
        &self.temp
    }

    /// Puts the file in place. The one that was there goes into `backups`, where the last five
    /// versions are kept. When a step fails, or the target is not the `expected` file any more,
    /// the target stays as it is.
    pub(crate) fn put_in_place(&self, expected: &Expected, backups: &Path) -> Result<WriteOutcome, String> {
        let target = &self.target;
        let is_current = || {
            match std::fs::metadata(target) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(true),
                Err(e) => return Err(e),
                Ok(meta) if meta.len() == 0 && matches!(expected, Expected::Anything) => return Ok(true),
                Ok(_) => {}
            }
            let checked = replaceable_save(target);
            match expected {
                Expected::Anything => checked.map(|_| true).map_err(io::Error::other),
                Expected::Save(id) => Ok(checked.is_ok_and(|now| now == *id)),
            }
        };
        safe_write::publish(&self.temp, target, &is_current, &BackupPolicy::new(backups, KEPT_VERSIONS)).map_err(|e| e.to_string())
    }
}

/// Check even a Save As destination. A current manifest can still contain newer keysounds.
fn replaceable_save(target: &Path) -> Result<String, String> {
    let mut archive = ProjectArchive::open(target, OszLimits::default()).map_err(text)?;
    let manifest = super::read_manifest(&mut archive, &|| false)
        .map_err(|error| error.replacen("This project", &target.file_name().unwrap_or_default().to_string_lossy(), 1))?;
    let mut has_second = false;
    let mut seen = BTreeSet::new();
    for entry in manifest.difficulties.iter().filter_map(|d| d.keysounds.as_deref()) {
        if !seen.insert(entry) {
            return Err(super::damaged(entry));
        }
        let bytes = archive.read(entry, super::MAX_DATA_BYTES).map_err(text)?;
        let json = std::str::from_utf8(&bytes).map_err(|_| super::damaged(entry))?;
        let project = KeysoundProject::from_json(json).map_err(|e| {
            if e.is_newer() {
                format!("{} was saved by a newer dawsu!. Choose another name.", target.file_name().unwrap_or_default().to_string_lossy())
            } else {
                super::damaged(entry)
            }
        })?;
        has_second |= project.version == 2;
    }
    super::check_keysound_format(manifest.format, has_second)?;
    Ok(manifest.save_id)
}

/// Packs into a new file beside `target`, which stays as it is.
pub(crate) fn pack_beside(
    request: &PackRequest<'_>,
    target: &Path,
    cancel: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<(Packed, Finished), String> {
    let folder = check_target(request.roots.data, request.map, target)?;
    let name = file_name(target)?;
    working::remove_left_behind(&folder, |left| {
        left.strip_prefix('.').and_then(|left| left.strip_prefix(&name)).and_then(|left| left.strip_prefix(PARTIAL)).is_some_and(super::valid_id)
    });
    let finished = Finished { temp: temporary(&folder, &name), target: target.to_path_buf() };
    Ok((pack_project(request, &finished.temp, cancel, progress)?, finished))
}

/// Packs the project and puts it in place at `target`, as [`Finished::put_in_place`] does.
pub fn save_project(
    request: &PackRequest<'_>,
    target: &Path,
    expected: &Expected,
    backups: &Path,
    cancel: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<(Packed, WriteOutcome), String> {
    let (packed, finished) = pack_beside(request, target, cancel, progress)?;
    let written = finished.put_in_place(expected, backups)?;
    Ok((packed, written))
}

/// The canonical folder of `target`. Refuses a place where dawsu! would later pack the project file
/// into itself, or remove it.
pub(crate) fn check_target(data: &Path, map: &Path, target: &Path) -> Result<PathBuf, String> {
    if !super::is_project_file(target) {
        return Err(format!("A dawsu! project file ends in .{EXTENSION}."));
    }
    let folder = target.parent().filter(|p| !p.as_os_str().is_empty()).ok_or("Choose a folder for the project file.")?;
    let folder = folder.canonicalize().map_err(|e| format!("Opening {}: {e}", dawsu_foundation::display_path(folder)))?;
    let mapset = map.parent().ok_or("Missing mapset folder")?.canonicalize().map_err(|e| e.to_string())?;
    if folder.starts_with(&mapset) {
        return Err("Save the project outside the map's own folder.".into());
    }
    if working::is_inside(data, &folder) {
        return Err("Save the project outside dawsu!'s own data folder.".into());
    }
    Ok(folder)
}

const PARTIAL: &str = ".partial-";

/// A free name beside the target that an `.osz` export and the next pack leave out.
fn temporary(folder: &Path, name: &str) -> PathBuf {
    folder.join(format!(".{name}{PARTIAL}{}", new_id("pack")))
}

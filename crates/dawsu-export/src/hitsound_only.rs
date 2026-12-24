use dawsu_foundation::safe_write;
use dawsu_osu_format::{OsuFile, check_map_path, path_on_disk};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, ErrorKind};
use std::path::{Component, Path, PathBuf};

/// Summary of the files in an isolated Hitsound-only export, including reused files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HitsoundOnlyExportResult {
    pub output_dir: PathBuf,
    pub osu_files: Vec<String>,
    /// The samples dawsu! made, then those of the mapset.
    pub sample_files: Vec<String>,
    /// The storyboards (`.osb`) of the mapset.
    pub storyboard_files: Vec<String>,
    pub copied_song: Option<String>,
}

enum Contents<'a> {
    Bytes(&'a [u8]),
    /// A file of the mapset.
    Copy(PathBuf),
}

impl Contents<'_> {
    fn reader(&self) -> io::Result<Box<dyn BufRead + '_>> {
        Ok(match self {
            Self::Bytes(bytes) => Box::new(*bytes),
            Self::Copy(path) => Box::new(BufReader::new(File::open(path)?)),
        })
    }

    fn publish(&self, destination: &Path) -> Result<(), dawsu_foundation::Error> {
        match self {
            Self::Bytes(bytes) => safe_write::create(destination, bytes),
            Self::Copy(source) => safe_write::copy_new(source, destination),
        }
    }
}

struct ExportFile<'a> {
    relative: PathBuf,
    contents: Contents<'a>,
}

/// Writes planned difficulties and samples, the files `kept` of the mapset, and the songs that are
/// there. A file of `kept` that is gone is an error.
/// Preflights every destination before creating any files. Completed files can be reused on retry.
pub fn write_hitsound_only_directory(
    mapset_root: &Path,
    output_dir: &Path,
    osu_files: &[(String, Vec<u8>)],
    samples: &[(String, Vec<u8>)],
    kept: &[String],
    cancelled: &dyn Fn() -> bool,
) -> Result<HitsoundOnlyExportResult, String> {
    let mapset = mapset_root.canonicalize().map_err(|error| format!("Could not open mapset folder {}: {error}", mapset_root.display()))?;
    let root = resolve_directory(output_dir)?;
    if within(&root, &mapset) {
        return Err("Hitsound-only export directory must be outside the mapset folder.".into());
    }

    let mut files = Vec::with_capacity(osu_files.len() + samples.len() + kept.len() + 1);
    for (name, bytes) in osu_files.iter().chain(samples) {
        if name.contains(['/', '\\']) || normalized_relative(name).is_none() {
            return Err(format!("Unsafe Hitsound-only output filename: {name}"));
        }
        files.push(ExportFile { relative: PathBuf::from(name), contents: Contents::Bytes(bytes) });
    }

    let mut from_mapset = BTreeSet::new();
    for name in kept {
        let relative = normalized_relative(name).ok_or_else(|| format!("Unsafe Hitsound-only output filename: {name}"))?;
        from_mapset.insert(relative.as_os_str().to_ascii_lowercase());
        files.push(copy_of(&mapset, relative)?.ok_or_else(|| format!("{name} is not in the mapset folder any more."))?);
    }
    let mut copied_song = None;
    for (_, bytes) in osu_files {
        let Some(filename) = OsuFile::read(bytes.clone()).file.general("AudioFilename") else { continue };
        let name = filename.trim().trim_matches('"');
        let Some(relative) = normalized_relative(name) else { continue };
        let key = relative.as_os_str().to_ascii_lowercase();
        let Some(song) = copy_of(&mapset, relative)? else { continue };
        copied_song.get_or_insert_with(|| name.to_owned());
        // Most difficulties have the same song.
        if from_mapset.insert(key) {
            files.push(song);
        }
    }

    let mut planned = BTreeMap::<_, &ExportFile<'_>>::new();
    for file in &files {
        check_cancelled(cancelled)?;
        let key = file.relative.as_os_str().to_ascii_lowercase();
        if let Some(previous) = planned.get(&key) {
            let matches = readers_equal(previous.contents.reader(), file.contents.reader()).map_err(|error| file_error("check", &file.relative, error))?;
            if !matches {
                return Err(conflict(&file.relative));
            }
        } else {
            let destination = checked_destination(&root, &mapset, &file.relative)?;
            existing_matches(&destination, file)?;
            planned.insert(key, file);
        }
    }
    for file in &files {
        if file.relative.ancestors().skip(1).any(|parent| planned.contains_key(&parent.as_os_str().to_ascii_lowercase())) {
            return Err(conflict(&file.relative));
        }
    }

    check_cancelled(cancelled)?;
    fs::create_dir_all(&root).map_err(|error| format!("Could not create export directory {}: {error}", root.display()))?;
    // Keep difficulty, sample, mapset file and song write order so a retry can reuse completed files.
    for file in &files {
        check_cancelled(cancelled)?;
        let destination = checked_destination(&root, &mapset, &file.relative)?;
        if existing_matches(&destination, file)? {
            continue;
        }
        fs::create_dir_all(destination.parent().expect("resolved destination has a parent"))
            .map_err(|error| file_error("create a folder for", &file.relative, error))?;
        if let Err(error) = file.contents.publish(&destination) {
            // A file may have appeared since the check. Accept it only if its bytes match.
            if !existing_matches(&destination, file)? {
                return Err(file_error("write", &file.relative, error));
            }
        }
    }

    let (storyboards, kept): (Vec<_>, Vec<_>) = kept.iter().cloned().partition(|name| name.to_ascii_lowercase().ends_with(".osb"));
    Ok(HitsoundOnlyExportResult {
        output_dir: output_dir.to_path_buf(),
        osu_files: osu_files.iter().map(|(name, _)| name.clone()).collect(),
        sample_files: samples.iter().map(|(name, _)| name.clone()).chain(kept).collect(),
        storyboard_files: storyboards,
        copied_song,
    })
}

/// The file `relative` of the mapset, or `None` when it is not there.
fn copy_of(mapset: &Path, relative: PathBuf) -> Result<Option<ExportFile<'static>>, String> {
    let source = path_on_disk(mapset, &relative.to_string_lossy());
    match fs::metadata(&source) {
        Ok(metadata) if metadata.is_file() => {
            let source = source.canonicalize().map_err(|error| file_error("check the source of", &relative, error))?;
            if !within(&source, mapset) {
                return Err(format!("{} must be inside the mapset folder.", relative.display()));
            }
            Ok(Some(ExportFile { relative, contents: Contents::Copy(source) }))
        }
        Ok(_) => Ok(None),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("Could not read {}: {error}", relative.display())),
    }
}

fn normalized_relative(name: &str) -> Option<PathBuf> {
    check_map_path(name).ok()?;
    let mut relative = PathBuf::new();
    for component in Path::new(&name.replace('\\', "/")).components() {
        match component {
            Component::Normal(name) => relative.push(name),
            Component::CurDir => {}
            Component::ParentDir if relative.pop() => {}
            _ => return None,
        }
    }
    (!relative.as_os_str().is_empty()).then_some(relative)
}

/// Resolves links in the existing prefix, even when the requested export folder is new.
fn resolve_directory(path: &Path) -> Result<PathBuf, String> {
    let error = |error: io::Error| format!("Could not open export directory {}: {error}", path.display());
    let absolute = std::path::absolute(path).map_err(error)?;
    let mut missing = Vec::new();
    for ancestor in absolute.ancestors() {
        match ancestor.canonicalize() {
            Ok(mut resolved) => {
                if !resolved.is_dir() {
                    return Err(format!("Export directory {} is not a folder.", ancestor.display()));
                }
                resolved.extend(missing.into_iter().rev());
                return Ok(resolved);
            }
            Err(failure) if failure.kind() == ErrorKind::NotFound && ancestor.file_name().is_some() => {
                missing.push(ancestor.file_name().unwrap());
            }
            Err(failure) => return Err(error(failure)),
        }
    }
    Err(format!("Could not resolve export directory {}.", path.display()))
}

fn within(path: &Path, root: &Path) -> bool {
    path.components().zip(root.components()).all(|(a, b)| if cfg!(windows) { a.as_os_str().eq_ignore_ascii_case(b.as_os_str()) } else { a == b })
        && path.components().count() >= root.components().count()
}

fn path_key(path: &Path) -> std::ffi::OsString {
    if cfg!(windows) { path.as_os_str().to_ascii_lowercase() } else { path.as_os_str().to_owned() }
}

fn checked_destination(root: &Path, mapset: &Path, relative: &Path) -> Result<PathBuf, String> {
    let destination = root.join(relative);
    let parent = destination.parent().expect("export path has a parent");
    let resolved = resolve_directory(parent).map_err(|error| file_error("check", relative, error))?;
    if !within(&resolved, root) || within(&resolved, mapset) || path_key(&resolved) != path_key(parent) {
        return Err(conflict(relative));
    }
    Ok(destination)
}

fn existing_matches(destination: &Path, file: &ExportFile<'_>) -> Result<bool, String> {
    match fs::symlink_metadata(destination) {
        Ok(metadata) if metadata.is_file() => {
            let actual = File::open(destination).map(BufReader::new);
            if readers_equal(file.contents.reader(), actual).map_err(|error| file_error("check", &file.relative, error))? {
                Ok(true)
            } else {
                Err(conflict(&file.relative))
            }
        }
        Ok(_) => Err(conflict(&file.relative)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(file_error("check", &file.relative, error)),
    }
}

fn readers_equal(left: io::Result<impl BufRead>, right: io::Result<impl BufRead>) -> io::Result<bool> {
    let mut left = left?;
    let mut right = right?;
    loop {
        let a = left.fill_buf()?;
        let b = right.fill_buf()?;
        let count = a.len().min(b.len());
        if count == 0 {
            return Ok(a.len() == b.len());
        }
        if a[..count] != b[..count] {
            return Ok(false);
        }
        left.consume(count);
        right.consume(count);
    }
}

fn check_cancelled(cancelled: &dyn Fn() -> bool) -> Result<(), String> {
    if cancelled() { Err("Hitsound-only export cancelled.".into()) } else { Ok(()) }
}

fn conflict(path: &Path) -> String {
    format!("Hitsound-only export conflicts with {}. Choose another folder or resolve the conflict and retry.", path.display())
}

fn file_error(action: &str, path: &Path, error: impl std::fmt::Display) -> String {
    format!("Could not {action} Hitsound-only export file {}: {error}", path.display())
}

#[cfg(test)]
mod tests;

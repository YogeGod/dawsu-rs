//! Worker-only, read-only discovery. Nothing here opens a session or updates the Songs index.
use crate::{project::SessionSettings, project_file};
use dawsu_foundation::digest::sha256_hex;
use dawsu_osu_format::{OsuFile, OszLimits, ProjectArchive};
use std::{
    collections::BTreeSet,
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::SystemTime,
};

const AUDIO: u64 = 128 << 20;
const MAP: u64 = 32 << 20;
const MAX_FILES: usize = 500_000;
type Cancel<'a> = &'a dyn Fn() -> bool;

#[derive(Clone, Debug, PartialEq)]
pub enum Query {
    Title(String),
    Sound(PathBuf),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub path: PathBuf,
    pub title: String,
    pub difficulty: String,
    file: String,
    pub modified: Option<SystemTime>,
    pub details: String,
    pub first_ms: Option<f64>,
    pub first_use: Option<(String, String)>,
    pub exact_file: bool,
    pub map_digest: String,
    save_id: String,
    source_digest: String,
}

#[derive(Default, Debug)]
pub struct Results {
    pub peaks: Vec<f32>,
    pub confirmed: usize,
    pub exact: usize,
    pub rows: Vec<Row>,
    pub skipped: Vec<String>,
    pub checked: usize,
}

pub(crate) struct Summary {
    pub active: String,
    pub others: std::collections::BTreeMap<String, Option<SessionSettings>>,
    pub names: Vec<String>,
    pub session: Option<SessionSettings>,
    pub save_id: String,
}

fn check(cancel: Cancel<'_>) -> Result<(), String> {
    if cancel() { Err("Search cancelled".into()) } else { Ok(()) }
}
fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn stamp(path: &Path) -> Result<(u64, Option<SystemTime>), String> {
    let m = fs::metadata(path).map_err(error)?;
    Ok((m.len(), m.modified().ok()))
}
fn read(path: &Path, limit: u64, cancel: Cancel<'_>) -> Result<Vec<u8>, String> {
    let before = stamp(path)?;
    if before.0 > limit {
        return Err("File exceeds the search limit".into());
    }
    let mut file = fs::File::open(path).map_err(error)?;
    if !file.metadata().map_err(error)?.is_file() {
        return Err("Expected a file".into());
    }
    let mut bytes = Vec::new();
    let mut chunk = [0; 32768];
    loop {
        check(cancel)?;
        let n = file.read(&mut chunk).map_err(error)?;
        if n == 0 {
            break;
        }
        if bytes.len() as u64 + n as u64 > limit {
            return Err("File grew during search".into());
        }
        bytes.extend_from_slice(&chunk[..n]);
    }
    if before != stamp(path)? || before.0 != bytes.len() as u64 {
        return Err("File changed during search".into());
    }
    Ok(bytes)
}

fn extension(path: &Path, ext: &str) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext))
}
fn walk(root: &Path, cancel: Cancel<'_>, left: &mut usize, mut visit: impl FnMut(PathBuf)) -> Result<(), String> {
    let mut dirs = vec![root.to_owned()];
    while let Some(dir) = dirs.pop() {
        check(cancel)?;
        for entry in fs::read_dir(dir).map_err(error)? {
            check(cancel)?;
            *left = left.checked_sub(1).ok_or("Search limit reached")?;
            let entry = entry.map_err(error)?;
            let kind = entry.file_type().map_err(error)?;
            if kind.is_symlink() {
                continue;
            }
            if kind.is_dir() {
                let path = entry.path().canonicalize().map_err(error)?;
                if path.starts_with(root) && path == entry.path() {
                    dirs.push(path)
                }
            } else if kind.is_file() {
                visit(entry.path())
            }
        }
    }
    Ok(())
}

pub fn scan(roots: &[PathBuf], query: &Query, cancel: Cancel<'_>) -> Result<Results, String> {
    scan_in(roots, query, None, cancel)
}

pub fn scan_in(roots: &[PathBuf], query: &Query, data: Option<&Path>, cancel: Cancel<'_>) -> Result<Results, String> {
    check(cancel)?;
    let needle = match query {
        Query::Sound(path) => {
            let bytes = read(path, AUDIO, cancel)?;
            if bytes.is_empty() {
                return Err("This sample is empty".into());
            }
            Some((path.as_path(), bytes))
        }
        _ => None,
    };
    let mut results = Results::default();
    if let Some((path, _)) = &needle
        && let Ok(clip) = dawsu_audio::decode_prefix_with_cancel(path, 480_000, cancel)
    {
        results.peaks = clip.peaks(320);
    }
    let mut paths = BTreeSet::new();
    let mut left = MAX_FILES;
    for root in roots {
        check(cancel)?;
        let result = root.canonicalize().map_err(error).and_then(|path| {
            if path.is_dir() {
                walk(&path, cancel, &mut left, |p| {
                    if extension(&p, "osu") || project_file::is_project_file(&p) {
                        paths.insert(p);
                    }
                })
            } else if extension(&path, "osu") || project_file::is_project_file(&path) {
                paths.insert(path);
                Ok(())
            } else {
                Err("Expected an .osu or .dawsuhs file".into())
            }
        });
        if let Err(e) = result {
            results.skipped.push(format!("{} · {e}", dawsu_foundation::display_path(root)))
        }
    }
    let digest = needle.as_ref().map(|(_, b)| sha256_hex(b)).unwrap_or_default();
    for path in paths {
        check(cancel)?;
        results.checked += 1;
        match inspect(&path, query, needle.as_ref(), &digest, data, cancel) {
            Ok((rows, skipped)) => {
                results.rows.extend(rows);
                results.skipped.extend(skipped);
            }
            Err(e) => results.skipped.push(format!("{} · {e}", dawsu_foundation::display_path(&path))),
        }
    }
    check(cancel)?;
    if let Some((path, bytes)) = needle
        && read(path, AUDIO, cancel)? != bytes
    {
        return Err("Sample changed. Search again.".into());
    }
    results.rows.sort_by_key(|r| (r.first_ms.is_none(), !r.exact_file, std::cmp::Reverse(r.modified)));
    results.confirmed = results.rows.partition_point(|row| row.first_ms.is_some());
    results.exact = results.rows.partition_point(|row| row.first_ms.is_some() || row.exact_file);
    Ok(results)
}

struct Files<'a> {
    root: &'a Path,
    archive: Option<ProjectArchive>,
    audio_matches: std::collections::BTreeMap<String, bool>,
    data: Option<&'a Path>,
    cancel: Cancel<'a>,
}
impl Files<'_> {
    fn matches_audio(&mut self, name: &str, bytes: &[u8]) -> Result<bool, String> {
        if let Some(result) = self.audio_matches.get(name) {
            return Ok(*result);
        }
        let size = if let Some(archive) = &mut self.archive {
            archive.entry_size(&format!("map/{name}")).ok_or("Unreadable audio entry")?
        } else {
            stamp(&self.root.join(name))?.0
        };
        let matched = size == bytes.len() as u64 && self.read(name, AUDIO, false)? == bytes;
        self.audio_matches.insert(name.to_owned(), matched);
        Ok(matched)
    }
    fn read(&mut self, name: &str, limit: u64, staged: bool) -> Result<Vec<u8>, String> {
        check(self.cancel)?;
        dawsu_osu_format::check_map_path(name).map_err(|refusal| refusal.reason.to_owned())?;
        if let Some(archive) = &mut self.archive {
            let prefix = if staged { "data/pending/" } else { "map/" };
            return archive.read_cancellable(&format!("{prefix}{name}"), limit, self.cancel).map_err(error);
        }
        let pending;
        let root = if staged {
            pending = self.data.ok_or("No staged files")?.join("pending-samples").canonicalize().map_err(error)?;
            &pending
        } else {
            self.root
        };
        let path = root.join(name).canonicalize().map_err(error)?;
        if !path.starts_with(root) {
            return Err("File outside this folder".into());
        }
        read(&path, limit, self.cancel)
    }
}

fn inspect(
    path: &Path,
    query: &Query,
    needle: Option<&(&Path, Vec<u8>)>,
    digest: &str,
    data: Option<&Path>,
    cancel: Cancel<'_>,
) -> Result<(Vec<Row>, Vec<String>), String> {
    let before = stamp(path)?;
    let root = path.parent().ok_or("Missing parent")?;
    let mut files = Files { root, archive: None, data, cancel, audio_matches: Default::default() };
    let mut info = if project_file::is_project_file(path) {
        let mut archive = ProjectArchive::open(path, OszLimits::default()).map_err(error)?;
        let info = project_file::inspect(&mut archive, cancel)?;
        files.archive = Some(archive);
        info
    } else {
        let mut names = vec![];
        let mut session = None;
        if needle.is_some() {
            let mut left = 50_000;
            walk(root, cancel, &mut left, |p| {
                if let Ok(name) = p.strip_prefix(root) {
                    names.push(name.to_string_lossy().replace('\\', "/"))
                }
            })?;
            names.sort();
            if let Some(data) = data
                && let Some(record) = crate::project::Project::files(&data.join("projects"), path).first()
                && record.try_exists().map_err(error)?
            {
                let canonical = record.canonicalize().map_err(error)?;
                if !canonical.starts_with(data.canonicalize().map_err(error)?) {
                    return Err("Session outside data folder".into());
                }
                session = Some(crate::project::parse(&read(&canonical, 192 << 20, cancel)?)?);
            }
        }
        Summary {
            active: path.file_name().and_then(|n| n.to_str()).ok_or("Invalid name")?.into(),
            names,
            session,
            others: Default::default(),
            save_id: String::new(),
        }
    };
    let mut rows = Vec::new();
    let mut skipped = Vec::new();
    let others = std::mem::take(&mut info.others);
    let mut next = others.into_iter();
    loop {
        let bytes = files.read(&info.active, MAP, false)?;
        let map_digest = sha256_hex(&bytes);
        let map = OsuFile::from_bytes(bytes);
        if map.format_version().is_none() {
            return Err("Unreadable beatmap".into());
        }
        let meta = |key| map.value("Metadata", key).unwrap_or_default();
        let title = meta("Title");
        let unicode = meta("TitleUnicode");
        if let Query::Title(q) = query
            && ![&title, &unicode].iter().any(|t| t.to_lowercase().contains(&q.trim().to_lowercase()))
        {
            return Ok((rows, skipped));
        }
        let mut row = Row {
            path: path.to_owned(),
            title: format!("{} · {}", meta("Artist"), if title.is_empty() { unicode } else { title }),
            difficulty: meta("Version"),
            file: info.active.clone(),
            modified: before.1,
            details: String::new(),
            first_ms: None,
            first_use: None,
            exact_file: false,
            map_digest,
            save_id: info.save_id.clone(),
            source_digest: digest.into(),
        };
        if let Some((source, bytes)) = needle {
            match uses::find(&mut files, &info, &map, source, bytes, &mut row) {
                Ok(()) if !row.details.is_empty() => rows.push(row),
                Ok(()) => {}
                Err(e) => skipped.push(format!("{} / {} · {e}", dawsu_foundation::display_path(path), info.active)),
            }
            let Some((file, session)) = next.next() else { break };
            info.active = file;
            info.session = session;
        } else {
            rows.push(row);
            break;
        }
    }
    if before != stamp(path)? {
        return Err("Changed during search".into());
    }
    Ok((rows, skipped))
}

impl Row {
    /// Only use a difficulty the open document lists, never join an archive name onto a disk path.
    pub fn sibling(&self, app: &crate::Application) -> Option<PathBuf> {
        let project = app.project_file()?;
        if dawsu_foundation::display_path(project) != dawsu_foundation::display_path(&self.path) {
            return None;
        }
        let doc = app.document()?;
        doc.difficulties.iter().find(|path| path.parent() == doc.path.parent() && path.file_name() == Some(self.file.as_ref()) && *path != &doc.path).cloned()
    }
    /// Compare the loaded revision without reading the whole document on the UI thread.
    pub fn is_loaded(&self, app: &crate::Application) -> bool {
        app.document().is_some_and(|doc| {
            let path = app.project_file().unwrap_or(&doc.path);
            dawsu_foundation::display_path(path) == dawsu_foundation::display_path(&self.path)
                && doc.path.file_name() == Some(self.file.as_ref())
                && doc.last_synced_sha256 == self.map_digest
        })
    }
}
mod uses;

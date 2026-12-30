//! The zip container of a `.dawsuhs` project file. It knows names, sizes and bytes, not what they
//! mean: `dawsu-application` decides what goes in. Packing and opening use the same name checks
//! and limits, so dawsu! never saves a project that it would refuse to open. Every call blocks.

use crate::osz::{OszLimits, collect, decode_entry_name, safe_name};
use crate::{Error, empty_folders};
use dawsu_foundation::digest::Sha256;
use dawsu_foundation::safe_write::flush_to_disk;
use std::collections::{BTreeMap, HashSet};
use std::fmt;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

/// Why a project file is not accepted, or not written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArchiveRefusal {
    /// The file is not a zip archive, or it was cut off.
    NotAnArchive(String),
    TooLarge,
    TooManyEntries,
    /// A name that could leave the folder, is not a plain file name on every system, or is there twice.
    UnsafeName(String),
    /// This entry is missing or does not hold what was packed.
    Damaged(String),
    Cancelled,
}

impl fmt::Display for ArchiveRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAnArchive(_) => write!(f, "This is not a dawsu! project file, or it is damaged."),
            Self::TooLarge => write!(f, "The project is too large."),
            Self::TooManyEntries => write!(f, "The project has too many files."),
            Self::UnsafeName(name) => write!(f, "The project has a file name that cannot be used: {name:?}."),
            Self::Damaged(name) => write!(f, "The project file is damaged ({name})."),
            Self::Cancelled => write!(f, "Cancelled."),
        }
    }
}

/// A refusal, told apart from a file-system failure.
#[derive(Debug)]
pub enum ArchiveError {
    Refused(ArchiveRefusal),
    Io(Error),
}

impl fmt::Display for ArchiveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(refusal) => refusal.fmt(f),
            Self::Io(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for ArchiveError {}

impl From<ArchiveRefusal> for ArchiveError {
    fn from(refusal: ArchiveRefusal) -> Self {
        Self::Refused(refusal)
    }
}

impl From<Error> for ArchiveError {
    fn from(error: Error) -> Self {
        Self::Io(error)
    }
}

/// Every plain file of a mapset folder as a relative `/` path, in byte order. Symlinks and
/// dawsu!'s own working files are left out, as in an `.osz`.
pub fn mapset_files(folder: &Path) -> Result<Vec<String>, Error> {
    Ok(mapset_tree(folder)?.files)
}

/// What a project holds of a mapset folder, as relative `/` paths in byte order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MapsetTree {
    /// As [`mapset_files`] gives them.
    pub files: Vec<String>,
    /// The folders without any of those files. One inside another is listed alone: `Kicks/Deep`.
    pub empty_folders: Vec<String>,
}

pub fn mapset_tree(folder: &Path) -> Result<MapsetTree, Error> {
    let mut tree = MapsetTree::default();
    collect(folder, "", &mut tree.files, &mut tree.empty_folders)?;
    tree.files.sort();
    tree.empty_folders.sort();
    Ok(tree)
}

/// Files that are compressed already: packing them again costs time and saves nothing.
fn stored(name: &str) -> bool {
    let extension = Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or("");
    ["ogg", "mp3", "jpg", "jpeg", "png"].iter().any(|e| extension.eq_ignore_ascii_case(e))
}

/// Copies up to `room` bytes and hashes them; more than that is `TooLarge`. `reading` and
/// `writing` turn a failure of either side into the caller's error.
fn copy_hashed(
    from: &mut dyn Read,
    to: &mut dyn Write,
    room: u64,
    cancel: &dyn Fn() -> bool,
    reading: impl Fn(io::Error) -> ArchiveError,
    writing: impl Fn(io::Error) -> ArchiveError,
) -> Result<(u64, String), ArchiveError> {
    let (mut buffer, mut hash, mut total) = (vec![0u8; 128 * 1024], Sha256::new(), 0u64);
    loop {
        if cancel() {
            return Err(ArchiveRefusal::Cancelled.into());
        }
        let n = match from.read(&mut buffer) {
            Ok(0) => return Ok((total, hash.finish_hex())),
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(reading(e)),
        };
        total += n as u64;
        if total > room {
            return Err(ArchiveRefusal::TooLarge.into());
        }
        hash.update(&buffer[..n]);
        to.write_all(&buffer[..n]).map_err(&writing)?;
    }
}

/// Writes a new project file entry by entry. Without [`ArchiveWriter::finish`] the file is removed.
pub struct ArchiveWriter {
    zip: Option<zip::ZipWriter<fs::File>>,
    path: PathBuf,
    limits: OszLimits,
    names: HashSet<String>,
    bytes: u64,
}

impl ArchiveWriter {
    /// Starts a new file; one that is already there is never written over.
    pub fn create(path: &Path, limits: OszLimits) -> Result<Self, ArchiveError> {
        let file = fs::File::create_new(path).map_err(|e| Error::io("writing the project", path, e))?;
        Ok(Self { zip: Some(zip::ZipWriter::new(file)), path: path.to_path_buf(), limits, names: HashSet::new(), bytes: 0 })
    }

    fn failed(&self, error: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> ArchiveError {
        Error::io("writing the project", &self.path, io::Error::other(error)).into()
    }

    fn start(&mut self, name: &str) -> Result<(), ArchiveError> {
        if !safe_name(name) || !self.names.insert(name.to_lowercase()) {
            return Err(ArchiveRefusal::UnsafeName(name.into()).into());
        }
        if self.names.len() > self.limits.max_entries {
            return Err(ArchiveRefusal::TooManyEntries.into());
        }
        let method = if stored(name) { zip::CompressionMethod::Stored } else { zip::CompressionMethod::Deflated };
        // One fixed time, so the same project packs to the same bytes.
        let options = zip::write::SimpleFileOptions::default().compression_method(method).last_modified_time(zip::DateTime::default()).unix_permissions(0o644);
        let started = self.zip.as_mut().expect("the writer is open until finish").start_file(name, options);
        started.map_err(|e| self.failed(e))
    }

    fn add(&mut self, name: &str, from: &mut dyn Read, source: &Path, cancel: &dyn Fn() -> bool) -> Result<String, ArchiveError> {
        self.start(name)?;
        let room = self.limits.max_bytes - self.bytes;
        let path = &self.path;
        let zip = self.zip.as_mut().expect("the writer is open until finish");
        let (n, sha256) =
            copy_hashed(from, zip, room, cancel, |e| Error::io("reading a file", source, e).into(), |e| Error::io("writing the project", path, e).into())?;
        self.bytes += n;
        Ok(sha256)
    }

    pub fn add_bytes(&mut self, name: &str, mut bytes: &[u8]) -> Result<(), ArchiveError> {
        self.add(name, &mut bytes, Path::new(name), &|| false).map(|_| ())
    }

    /// Packs the file at `source` and returns the SHA-256 of the bytes that went in.
    pub fn add_file(&mut self, name: &str, source: &Path, cancel: &dyn Fn() -> bool) -> Result<String, ArchiveError> {
        let mut file = fs::File::open(source).map_err(|e| Error::io("reading a file", source, e))?;
        self.add(name, &mut file, source, cancel)
    }

    /// Completes the file and waits until it is on disk.
    pub fn finish(mut self) -> Result<(), ArchiveError> {
        let done = self.zip.take().expect("the writer is open until finish").finish();
        let synced = done.map_err(|e| self.failed(e)).and_then(|file| flush_to_disk(&file).map_err(|e| self.failed(e)));
        if synced.is_err() {
            let _ = fs::remove_file(&self.path);
        }
        synced
    }
}

impl Drop for ArchiveWriter {
    fn drop(&mut self) {
        if let Some(zip) = self.zip.take() {
            // Closes the file first: Windows does not remove an open one at once.
            drop(zip);
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// An opened project file whose names, kinds and sizes passed the checks. Its content is checked
/// when it is read.
pub struct ProjectArchive {
    zip: zip::ZipArchive<fs::File>,
    path: PathBuf,
    entries: BTreeMap<String, usize>,
    limits: OszLimits,
}

impl ProjectArchive {
    pub fn open(path: &Path, limits: OszLimits) -> Result<Self, ArchiveError> {
        let file = fs::File::open(path).map_err(|e| Error::io("opening the project", path, e))?;
        let mut zip = match zip::ZipArchive::new(file) {
            Ok(zip) => zip,
            Err(zip::result::ZipError::Io(e)) if e.kind() != io::ErrorKind::UnexpectedEof => return Err(Error::io("reading the project", path, e).into()),
            Err(e) => return Err(ArchiveRefusal::NotAnArchive(e.to_string()).into()),
        };
        if zip.len() > limits.max_entries {
            return Err(ArchiveRefusal::TooManyEntries.into());
        }
        let (mut entries, mut seen, mut total) = (BTreeMap::new(), HashSet::new(), 0u64);
        for i in 0..zip.len() {
            let entry = zip.by_index_raw(i).map_err(|e| ArchiveRefusal::NotAnArchive(e.to_string()))?;
            let name = decode_entry_name(&entry).map_err(ArchiveRefusal::UnsafeName)?;
            let link = entry.unix_mode().is_some_and(|m| m & 0o170000 == 0o120000);
            if link || entry.is_dir() || !safe_name(&name) || !seen.insert(name.to_lowercase()) {
                return Err(ArchiveRefusal::UnsafeName(name).into());
            }
            total = total.saturating_add(entry.size());
            if total > limits.max_bytes {
                return Err(ArchiveRefusal::TooLarge.into());
            }
            entries.insert(name, i);
        }
        Ok(Self { zip, path: path.to_path_buf(), entries, limits })
    }

    /// The entry names, in byte order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.entries.keys().map(String::as_str)
    }

    pub fn contains(&self, name: &str) -> bool {
        self.entries.contains_key(name)
    }

    /// Checks the names of folders that are to be made, empty, beside the files under `prefix`. They
    /// count against the limits as entries do.
    pub fn check_empty_folders(&self, prefix: &str, folders: &[String]) -> Result<(), ArchiveError> {
        let files = self.names().filter_map(|name| name.strip_prefix(prefix));
        Ok(empty_folders::check(files, folders, self.limits.max_entries.saturating_sub(self.entries.len()))?)
    }

    fn copy(&mut self, name: &str, to: &mut dyn Write, room: u64, target: &Path, cancel: &dyn Fn() -> bool) -> Result<String, ArchiveError> {
        let damaged = || ArchiveRefusal::Damaged(name.to_owned());
        let index = *self.entries.get(name).ok_or_else(damaged)?;
        let mut entry = self.zip.by_index(index).map_err(|_| damaged())?;
        let path = &self.path;
        let reading = |e: io::Error| match e.kind() {
            // The zip reader reports a wrong checksum and broken compressed data this way.
            io::ErrorKind::InvalidData | io::ErrorKind::InvalidInput | io::ErrorKind::UnexpectedEof | io::ErrorKind::Other => damaged().into(),
            _ => Error::io("reading the project", path, e).into(),
        };
        let size = entry.size();
        let (n, sha256) = copy_hashed(&mut entry, to, room, cancel, reading, |e| Error::io("unpacking a file", target, e).into())?;
        if n == size { Ok(sha256) } else { Err(damaged().into()) }
    }

    /// Uncompressed size for ruling out files of a different length before a byte comparison.
    pub fn entry_size(&mut self, name: &str) -> Option<u64> {
        let index = *self.entries.get(name)?;
        self.zip.by_index_raw(index).ok().map(|entry| entry.size())
    }

    /// One entry in memory, at most `max` bytes.
    pub fn read(&mut self, name: &str, max: u64) -> Result<Vec<u8>, ArchiveError> {
        self.read_cancellable(name, max, &|| false)
    }

    /// Check for cancellation between chunks of a compressed entry.
    pub fn read_cancellable(&mut self, name: &str, max: u64, cancel: &dyn Fn() -> bool) -> Result<Vec<u8>, ArchiveError> {
        let mut bytes = Vec::new();
        self.copy(name, &mut bytes, max, Path::new(name), cancel)?;
        Ok(bytes)
    }

    /// The SHA-256 of one entry's content.
    pub fn sha256(&mut self, name: &str, cancel: &dyn Fn() -> bool) -> Result<String, ArchiveError> {
        self.copy(name, &mut io::sink(), self.limits.max_bytes, Path::new(name), cancel)
    }

    /// Unpacks one entry to a new file, never over an existing one. A failure leaves no half file.
    pub fn unpack(&mut self, name: &str, target: &Path, cancel: &dyn Fn() -> bool) -> Result<(), ArchiveError> {
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| Error::io("making a folder", parent, e))?;
        }
        let mut out = fs::File::create_new(target).map_err(|e| Error::io("unpacking a file", target, e))?;
        let copied = self.copy(name, &mut out, self.limits.max_bytes, target, cancel);
        drop(out);
        copied.map(|_| ()).inspect_err(|_| {
            let _ = fs::remove_file(target);
        })
    }

    /// Reads every entry fully, so a file that was written badly is found before it is used.
    pub fn verify(&mut self, cancel: &dyn Fn() -> bool, progress: &mut dyn FnMut(usize, usize)) -> Result<(), ArchiveError> {
        let names: Vec<String> = self.entries.keys().cloned().collect();
        for (done, name) in names.iter().enumerate() {
            self.sha256(name, cancel)?;
            progress(done + 1, names.len());
        }
        Ok(())
    }
}

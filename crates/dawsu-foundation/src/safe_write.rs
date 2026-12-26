//! Safe file writes (foundation Responsibilities 1 to 3a).
//!
//! A write goes to a temporary file next to the target and then replaces it, so a failed
//! write leaves the target as it was. Writing over an existing file first checks that the
//! file has not changed since the caller read it, and keeps a backup.

use crate::Error;
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Where backups go and how many are kept for each file (the count is the caller's choice).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupPolicy {
    folder: PathBuf,
    keep: usize,
}

impl BackupPolicy {
    pub fn new(folder: impl Into<PathBuf>, keep: usize) -> BackupPolicy {
        BackupPolicy { folder: folder.into(), keep }
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn keep(&self) -> usize {
        self.keep
    }
}

/// A problem that did not stop the write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Warning {
    /// An old backup could not be deleted; the write still counts.
    PruneFailed { path: PathBuf, reason: String },
}

/// The expected outcomes of writing over a file (ADR 0034: outcomes, not errors).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriteOutcome {
    Saved {
        warnings: Vec<Warning>,
    },
    /// The file changed since the caller read it; nothing was written.
    ChangedOnDisk,
}

/// Waits until `file` is on the disk, so a power cut right after a save cannot lose it.
///
/// Tests and `cargo run` skip the wait: without a power cut it changes nothing, and the tests write
/// thousands of files. `.cargo/config.toml` sets the variable for what cargo starts in this repository. It
/// counts only in builds with debug assertions, so an installed dawsu! always waits.
pub fn flush_to_disk(file: &File) -> std::io::Result<()> {
    let skip = cfg!(debug_assertions) && std::env::var_os("DAWSU_SKIP_DISK_FLUSH").is_some();
    if skip { Ok(()) } else { file.sync_all() }
}

/// Writes a file that is new or that only dawsu! writes: temporary file first, then rename.
pub fn write_new(target: &Path, bytes: &[u8]) -> Result<(), Error> {
    write_new_within(target, bytes, &REPLACE_WAITS)
}

/// As [`write_new`], but fails at once while another program holds the file.
pub fn write_new_at_once(target: &Path, bytes: &[u8]) -> Result<(), Error> {
    write_new_within(target, bytes, &[])
}

fn write_new_within(target: &Path, bytes: &[u8], waits: &[Duration]) -> Result<(), Error> {
    refuse_read_only(target)?;
    let temp = write_temporary(target, bytes)?;
    let mut waits = waits.iter();
    loop {
        match fs::rename(&temp, target) {
            Ok(()) => return Ok(()),
            Err(e) if wait_if_held(&e, &mut waits) => continue,
            Err(e) => {
                let _ = fs::remove_file(&temp);
                return Err(Error::io("replacing the target", target, e));
            }
        }
    }
}

/// Renames `from` to `to`, waiting a moment and trying again while another program holds
/// either file, as replaces do. On Windows a rename replaces an existing `to`; callers that must
/// not replace check first.
pub fn rename_waiting(from: &Path, to: &Path) -> Result<(), Error> {
    let mut waits = REPLACE_WAITS.iter();
    loop {
        match fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(e) if wait_if_held(&e, &mut waits) => continue,
            Err(e) => return Err(Error::io("renaming", to, e)),
        }
    }
}

/// Removes `path`, waiting a moment and trying again while another program holds it, as replaces do.
/// A file that is not there counts as removed.
pub fn remove_waiting(path: &Path) -> Result<(), Error> {
    let mut waits = REPLACE_WAITS.iter();
    loop {
        match fs::remove_file(path) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Err(e) if wait_if_held(&e, &mut waits) => continue,
            Err(e) => return Err(Error::io("removing", path, e)),
        }
    }
}

/// Publishes a new file atomically without replacing an existing destination.
/// Falls back to `create_new` when the filesystem (e.g. FAT32/exFAT) does not support hard links.
pub fn create(target: &Path, bytes: &[u8]) -> Result<(), Error> {
    create_with(target, |file| file.write_all(bytes))
}

/// Copies a file to a new destination without buffering it in memory or replacing an existing file.
pub fn copy_new(source: &Path, target: &Path) -> Result<(), Error> {
    create_with(target, |file| std::io::copy(&mut File::open(source)?, file).map(|_| ()))
}

fn create_with(target: &Path, write: impl Fn(&mut File) -> std::io::Result<()>) -> Result<(), Error> {
    let temp = write_temporary_with(target, &write)?;
    let result = fs::hard_link(&temp, target);
    let _ = fs::remove_file(&temp);
    match result {
        Ok(()) => Ok(()),
        Err(e) if hard_link_unsupported(&e) && !target.exists() => match OpenOptions::new().write(true).create_new(true).open(target) {
            Ok(mut file) => write(&mut file).and_then(|()| flush_to_disk(&file)).map_err(|err| {
                drop(file);
                let _ = fs::remove_file(target);
                Error::io("creating the file", target, err)
            }),
            Err(err) => Err(Error::io("creating the file", target, err)),
        },
        Err(e) => Err(Error::io("creating the file", target, e)),
    }
}

fn hard_link_unsupported(e: &std::io::Error) -> bool {
    if e.kind() == ErrorKind::Unsupported {
        return true;
    }
    #[cfg(windows)]
    if matches!(e.raw_os_error(), Some(1 | 50)) {
        return true;
    }
    #[cfg(unix)]
    if e.kind() == ErrorKind::PermissionDenied {
        return true;
    }
    false
}

/// Writes `new_bytes` over `target`, which the caller read as `read_bytes`, in the order of
/// Responsibility 3a: check, backup, temporary file, check again, replace, prune.
pub fn replace(target: &Path, read_bytes: &[u8], new_bytes: &[u8], backups: &BackupPolicy) -> Result<WriteOutcome, Error> {
    // 1. The file must not have changed since the caller read it.
    if !unchanged(target, read_bytes)? {
        return Ok(WriteOutcome::ChangedOnDisk);
    }
    refuse_read_only(target)?;

    // 2. Keep the backup, never over an existing one. If this fails, nothing is written.
    let backup_dir = backup_folder_for(target, backups.folder());
    let name = file_name(target);
    let kept = keep_backup(&backup_dir, &name, read_bytes)?;
    // After a failed write the target still has its old bytes, so the copy would only push an older version out.
    let forget_backup = || {
        if matches!(unchanged(target, read_bytes), Ok(true)) {
            let _ = fs::remove_file(&kept);
        }
    };

    // 3. Write the new file next to the target.
    let temp = write_temporary(target, new_bytes).inspect_err(|_| forget_backup())?;

    let mut waits = REPLACE_WAITS.iter();
    loop {
        // 4. Check again just before replacing (invariant 4), and again before every retry.
        match unchanged(target, read_bytes) {
            Ok(true) => {}
            Ok(false) => {
                let _ = fs::remove_file(&temp);
                return Ok(WriteOutcome::ChangedOnDisk);
            }
            Err(e) => {
                let _ = fs::remove_file(&temp);
                return Err(e);
            }
        }

        // 5. Replace the target. Another program that briefly holds it open (a virus scanner,
        // the search indexer, a cloud-sync client) can make this fail; wait a little and retry.
        match fs::rename(&temp, target) {
            Ok(()) => break,
            Err(e) if wait_if_held(&e, &mut waits) => continue,
            Err(e) => {
                let _ = fs::remove_file(&temp);
                forget_backup();
                return Err(Error::io("replacing the target", target, e));
            }
        }
    }

    // 6. Delete old backups; a failure here is only a warning.
    let warnings = prune(&backup_dir, &name, backups.keep());
    Ok(WriteOutcome::Saved { warnings })
}

/// The newest backup of `target` that [`replace`] keeps under `root`. The file itself can be gone.
pub fn newest_backup(target: &Path, root: &Path) -> Option<PathBuf> {
    backups(target, root).pop()
}

/// All backups of `target` that [`replace`] keeps under `root`, the newest last.
pub fn backups(target: &Path, root: &Path) -> Vec<PathBuf> {
    existing_backups(&backup_folder_for(target, root), &file_name(target)).into_iter().map(|(_, path)| path).collect()
}

/// Keeps `bytes` as the newest backup of `target`, as [`replace`] keeps the version it replaces.
pub fn keep_version(target: &Path, bytes: &[u8], backups: &BackupPolicy) -> Result<(), Error> {
    let (dir, name) = (backup_folder_for(target, backups.folder()), file_name(target));
    keep_backup(&dir, &name, bytes)?;
    prune(&dir, &name, backups.keep());
    Ok(())
}

/// Puts the finished file `temp`, written beside `target`, in place: check, backup, check again,
/// replace, prune, as [`replace`] does, but without holding either file in memory. `is_current`
/// says whether `target` is still the file the caller means to replace (or is still absent).
/// `temp` is used up: it becomes the target, or it is removed and the target stays as it was.
pub fn publish(temp: &Path, target: &Path, is_current: &dyn Fn() -> std::io::Result<bool>, backups: &BackupPolicy) -> Result<WriteOutcome, Error> {
    let result = publish_checked(temp, target, is_current, backups);
    if !matches!(result, Ok(WriteOutcome::Saved { .. })) {
        let _ = fs::remove_file(temp);
    }
    result
}

fn publish_checked(temp: &Path, target: &Path, is_current: &dyn Fn() -> std::io::Result<bool>, backups: &BackupPolicy) -> Result<WriteOutcome, Error> {
    let current = || is_current().map_err(|e| Error::io("reading the target", target, e));
    if !current()? {
        return Ok(WriteOutcome::ChangedOnDisk);
    }
    refuse_read_only(target)?;
    let backup_dir = backup_folder_for(target, backups.folder());
    let name = file_name(target);
    let kept = match File::open(target) {
        Ok(mut old) => Some(keep_backup_with(&backup_dir, &name, |file| std::io::copy(&mut old, file).map(|_| ()))?),
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        Err(e) => return Err(Error::io("reading the target", target, e)),
    };
    let mut waits = REPLACE_WAITS.iter();
    loop {
        // Again just before replacing, and before every retry.
        if !current()? {
            return Ok(WriteOutcome::ChangedOnDisk);
        }
        match fs::rename(temp, target) {
            Ok(()) => break,
            Err(e) if wait_if_held(&e, &mut waits) => continue,
            Err(e) => {
                // The target is still there, so its copy would only push an older version out.
                if let Some(kept) = kept {
                    let _ = fs::remove_file(kept);
                }
                return Err(Error::io("replacing the target", target, e));
            }
        }
    }
    Ok(WriteOutcome::Saved { warnings: prune(&backup_dir, &name, backups.keep()) })
}

/// Windows itself does not replace a read-only file. Linux and macOS look only at the folder.
fn refuse_read_only(target: &Path) -> Result<(), Error> {
    if cfg!(not(windows)) && fs::metadata(target).is_ok_and(|file| file.permissions().readonly()) {
        return Err(Error::io("replacing the target", target, ErrorKind::PermissionDenied.into()));
    }
    Ok(())
}

/// How long `replace` and `write_new` wait before each retry of a replace that another program blocked:
/// about 3 s in total. Only Windows keeps other programs from replacing an open file.
#[cfg(windows)]
const REPLACE_WAITS: [Duration; 12] = [
    Duration::from_millis(10),
    Duration::from_millis(20),
    Duration::from_millis(40),
    Duration::from_millis(80),
    Duration::from_millis(150),
    Duration::from_millis(200),
    Duration::from_millis(250),
    Duration::from_millis(250),
    Duration::from_millis(500),
    Duration::from_millis(500),
    Duration::from_millis(500),
    Duration::from_millis(500),
];
#[cfg(not(windows))]
const REPLACE_WAITS: [Duration; 0] = [];

/// Windows refuses to replace a file another program has open without delete sharing:
/// "Access is denied" (error 5) or a sharing violation (error 32).
fn held_by_another_program(e: &std::io::Error) -> bool {
    cfg!(windows) && (e.kind() == ErrorKind::PermissionDenied || e.raw_os_error() == Some(32))
}

/// When another program holds the target and the wait budget is not used up, waits once and
/// returns true so the caller retries.
fn wait_if_held(e: &std::io::Error, waits: &mut std::slice::Iter<'_, Duration>) -> bool {
    if !held_by_another_program(e) {
        return false;
    }
    match waits.next() {
        Some(wait) => {
            std::thread::sleep(*wait);
            true
        }
        None => false,
    }
}

fn unchanged(target: &Path, read_bytes: &[u8]) -> Result<bool, Error> {
    match fs::read(target) {
        Ok(current) => Ok(current == read_bytes),
        Err(e) => Err(Error::io("reading the target", target, e)),
    }
}

fn file_name(target: &Path) -> String {
    target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Backups of files in different folders never share a count (Responsibility 3): each folder
/// of a file gets its own subfolder, named after a stable hash of the folder's path.
fn backup_folder_for(target: &Path, root: &Path) -> PathBuf {
    let parent = target.parent().unwrap_or(Path::new(""));
    let parent = fs::canonicalize(parent).unwrap_or_else(|_| parent.to_path_buf());
    root.join(format!("{:016x}", fnv1a(parent.to_string_lossy().as_bytes())))
}

/// FNV-1a, 64 bit: stable across Rust versions, unlike the standard library's hasher.
fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Backup files are named `<file name>.<number>.bak`, numbered upwards.
fn backup_number(entry_name: &str, name: &str) -> Option<u64> {
    let rest = entry_name.strip_prefix(name)?.strip_prefix('.')?;
    let digits = rest.strip_suffix(".bak")?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

fn existing_backups(dir: &Path, name: &str) -> Vec<(u64, PathBuf)> {
    let mut found = Vec::new();
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            if let Some(n) = backup_number(&entry.file_name().to_string_lossy(), name) {
                found.push((n, entry.path()));
            }
        }
    }
    found.sort();
    found
}

fn keep_backup(dir: &Path, name: &str, bytes: &[u8]) -> Result<PathBuf, Error> {
    keep_backup_with(dir, name, |file| file.write_all(bytes))
}

/// Keeps a new backup and returns where it is.
fn keep_backup_with(dir: &Path, name: &str, write: impl FnOnce(&mut File) -> std::io::Result<()>) -> Result<PathBuf, Error> {
    fs::create_dir_all(dir).map_err(|e| Error::io("creating the backup folder", dir, e))?;
    let mut next = existing_backups(dir, name).last().map_or(1, |(n, _)| n + 1);
    loop {
        let path = dir.join(format!("{name}.{next}.bak"));
        // create_new: a new backup never replaces an existing one (invariant 5).
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                let written = write(&mut file).and_then(|()| flush_to_disk(&file));
                drop(file);
                return match written {
                    Ok(()) => Ok(path),
                    Err(e) => {
                        let _ = fs::remove_file(&path);
                        Err(Error::io("writing the backup", &path, e))
                    }
                };
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => next += 1,
            Err(e) => return Err(Error::io("creating the backup", &path, e)),
        }
    }
}

fn prune(dir: &Path, name: &str, keep: usize) -> Vec<Warning> {
    let backups = existing_backups(dir, name);
    let surplus = backups.len().saturating_sub(keep);
    let mut warnings = Vec::new();
    for (_, path) in backups.into_iter().take(surplus) {
        // Only files matching the backup pattern are ever deleted (invariant 6).
        if let Err(e) = fs::remove_file(&path) {
            warnings.push(Warning::PruneFailed { path, reason: e.to_string() });
        }
    }
    warnings
}

fn write_temporary(target: &Path, bytes: &[u8]) -> Result<PathBuf, Error> {
    write_temporary_with(target, |file| file.write_all(bytes))
}

fn write_temporary_with(target: &Path, write: impl Fn(&mut File) -> std::io::Result<()>) -> Result<PathBuf, Error> {
    let dir = target.parent().unwrap_or(Path::new("."));
    let name = file_name(target);
    let pid = std::process::id();
    for attempt in 0u32.. {
        let temp = dir.join(format!(".{name}.{pid}.{attempt}.tmp"));
        match OpenOptions::new().write(true).create_new(true).open(&temp) {
            Ok(mut file) => {
                let result = write(&mut file).and_then(|()| flush_to_disk(&file));
                drop(file);
                return match result {
                    Ok(()) => Ok(temp),
                    Err(e) => {
                        let _ = fs::remove_file(&temp);
                        Err(Error::io("writing the temporary file", &temp, e))
                    }
                };
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(Error::io("creating the temporary file", &temp, e)),
        }
    }
    unreachable!("the attempt counter is unbounded")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_names_match_only_their_own_pattern() {
        assert_eq!(backup_number("Normal.osu.3.bak", "Normal.osu"), Some(3));
        assert_eq!(backup_number("Normal.osu.bak", "Normal.osu"), None);
        assert_eq!(backup_number("Normal.osu.3x.bak", "Normal.osu"), None);
        assert_eq!(backup_number("Other.osu.3.bak", "Normal.osu"), None);
        assert_eq!(backup_number("notes.txt", "Normal.osu"), None);
    }

    #[test]
    fn fnv1a_is_stable() {
        assert_eq!(fnv1a(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
    }
}

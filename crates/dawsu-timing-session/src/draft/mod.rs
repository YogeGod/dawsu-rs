//! A lease survives until the last writer has returned. A disk change is never
//! resolved by accepting whichever sheet happened to finish saving last.
use crate::{ClickSetup, DEFAULT_SHIFT_MS, Line, MeterTrack, Sheet};
use dawsu_foundation::safe_write::{self, BackupPolicy, WriteOutcome};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Entry {
    pub sheet: Sheet,
    #[serde(default, skip_serializing_if = "MeterTrack::is_empty")]
    pub track: MeterTrack,
    #[serde(default, skip_serializing_if = "ClickSetup::is_default")]
    pub click_setup: ClickSetup,
    pub baseline: Vec<Line>,
    pub shift_ms: f64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Book {
    version: u32,
    audio_hash: String,
    entries: BTreeMap<String, Entry>,
}

pub(super) struct Store {
    lease: Arc<File>,
    path: PathBuf,
    bytes: Option<Vec<u8>>,
    book: Book,
}

fn error(e: impl std::fmt::Display) -> String {
    format!("Cannot access timing work: {e}")
}
fn lock(path: &Path) -> Result<File, String> {
    let f = File::options().create(true).truncate(false).read(true).write(true).open(path).map_err(error)?;
    f.try_lock().map_err(|e| match e {
        std::fs::TryLockError::WouldBlock => "This song is already open in another timing window.".to_owned(),
        std::fs::TryLockError::Error(e) => error(e),
    })?;
    Ok(f)
}

pub(super) struct WindowLease {
    _file: File,
    #[cfg(unix)]
    path: PathBuf,
}

#[cfg(unix)]
impl Drop for WindowLease {
    fn drop(&mut self) {
        use std::os::unix::fs::MetadataExt;
        // Only unlink our own inode, before releasing the handle.
        if let (Ok(own), Ok(now)) = (self._file.metadata(), fs::symlink_metadata(&self.path))
            && (own.dev(), own.ino()) == (now.dev(), now.ino())
        {
            let _ = fs::remove_file(&self.path);
        }
    }
}

pub(super) fn window(root: &Path) -> Result<WindowLease, String> {
    let dir = root.join("timing");
    fs::create_dir_all(&dir).map_err(error)?;
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let mut options = File::options();
    options.create_new(true).read(true).write(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_FLAG_DELETE_ON_CLOSE follows this handle, even if the name changes.
        options.custom_flags(0x0400_0000);
    }
    loop {
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = dir.join(format!("window-{}-{id}.lock", std::process::id()));
        let file = match options.open(&path) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            result => result.map_err(error)?,
        };
        let lease = WindowLease {
            _file: file,
            #[cfg(unix)]
            path,
        };
        lease._file.try_lock().map_err(error)?;
        return Ok(lease);
    }
}

pub(super) fn valid_shift(ms: f64) -> bool {
    ms.abs() <= 60_000.
}

pub(super) fn preference(root: &Path) -> Result<f64, String> {
    match fs::read_to_string(root.join("timing/shift")) {
        Ok(t) => t.parse::<f64>().ok().filter(|&v| valid_shift(v)).ok_or_else(|| "The saved osu! shift is unreadable.".into()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(DEFAULT_SHIFT_MS),
        Err(e) => Err(error(e)),
    }
}

pub(super) fn save_preference(root: &Path, ms: f64) -> Result<(), String> {
    let path = root.join("timing/shift");
    safe_write::write_new(&path, ms.to_string().as_bytes()).map_err(error)
}

fn hash_name(name: &str) -> bool {
    name.len() == 64 && name.bytes().all(|c| c.is_ascii_hexdigit())
}
const LIMIT: u64 = 64 * 1024 * 1024;

impl Store {
    pub fn open(root: &Path, hash: &str) -> Result<Self, String> {
        if !hash_name(hash) {
            return Err("Invalid song fingerprint.".into());
        }
        let dir = root.join("timing");
        fs::create_dir_all(&dir).map_err(error)?;
        let lease = Arc::new(lock(&dir.join(format!("{hash}.lock")))?);
        let path = dir.join(format!("{hash}.json"));
        let archived = dir.join("older").join(format!("{hash}.json"));
        if archived.try_exists().map_err(error)? {
            if path.try_exists().map_err(error)? {
                return Err("Two copies of this draft exist. Both were kept.".into());
            }
            fs::rename(archived, &path).map_err(error)?;
        }
        let (bytes, book) = match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == ErrorKind::NotFound => (None, Book { version: 1, audio_hash: hash.into(), entries: BTreeMap::new() }),
            Err(e) => return Err(error(e)),
            Ok(m) => {
                if !m.is_file() || m.len() > LIMIT {
                    return Err("This draft cannot be read safely. It was left untouched.".into());
                }
                let bytes = fs::read(&path).map_err(error)?;
                let book: Book = serde_json::from_slice(&bytes).map_err(error)?;
                if book.version != 1 || book.audio_hash != hash {
                    return Err("This draft belongs to another song or version. It was left untouched.".into());
                }
                for entry in book.entries.values() {
                    entry.sheet.validate()?;
                    entry.track.validate()?;
                    entry.click_setup.validate()?;
                    if !valid_shift(entry.shift_ms) {
                        return Err("The draft has an invalid shift.".into());
                    }
                }
                (Some(bytes), book)
            }
        };
        Ok(Self { lease, path, bytes, book })
    }

    pub fn get(&self, key: &str) -> Option<&Entry> {
        self.book.entries.get(key)
    }

    pub fn save(&self, key: String, entry: Entry) -> Result<Self, String> {
        entry.sheet.validate()?;
        entry.track.validate()?;
        entry.click_setup.validate()?;
        if !valid_shift(entry.shift_ms) {
            return Err("Invalid shift.".into());
        }
        let mut entries = self.book.entries.clone();
        entries.insert(key, entry);
        let book = Book { version: 1, audio_hash: self.book.audio_hash.clone(), entries };
        let bytes = serde_json::to_vec(&book).map_err(error)?;
        if bytes.len() as u64 > LIMIT {
            return Err("The draft is too large to reopen safely. Keep this window open.".into());
        }
        if let Some(old) = &self.bytes {
            let policy = BackupPolicy::new(self.path.with_file_name("backups"), 3);
            if safe_write::replace(&self.path, old, &bytes, &policy).map_err(error)? == WriteOutcome::ChangedOnDisk {
                return Err("The draft changed outside this window. Your edits are still open. No draft was replaced.".into());
            }
        } else {
            safe_write::create(&self.path, &bytes).map_err(error)?;
            if let Some(dir) = self.path.parent() {
                archive_old(dir)
            }
        }
        Ok(Self { lease: self.lease.clone(), path: self.path.clone(), bytes: Some(bytes), book })
    }
}

// Keep the newest hundred at the top level. Older work stays recoverable.
// Only idle, unchanged regular files in our own namespace can be moved.
fn archive_old(dir: &Path) {
    let Ok(files) = fs::read_dir(dir) else { return };
    let mut files: Vec<_> = files
        .flatten()
        .filter_map(|f| {
            let path = f.path();
            if path.extension()? != "json" || !hash_name(path.file_stem()?.to_str()?) || !f.file_type().ok()?.is_file() {
                return None;
            }
            Some((fs::metadata(&path).ok()?.modified().ok()?, path))
        })
        .collect();
    files.sort_unstable_by(|a, b| b.cmp(a));
    let older = dir.join("older");
    for (time, path) in files.into_iter().skip(100) {
        let Ok(_lease) = lock(&path.with_extension("lock")) else { continue };
        if fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && m.modified().ok() == Some(time))
            && fs::create_dir_all(&older).is_ok()
            && let Some(name) = path.file_name()
            && matches!(older.join(name).try_exists(), Ok(false))
        {
            let _ = fs::rename(&path, older.join(name));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn variants_lock_and_external_change() {
        let root = crate::session::tests::folder();
        let hash = "a".repeat(64);
        let book = Store::open(&root, &hash).unwrap();
        assert!(Store::open(&root, &hash).is_err());
        let a = Entry {
            click_setup: Default::default(),
            track: Default::default(),
            sheet: Sheet::new(vec![Line::new(500.125, 60000. / 137., 4)]),
            baseline: vec![],
            shift_ms: 22.,
        };
        let b = Entry { shift_ms: 15., ..a.clone() };
        let first = book.save("song".into(), a.clone()).unwrap();
        let second = first.save("folder".into(), b.clone()).unwrap();
        drop((book, first, second));
        let current = Store::open(&root, &hash).unwrap();
        assert_eq!(current.get("song"), Some(&a));
        assert_eq!(current.get("folder"), Some(&b));
        safe_write::write_new(&current.path, b"newer draft").unwrap();
        assert!(current.save("song".into(), b).is_err());
        assert_eq!(fs::read(&current.path).unwrap(), b"newer draft");
        drop(current);
        assert!(Store::open(&root, &hash).is_err());
    }
}

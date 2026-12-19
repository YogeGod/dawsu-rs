//! Pruning and retention for `pending-samples` and `removed-samples`.

use dawsu_foundation::safe_write;
use std::path::{Path, PathBuf};

/// Every file under `folder`, any depth.
fn files_under(folder: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut todo = vec![folder.to_path_buf()];
    while let Some(folder) = todo.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else { continue };
        for entry in entries.filter_map(Result::ok) {
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => todo.push(entry.path()),
                Ok(kind) if kind.is_file() => out.push(entry.path()),
                _ => {}
            }
        }
    }
    out
}

fn age(path: &Path) -> Option<std::time::Duration> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()?.elapsed().ok()
}

/// Gives a file today's date.
pub(crate) fn touch(path: &Path) {
    if let Ok(file) = std::fs::File::options().write(true).open(path) {
        let _ = file.set_modified(std::time::SystemTime::now());
    }
}

/// Holds `removed-samples`' lock: keeping a file there and the size cap never overlap.
pub(crate) fn removed_samples_lock(data_root: &Path) -> Result<std::fs::File, String> {
    let folder = data_root.join("removed-samples");
    std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let path = data_root.join("removed-samples.lock");
    let lock =
        std::fs::OpenOptions::new().create(true).truncate(false).read(true).write(true).open(&path).map_err(|e| format!("Opening {}: {e}", path.display()))?;
    lock.lock().map_err(|e| format!("Locking {}: {e}", path.display()))?;
    Ok(lock)
}

/// Keeps `bytes` in `removed-samples` under their checksum, dated today, and returns where. A
/// copy already there with the same bytes is reused and dated today, so the 30 days count from
/// this removal. One with other bytes is damaged: it is renamed `.damaged-<stamp>`, never
/// overwritten. The caller holds `removed_samples_lock`.
pub(crate) fn keep_removed(data_root: &Path, name: &str, sha256: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let extension = Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or("wav").to_ascii_lowercase();
    let target = data_root.join("removed-samples").join(format!("{sha256}.{extension}"));
    match std::fs::read(&target) {
        Ok(kept) if kept == bytes => {
            touch(&target);
            return Ok(target);
        }
        Ok(_) => {
            let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
            let damaged = target.with_extension(format!("{extension}.damaged-{stamp}"));
            if damaged.exists() {
                return Err(format!("{} is damaged and could not be kept aside.", target.display()));
            }
            safe_write::rename_waiting(&target, &damaged).map_err(|e| e.to_string())?;
        }
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(format!("{}: {error}", target.display())),
        Err(_) => {}
    }
    match safe_write::create(&target, bytes) {
        Ok(()) => Ok(target),
        Err(_) if std::fs::read(&target).is_ok_and(|kept| kept == bytes) => Ok(target),
        Err(error) => Err(error.to_string()),
    }
}

/// Moves the kept copies in `pending-samples` that no project, recovery copy (archived ones
/// included), ledger, claim or sound set record names, and that are older than `min_age`, to
/// `removed-samples`: a younger one may belong to a window still making its claim. A copy is
/// removed from `pending-samples` only once `removed-samples` holds the same bytes. A record
/// names a copy by its checksum anywhere in its text. Without a project folder nothing moves.
/// Returns how many moved.
pub(crate) fn prune_kept_copies(data_root: &Path, project_root: Option<&Path>, min_age: std::time::Duration) -> usize {
    let Some(project_root) = project_root else { return 0 };
    let Ok(_lock) = removed_samples_lock(data_root) else { return 0 };
    let copies: Vec<PathBuf> = files_under(&data_root.join("pending-samples")).into_iter().filter(|path| age(path).is_some_and(|age| age >= min_age)).collect();
    if copies.is_empty() {
        return 0;
    }
    let mut named = String::new();
    for folder in [
        project_root.to_path_buf(),
        data_root.join("recovery"),
        data_root.join("created-samples"),
        data_root.join("pending-names"),
        data_root.join("sound-set-snapshots"),
        data_root.join("kept-samples"),
    ] {
        for record in files_under(&folder) {
            // A record that can't be read could name anything: nothing moves.
            let Ok(bytes) = std::fs::read(&record) else { return 0 };
            named.push_str(&String::from_utf8_lossy(&bytes).to_ascii_lowercase());
            named.push('\n');
        }
    }
    let mut moved = 0;
    for copy in copies {
        let Some(sha256) = copy.file_stem().map(|stem| stem.to_string_lossy().to_ascii_lowercase()) else { continue };
        if sha256.len() != 64 || named.contains(&sha256) {
            continue;
        }
        let Ok(bytes) = std::fs::read(&copy) else { continue };
        let name = copy.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let Ok(target) = keep_removed(data_root, &name, &sha256, &bytes) else { continue };
        if std::fs::read(&target).is_ok_and(|kept| kept == bytes) && std::fs::remove_file(&copy).is_ok() {
            moved += 1;
        }
    }
    moved
}

/// Keeps `removed-samples` within `max_age` and `max_bytes`, removing the oldest files first,
/// under its lock. The only place dawsu! deletes a sample outright. Returns how many went.
pub(crate) fn cap_removed_samples(data_root: &Path, max_age: std::time::Duration, max_bytes: u64) -> usize {
    let Ok(_lock) = removed_samples_lock(data_root) else { return 0 };
    let mut files: Vec<(std::time::Duration, u64, PathBuf)> = files_under(&data_root.join("removed-samples"))
        .into_iter()
        .filter_map(|path| {
            let size = std::fs::metadata(&path).ok()?.len();
            Some((age(&path).unwrap_or_default(), size, path))
        })
        .collect();
    // Oldest first.
    files.sort_by_key(|file| std::cmp::Reverse(file.0));
    let mut total: u64 = files.iter().map(|(_, size, _)| size).sum();
    let mut removed = 0;
    for (age, size, path) in files {
        if (age > max_age || total > max_bytes) && std::fs::remove_file(&path).is_ok() {
            total -= size;
            removed += 1;
        }
    }
    removed
}

/// How long and how much `removed-samples` keeps.
pub(crate) const REMOVED_SAMPLES_DAYS: u64 = 30;
pub(crate) const REMOVED_SAMPLES_BYTES: u64 = 1024 * 1024 * 1024;
/// A kept copy younger than this is never pruned.
pub(crate) const PRUNE_MIN_AGE: std::time::Duration = std::time::Duration::from_secs(3600);

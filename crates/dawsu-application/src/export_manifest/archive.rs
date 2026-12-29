//! Moves one file out of the mapset for Export's clean-up. It is set aside first, so no program
//! writes it under its name while it leaves, and its bytes are checked again. A file that cannot be
//! archived goes back under its name.

use super::Move;
use crate::sweep::{moving_name, put_back};
use dawsu_foundation::{digest::sha256_hex, safe_write};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// Why a file stays in the mapset.
pub(super) enum Stays {
    /// This one stays; the others can still go.
    One(String),
    /// No other file is tried.
    Rest(String),
}

/// Archives the file of `step` in `removed_dir`, with a copy in `backup_dir` first when it asks for one.
pub(super) fn archive(step: &Move, backup_dir: &Path, removed_dir: &Path) -> Result<(), Stays> {
    let path = step.path.as_path();
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let temp = moving_name(path).ok_or_else(|| Stays::One("Missing filename for stale sample removal.".into()))?;
    // Never over a file that a stopped clean-up left aside.
    if !fs::symlink_metadata(&temp).is_err_and(|e| e.kind() == ErrorKind::NotFound) {
        return Err(Stays::One(format!("{name} stays in the mapset: {} is in the way.", temp.display())));
    }
    safe_write::rename_waiting(path, &temp).map_err(|e| Stays::Rest(format!("Could not archive {name}: {e}")))?;
    let back = |error: String| match fs::symlink_metadata(&temp) {
        Ok(_) if !put_back(&temp, path) => format!("{error} It is kept as {}.", temp.display()),
        _ => error,
    };
    if !has_bytes(&temp, &step.sha256) {
        return Err(Stays::One(back(format!("{name} changed before it was archived, so it stays in the mapset."))));
    }
    if step.backup {
        // No backup, no move.
        backup_sample_file(&temp, path, backup_dir).map_err(|e| Stays::One(back(e)))?;
    }
    move_to_removed(&temp, path, removed_dir, &step.sha256).map_err(|e| Stays::Rest(back(e)))
}

fn has_bytes(path: &Path, sha256: &str) -> bool {
    fs::read(path).is_ok_and(|bytes| sha256_hex(&bytes) == sha256)
}

/// A path in `dir` for `src`'s file name that no file holds yet: `name.wav`, then
/// `name-2.wav`, `name-3.wav`, … so an earlier copy is never overwritten.
fn free_path(dir: &Path, src: &Path) -> Result<PathBuf, String> {
    let name = src.file_name().ok_or("Missing filename for stale sample removal.")?;
    let first = dir.join(name);
    if !first.exists() {
        return Ok(first);
    }
    let stem = src.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = src.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (2..10_000)
        .map(|n| dir.join(format!("{stem}-{n}{ext}")))
        .find(|path| !path.exists())
        .ok_or_else(|| format!("No free name for {} in {}.", name.to_string_lossy(), dir.display()))
}

/// Copies the mapper's file, set aside as `temp`, into this mapset's takeover backup folder, next
/// to any earlier backup, never over one. An error means the file must stay in the mapset.
fn backup_sample_file(temp: &Path, path: &Path, dest_dir: &Path) -> Result<(), String> {
    let fail = |e: &dyn std::fmt::Display| format!("Could not back up {} before archiving it: {e}", path.display());
    fs::create_dir_all(dest_dir).map_err(|e| fail(&e))?;
    let dest = free_path(dest_dir, path)?;
    safe_write::copy_new(temp, &dest).map_err(|e| fail(&e))
}

/// Moves `temp`, the file of `path`, into `removed_dir` under a free name (`free_path`) and dates it
/// today, so the removed-samples 30-day cap counts from this archive, not from when the file was
/// made. After an error the file is `temp` again, or the error says where it is.
fn move_to_removed(temp: &Path, path: &Path, removed_dir: &Path, sha256: &str) -> Result<(), String> {
    fs::create_dir_all(removed_dir).map_err(|e| format!("Could not create removed-samples folder: {e}"))?;
    let dest = free_path(removed_dir, path)?;
    if let Err(err) = safe_write::rename_waiting(temp, &dest) {
        // Cross-device move (e.g. mapset on D: -> %LOCALAPPDATA% on C:): write atomically, then remove source.
        let bytes = fs::read(temp).map_err(|e| format!("Could not move stale sample ({err}) or read it for copy: {e}"))?;
        safe_write::create(&dest, &bytes).map_err(|e| format!("Could not archive stale sample: {e}"))?;
        let removed = if has_bytes(&dest, sha256) && has_bytes(temp, sha256) {
            fs::remove_file(temp).map_err(|e| format!("Could not remove stale sample: {e}"))
        } else {
            Err(changed(path))
        };
        return removed.inspect_err(|_| {
            // The mapset keeps the file, so this copy of it goes.
            let _ = fs::remove_file(&dest);
        });
    }
    let archived = if has_bytes(&dest, sha256) { date_today(&dest) } else { Err(changed(path)) };
    // A changed file is the mapper's, and an undated one would go at the next 30-day cap.
    archived.map_err(|error| if put_back(&dest, temp) { error } else { format!("{error} It stays in {}.", dest.display()) })
}

fn changed(path: &Path) -> String {
    format!("{} changed while it was archived, so it stays in the mapset.", path.file_name().unwrap_or_default().to_string_lossy())
}

/// Gives an archived file today's date; a read-only file is made writable first.
fn date_today(path: &Path) -> Result<(), String> {
    let fail = |e: &dyn std::fmt::Display| format!("Could not date the archived {} today: {e}", path.display());
    let mut permissions = fs::metadata(path).map_err(|e| fail(&e))?.permissions();
    if permissions.readonly() {
        owner_writable(&mut permissions);
        fs::set_permissions(path, permissions).map_err(|e| fail(&e))?;
    }
    fs::File::options().write(true).open(path).and_then(|file| file.set_modified(std::time::SystemTime::now())).map_err(|e| fail(&e))
}

#[cfg(unix)]
fn owner_writable(permissions: &mut fs::Permissions) {
    use std::os::unix::fs::PermissionsExt;
    permissions.set_mode(permissions.mode() | 0o200);
}

// Windows: clears the read-only attribute of dawsu!'s own archived copy, nothing more.
#[cfg(not(unix))]
#[allow(clippy::permissions_set_readonly_false)]
fn owner_writable(permissions: &mut fs::Permissions) {
    permissions.set_readonly(false);
}

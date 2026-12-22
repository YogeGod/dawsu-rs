//! Publish a rendered batch only against the files reviewed before rendering.
use super::{PackRequest, target_file_name};
const MAX_ORIGINALS: usize = 96 * 1024 * 1024;

fn optional(path: &Path) -> Result<Option<Vec<u8>>, String> {
    if std::fs::symlink_metadata(path).is_ok_and(|m| m.len() > MAX_ORIGINALS as u64) {
        return Err(format!("{} is too large to back up for a pack. Pick an empty folder.", path.display()));
    }
    crate::original_snapshot::recovery_set::optional(path)
}
use dawsu_foundation::safe_write::{self, BackupPolicy, WriteOutcome};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

struct Destination {
    path: PathBuf,
    original: Option<Vec<u8>>,
}

/// Frozen output plan and original WAVs. Consumed when the user confirms export.
pub struct PackReview {
    pub(super) request: PackRequest,
    pub(super) batch: Batch,
    existing: Vec<String>,
}

impl PackReview {
    /// Run on a worker. Makes a new folder named after the pack in `library` and checks it. The
    /// folder goes away again when nothing is written to it.
    pub fn check_in_library(mut request: PackRequest, library: &Path, document: Option<&Path>) -> Result<Self, String> {
        let library = super::external_pack_folder(document, library)?;
        let folder = NewFolder::make(&library, &request.preset_name)?;
        request.folder.clone_from(&folder.0);
        let mut review = Self::check(request, document)?;
        review.batch.made = Some(folder);
        Ok(review)
    }

    /// Run on a worker. The selected folder must already exist outside the open mapset.
    pub fn check(mut request: PackRequest, document: Option<&Path>) -> Result<Self, String> {
        let picked = request.folder.clone();
        request.folder = super::external_pack_folder(document, &picked)?;
        request.replace = true;
        let mut batch = Batch::review(&request)?;
        batch.picked = Some(picked);
        let existing: Vec<_> =
            request.files.iter().zip(&batch.files).filter(|(_, file)| file.original.is_some()).map(|(plan, _)| plan.file_name.clone()).collect();
        request.replace = !existing.is_empty();
        Ok(Self { request, batch, existing })
    }

    pub fn existing(&self) -> &[String] {
        &self.existing
    }

    pub fn request(&self) -> &PackRequest {
        &self.request
    }
}

/// A folder made for one pack. It is removed again if it is still empty in the end.
struct NewFolder(PathBuf);

impl NewFolder {
    /// `Kit`, `Kit (2)`, …: never a folder that is already there.
    fn make(library: &Path, pack: &str) -> Result<Self, String> {
        let name = crate::app_save_io::osz_export::sanitize_stem(pack).unwrap_or_else(|| "Hitsound pack".into());
        for n in 1..=999 {
            let folder = library.join(if n == 1 { name.clone() } else { format!("{name} ({n})") });
            match std::fs::create_dir(&folder) {
                Ok(()) => return Ok(Self(folder)),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(format!("Could not make the folder {}: {error}", dawsu_foundation::display_path(&folder))),
            }
        }
        Err(format!("There are too many packs named {name}. Type another preset name."))
    }
}

impl Drop for NewFolder {
    fn drop(&mut self) {
        // Refuses a folder with anything in it.
        let _ = std::fs::remove_dir(&self.0);
    }
}

pub(super) struct Batch {
    /// Dropped with the batch, after the pack is written or given up.
    made: Option<NewFolder>,
    picked: Option<PathBuf>,
    folder: PathBuf,
    files: Vec<Destination>,
}

impl Batch {
    pub(super) fn review(req: &PackRequest) -> Result<Self, String> {
        let mut names = BTreeSet::new();
        let mut files = Vec::new();
        let mut remaining = MAX_ORIGINALS;
        for file in &req.files {
            let name = &file.file_name;
            if dawsu_hitsounding::rules::read_sample_file_name(name).as_ref().and_then(target_file_name).as_ref() != Some(name)
                || !names.insert(name.to_ascii_lowercase())
            {
                return Err(format!("Invalid or duplicate pack filename: {name}"));
            }
            let path = req.folder.join(name);
            let original = optional(&path)?;
            if original.is_some() && !req.replace {
                return Err(format!("{name} already exists. Review the destination before replacing files."));
            }
            remaining = remaining.checked_sub(original.as_ref().map_or(0, Vec::len)).ok_or("Existing pack audio exceeds 96 MiB. Pick an empty folder.")?;
            files.push(Destination { path, original });
        }
        Ok(Self { folder: req.folder.clone(), files, picked: None, made: None })
    }

    pub(super) fn verify_folder(&self, document: Option<&Path>) -> Result<(), String> {
        if let Some(picked) = &self.picked
            && super::external_pack_folder(document, picked)? != self.folder
        {
            return Err("The pack folder changed. Review the destination again.".into());
        }
        Ok(())
    }

    pub(super) fn verify_files(&self) -> Result<(), String> {
        for file in &self.files {
            if optional(&file.path)? != file.original {
                return Err(format!("{} changed since review. Check the destination again.", file.path.display()));
            }
        }
        Ok(())
    }

    pub(super) fn publish<T>(
        &self,
        data_root: &Path,
        wavs: &[Vec<u8>],
        mut check: impl FnMut(usize) -> Result<(), String>,
        save_preset: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
        if wavs.len() != self.files.len() {
            return Err("The rendered pack is incomplete.".into());
        }
        check(0)?;
        if self.picked.is_some() {
            self.verify_folder(None)?;
        } else {
            std::fs::create_dir_all(&self.folder).map_err(|e| format!("Could not make the folder: {e}"))?;
        }
        let backup = BackupPolicy::new(data_root.join("pack-backups"), 10);
        let mut written = Vec::new();
        let result = (|| {
            self.verify_files()?;
            for (i, (file, wav)) in self.files.iter().zip(wavs).enumerate() {
                check(i + 1)?;
                if file.original.as_ref() == Some(wav) {
                    continue;
                }
                if let Some(old) = &file.original {
                    replace(&file.path, old, wav, &backup)?;
                } else {
                    safe_write::create(&file.path, wav).map_err(|e| format!("Writing {}: {e}", file.path.display()))?;
                }
                written.push((file, wav));
            }
            for (file, wav) in self.files.iter().zip(wavs) {
                if optional(&file.path)?.as_ref() != Some(wav) {
                    return Err(format!("{} changed during publication.", file.path.display()));
                }
            }
            check(self.files.len() + 1)?;
            save_preset()
        })();
        result.map_err(|error| {
            let mut failed = Vec::new();
            for (file, wav) in written.into_iter().rev() {
                let restored = match &file.original {
                    Some(old) => replace(&file.path, wav, old, &backup),
                    None => match optional(&file.path) {
                        Ok(None) => Ok(()),
                        Ok(Some(bytes)) if &bytes == wav => std::fs::remove_file(&file.path).map_err(|e| e.to_string()),
                        _ => Err("file changed or could not be verified".into()),
                    },
                };
                if let Err(reason) = restored {
                    failed.push(format!("{} ({reason})", file.path.display()));
                }
            }
            if failed.is_empty() {
                format!("{error} Preset not saved. No pack changes remain.")
            } else {
                let mut report = format!("{error} Preset not saved. Could not restore: {}", failed.join(", "));
                for (file, wav) in self.files.iter().zip(wavs) {
                    let state = match optional(&file.path) {
                        Ok(None) => "Missing",
                        Ok(Some(bytes)) if &bytes == wav => "Completed",
                        Ok(Some(bytes)) if file.original.as_ref() == Some(&bytes) => "Original restored",
                        _ => "Conflicting",
                    };
                    report.push_str(&format!("\n{state}: {}", file.path.display()));
                }
                report
            }
        })
    }
}

fn replace(path: &Path, before: &[u8], after: &[u8], backup: &BackupPolicy) -> Result<(), String> {
    match safe_write::replace(path, before, after, backup) {
        Ok(WriteOutcome::Saved { .. }) => Ok(()),
        Ok(WriteOutcome::ChangedOnDisk) => Err(format!("{} changed on disk.", path.display())),
        Err(e) => Err(format!("Writing {}: {e}", path.display())),
    }
}

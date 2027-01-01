use super::ExportPreview;
use crate::{Application, pending, played};
use dawsu_export::{HitsoundOnlyExportResult, write_hitsound_only_directory};
use dawsu_foundation::digest::sha256_hex;
use dawsu_osu_format::OsuFile;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

/// The written files and what to say about them, or the check to try again with.
pub(super) type WriteResult = Result<(HitsoundOnlyExportResult, Vec<String>), (Box<ExportPreview>, String)>;

impl Application {
    /// Where a Hitsound-only Export of the open project goes when the mapper chose no folder. Every
    /// working folder is called `map`, so it has the project's name, and a mark for the place of the
    /// file, because two projects can have the same name.
    pub fn project_hitsound_only_folder(&self) -> Option<PathBuf> {
        let file = self.project_file()?;
        let mark = sha256_hex(file.to_string_lossy().as_bytes());
        let name = format!("{} ({mark:.8})-hitsound-only", file.file_stem()?.to_string_lossy());
        Some(self.shell.data_root.join("exports").join(name))
    }

    pub(super) fn start_hitsound_only_write(&mut self, preview: ExportPreview, notes: Vec<String>) -> u64 {
        let cancel = Arc::new(AtomicBool::new(false));
        self.jobs.cancel = Arc::clone(&cancel);
        let chosen = preview.options.hitsound_only_dir.clone().or_else(|| self.project_hitsound_only_folder());
        let data_root = self.shell.data_root.clone();
        let (send, receive) = mpsc::channel();
        self.save_export.export.hitsound_write = Some(receive);
        self.jobs.busy = true;
        self.shell.status = "Writing Hitsound-only export…".into();
        let id = self.save_export.export.begin_write();
        self.bump_view_revision();

        std::thread::spawn(move || {
            let result =
                write(&preview, chosen, &data_root, &|| cancel.load(Ordering::Relaxed)).map(|files| (files, notes)).map_err(|error| (Box::new(preview), error));
            let _ = send.send(result);
        });
        id
    }

    pub(super) fn poll_hitsound_only_write(&mut self) {
        let Some(receive) = &self.save_export.export.hitsound_write else {
            return;
        };
        let (result, retry) = match receive.try_recv() {
            Ok(Ok(files)) => (Ok(files), None),
            Ok(Err((preview, error))) => (Err(error), Some(preview)),
            Err(mpsc::TryRecvError::Disconnected) => (Err("The Hitsound-only export stopped unexpectedly. Try again.".into()), None),
            Err(mpsc::TryRecvError::Empty) => return,
        };
        self.save_export.export.hitsound_write = None;
        self.jobs.busy = false;
        match result {
            Ok((files, notes)) => {
                let count = files.osu_files.len();
                self.save_export.export.take_write(&Ok(count));
                self.keep_place();
                let (s, folder) = (if count == 1 { "" } else { "s" }, dawsu_foundation::display_path(&files.output_dir));
                let done = format!("Exported {count} hitsound-only file{s} to {folder} (mapset untouched).");
                self.shell.status = std::iter::once(done).chain(notes).collect::<Vec<_>>().join(" ");
                self.save_export.export.last_hitsound_only_dir = Some(files.output_dir);
            }
            Err(error) => {
                if self.save_export.export.writing
                    && let Some(preview) = retry
                    && self.save_export.export.last_id == preview.id
                    && self.preview_is_current(&preview)
                {
                    self.save_export.export.preview = Some(*preview);
                }
                if !self.save_export.export.take_write(&Err(error.clone())) {
                    self.shell.error = Some(error);
                }
                self.shell.status = "Hitsound-only export did not complete".into();
            }
        }
        self.bump_view_revision();
    }
}

fn write(preview: &ExportPreview, chosen: Option<PathBuf>, data_root: &Path, cancelled: &dyn Fn() -> bool) -> Result<HitsoundOnlyExportResult, String> {
    preview.plan.verify_planned_files_for_export(true)?;
    // Only the files the preview read from this folder have to stay the same. A newly
    // generated file goes to a different folder and can safely have the same name.
    let reviewed = preview.plan.mixes.iter().chain(&preview.plan.pending).filter(|m| m.is_reused() || m.overwrite_digest.is_some());
    crate::mixes::check_for_archive(reviewed)?;
    let mapset = preview.plan.source.parent().ok_or("Missing mapset folder.")?;
    let output_dir = chosen.unwrap_or_else(|| {
        let label = mapset.file_name().unwrap_or_else(|| "mapset".as_ref()).to_string_lossy();
        data_root.join("exports").join(format!("{label}-hitsound-only"))
    });
    let osu_files: Vec<_> = preview
        .plan
        .files
        .iter()
        .filter_map(|file| {
            let name = file.path.file_name()?.to_string_lossy().into_owned();
            Some((name, file.file.bytes_to_write()))
        })
        .collect();
    let samples: Vec<_> = preview
        .plan
        .mixes
        .iter()
        .chain(&preview.plan.pending)
        .filter_map(|mix| {
            let name = mix.path.file_name()?.to_str()?.to_owned();
            Some((name, mix.wav_bytes().to_vec()))
        })
        .collect();
    let kept = kept_files(preview, mapset, &samples)?;
    write_hitsound_only_directory(mapset, &output_dir, &osu_files, &samples, &kept, cancelled)
}

/// The files of the mapset that the exported difficulties need, without the new `samples`.
fn kept_files(preview: &ExportPreview, mapset: &Path, samples: &[(String, Vec<u8>)]) -> Result<Vec<String>, String> {
    let mut names = pending::listing(mapset, &Default::default())?;
    let is_storyboard = |name: &&String| !name.contains('/') && name.to_ascii_lowercase().ends_with(".osb");
    let storyboards: Vec<(String, OsuFile)> = names
        .iter()
        .filter(is_storyboard)
        .map(|name| Ok((name.clone(), OsuFile::read(std::fs::read(mapset.join(name)).map_err(|error| format!("Could not read {name}: {error}"))?).file)))
        .collect::<Result<_, String>>()?;
    let new: BTreeSet<String> = samples.iter().map(|(name, _)| name.to_lowercase()).collect();
    names.extend(samples.iter().map(|(name, _)| name.clone()));
    names.sort();
    names.dedup();
    let files: Vec<&OsuFile> = preview.plan.files.iter().map(|planned| &planned.file).collect();
    let needed = played::needed_alone(&files, &storyboards, &names);
    for name in &needed {
        if !new.contains(&name.to_lowercase()) && new.iter().any(|staged| pending::shared::is_other_type(name, staged)) {
            return Err(format!("{name} would hide an exported sample. Check the sounds and try again."));
        }
    }
    Ok(needed.into_iter().filter(|name| !new.contains(&name.to_lowercase())).collect())
}

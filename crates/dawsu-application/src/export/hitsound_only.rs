use super::ExportPreview;
use crate::Application;
use dawsu_export::{HitsoundOnlyExportResult, write_hitsound_only_directory};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

/// The written files and what to say about them, or the check to try again with.
pub(super) type WriteResult = Result<(HitsoundOnlyExportResult, Vec<String>), (Box<ExportPreview>, String)>;

impl Application {
    pub(super) fn start_hitsound_only_write(&mut self, preview: ExportPreview, notes: Vec<String>) -> u64 {
        let cancel = Arc::new(AtomicBool::new(false));
        self.jobs.cancel = Arc::clone(&cancel);
        let data_root = self.shell.data_root.clone();
        let (send, receive) = mpsc::channel();
        self.save_export.export.hitsound_write = Some(receive);
        self.jobs.busy = true;
        self.shell.status = "Writing Hitsound-only export…".into();
        let id = self.save_export.export.begin_write();
        self.bump_view_revision();

        std::thread::spawn(move || {
            let result =
                write(&preview, &data_root, &|| cancel.load(Ordering::Relaxed)).map(|files| (files, notes)).map_err(|error| (Box::new(preview), error));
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

fn write(preview: &ExportPreview, data_root: &Path, cancelled: &dyn Fn() -> bool) -> Result<HitsoundOnlyExportResult, String> {
    preview.plan.verify_planned_files_for_export(true)?;
    let mapset = preview.plan.source.parent().ok_or("Missing mapset folder.")?;
    let output_dir = preview.options.hitsound_only_dir.clone().unwrap_or_else(|| {
        let label = mapset.file_name().unwrap_or_else(|| "mapset".as_ref()).to_string_lossy();
        data_root.join("exports").join(format!("{label}-hitsound-only"))
    });
    let osu_files: Vec<_> = preview
        .plan
        .files
        .iter()
        .filter_map(|file| {
            let name = file.path.file_name()?.to_string_lossy().into_owned();
            Some((name, file.file.to_bytes()))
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
    write_hitsound_only_directory(mapset, &output_dir, &osu_files, &samples, &[], cancelled)
}

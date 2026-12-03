use super::ExportPreview;
use crate::Application;
use dawsu_export::{HitsoundOnlyExportResult, write_hitsound_only_directory};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

pub(super) type WriteResult = Result<HitsoundOnlyExportResult, (Box<ExportPreview>, String)>;

impl Application {
    pub(super) fn start_hitsound_only_write(&mut self, preview: ExportPreview) -> u64 {
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = Arc::clone(&cancel);
        let data_root = self.data_root.clone();
        let (send, receive) = mpsc::channel();
        self.export.hitsound_write = Some(receive);
        self.busy = true;
        self.status = "Writing Hitsound-only export…".into();
        let id = self.export.begin_write();
        self.bump_view_revision();

        std::thread::spawn(move || {
            let result = write(&preview, &data_root, &|| cancel.load(Ordering::Relaxed))
                .map_err(|error| (Box::new(preview), error));
            let _ = send.send(result);
        });
        id
    }

    pub(super) fn poll_hitsound_only_write(&mut self) {
        let Some(receive) = &self.export.hitsound_write else {
            return;
        };
        let (result, retry) = match receive.try_recv() {
            Ok(Ok(files)) => (Ok(files), None),
            Ok(Err((preview, error))) => (Err(error), Some(preview)),
            Err(mpsc::TryRecvError::Disconnected) => (
                Err("The Hitsound-only export worker stopped unexpectedly. Preview again.".into()),
                None,
            ),
            Err(mpsc::TryRecvError::Empty) => return,
        };
        self.export.hitsound_write = None;
        self.busy = false;
        match result {
            Ok(files) => {
                let count = files.osu_files.len();
                self.export.take_write(&Ok(count));
                self.status = format!(
                    "Exported {count} hitsound-only file(s) to {} (mapset untouched).",
                    dawsu_foundation::display_path(&files.output_dir),
                );
                self.export.last_hitsound_only_dir = Some(files.output_dir);
            }
            Err(error) => {
                if self.export.writing
                    && let Some(preview) = retry
                    && self.export.last_id == preview.id
                    && self.preview_is_current(&preview)
                {
                    self.export.preview = Some(*preview);
                }
                if !self.export.take_write(&Err(error.clone())) {
                    self.error = Some(error);
                }
                self.status = "Hitsound-only export did not complete".into();
            }
        }
        self.bump_view_revision();
    }
}

fn write(
    preview: &ExportPreview,
    data_root: &Path,
    cancelled: &dyn Fn() -> bool,
) -> Result<HitsoundOnlyExportResult, String> {
    preview.plan.verify_planned_files_for_export(true)?;
    let mapset = preview
        .plan
        .source
        .parent()
        .ok_or("Missing mapset folder.")?;
    let output_dir = preview
        .options
        .hitsound_only_dir
        .clone()
        .unwrap_or_else(|| {
            let label = mapset
                .file_name()
                .unwrap_or_else(|| "mapset".as_ref())
                .to_string_lossy();
            data_root
                .join("exports")
                .join(format!("{label}-hitsound-only"))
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
    write_hitsound_only_directory(mapset, &output_dir, &osu_files, &samples, cancelled)
}

//! Export into one `.osz`: the whole mapset as Export would leave it. The mapset folder is only read.

use super::{ExportPreview, transaction};
use crate::{Application, original_snapshot, refusals};
use dawsu_osu_format::{OszChanges, OszExport, export_osz_with};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

pub(super) struct Packed {
    target: PathBuf,
    size: Option<u64>,
    difficulties: usize,
    notes: Vec<String>,
}

/// The archive and what to say about it, or the check to try again with.
pub(super) type WriteResult = Result<Packed, (Box<ExportPreview>, String)>;

impl Application {
    /// Packs the mapset with the hitsounds of the preview with this id into `target`. The checks and
    /// the answer are those of `run_export`.
    pub fn run_export_osz(&mut self, preview_id: u64, target: PathBuf) -> Result<u64, String> {
        let (preview, exported) = self.take_checked_preview(preview_id, true)?;
        // The archive holds every file, also those that did not change.
        let notes = crate::output::Exported { unchanged: 0, ..exported }.notes();
        let stamp = self.save_export.export.stamp.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        self.jobs.cancel = Arc::clone(&cancel);
        let data = self.shell.data_root.clone();
        let (send, receive) = mpsc::channel();
        self.save_export.export.osz_write = Some(receive);
        self.jobs.busy = true;
        let progress = self.track_progress_with_unit("Exporting .osz…", "files");
        let id = self.save_export.export.begin_write();
        let others = self.document().filter(|document| !document.pending.is_empty()).map(|document| document.pending.others().clone());
        std::thread::spawn(move || {
            let result = pack(&preview, stamp.as_deref(), &data, &target, &|| cancel.load(Ordering::Relaxed), &mut |done, total| progress.report(done, total))
                .map(|size| Packed { target, size, difficulties: preview.plan.files.len(), notes })
                .map_err(|error| (Box::new(preview), error));
            if let Some(others) = others.filter(|_| result.is_err()) {
                others.look();
            }
            let _ = send.send(result);
        });
        Ok(id)
    }

    pub(super) fn poll_osz_write(&mut self) {
        let Some(receive) = &self.save_export.export.osz_write else { return };
        let (result, retry) = match receive.try_recv() {
            Ok(Ok(packed)) => (Ok(packed), None),
            Ok(Err((preview, error))) => (Err(error), Some(preview)),
            Err(mpsc::TryRecvError::Disconnected) => (Err("The .osz export stopped unexpectedly. Try again.".into()), None),
            Err(mpsc::TryRecvError::Empty) => return,
        };
        self.save_export.export.osz_write = None;
        self.jobs.busy = false;
        self.jobs.job_progress = None;
        match result {
            Ok(Packed { target, size, difficulties, notes }) => {
                self.save_export.export.take_write(&Ok(difficulties));
                let name = target.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                let done = format!("{}.", self.exported_osz_status(&name, size));
                self.shell.status = std::iter::once(done).chain(notes).collect::<Vec<_>>().join(" ");
            }
            Err(error) => {
                if self.save_export.export.writing
                    && let Some(preview) = retry
                    && self.save_export.export.last_id == preview.id
                    && self.preview_is_current(&preview)
                {
                    self.save_export.export.preview = Some(*preview);
                }
                // Stopped by the mapper after the window closed: the status line is enough.
                let stopped = error == refusals::export_osz(&OszExport::Cancelled);
                if !self.save_export.export.take_write(&Err(error.clone())) && !stopped {
                    self.shell.error = Some(error);
                }
                self.shell.status = "Export .osz did not complete".into();
            }
        }
        self.bump_view_revision();
    }
}

/// Answers with the archive's size.
fn pack(
    preview: &ExportPreview,
    stamp: Option<&str>,
    data: &Path,
    target: &Path,
    cancel: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<Option<u64>, String> {
    let plan = &preview.plan;
    let mapset = plan.source.parent().ok_or("Missing mapset folder.")?;
    let _guard = original_snapshot::lock(data, mapset)?;
    // The archive takes the other files from the folder, so its difficulties must still be the
    // checked ones. The sample files are checked below.
    if stamp != Some(transaction::fingerprint(data, mapset)?.as_str()) {
        return Err("The mapset folder changed in the meantime. Try again.".into());
    }
    plan.verify_planned_files_for_export(false)?;
    crate::mixes::check_for_archive(plan.mixes.iter().chain(&plan.pending))?;
    let name = |path: &Path| path.file_name().map(|name| name.to_string_lossy().into_owned()).ok_or("Invalid file name.");
    let mut changes = OszChanges::default();
    for file in &plan.files {
        changes.written.insert(name(&file.path)?, file.file.bytes_to_write());
    }
    for sample in plan.mixes.iter().chain(&plan.pending) {
        changes.written.insert(name(&sample.path)?, sample.wav_bytes().to_vec());
    }
    let cleanup = &preview.stale_cleanup;
    changes.left_out.extend(cleanup.stale_mixes.iter().chain(&cleanup.mapper_samples).cloned());
    match export_osz_with(mapset, &changes, target, cancel, progress).map_err(|error| format!("Could not export .osz: {error}"))? {
        OszExport::Exported => Ok(std::fs::metadata(target).ok().map(|file| file.len())),
        refused => Err(refusals::export_osz(&refused)),
    }
}

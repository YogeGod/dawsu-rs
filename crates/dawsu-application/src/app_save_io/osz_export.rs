use crate::{Application, JobResult, refusals};
use dawsu_osu_format::OszExport;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

impl Application {
    /// Suggested `.osz` filename for the open mapset (`<Artist> - <Title>.osz`, falling back to
    /// the sanitized mapset folder name or `beatmap.osz`).
    pub fn suggested_osz_filename(&self) -> Option<String> {
        let doc = self.doc_session.document.as_ref()?;
        let artist = doc.file.value("Metadata", "Artist").map(|s| s.trim().to_string()).unwrap_or_default();
        let title = doc.file.value("Metadata", "Title").map(|s| s.trim().to_string()).unwrap_or_default();
        let meta = match (artist.is_empty(), title.is_empty()) {
            (false, false) => Some(format!("{artist} - {title}")),
            (true, false) => Some(title),
            (false, true) => Some(artist),
            (true, true) => None,
        };
        let folder = doc.path.parent().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
        let stem = meta.as_deref().and_then(sanitize_stem).or_else(|| folder.as_deref().and_then(sanitize_stem)).unwrap_or_else(|| "beatmap".into());
        if stem.to_ascii_lowercase().ends_with(".osz") { Some(stem) } else { Some(format!("{stem}.osz")) }
    }

    /// Packs the open mapset folder into an `.osz` archive at `target` on a background thread.
    pub fn request_export_osz(&mut self, target: PathBuf) {
        if self.is_busy() {
            return;
        }
        let Some(folder) = self.doc_session.document.as_ref().and_then(|d| d.path.parent().map(Path::to_path_buf)) else {
            return;
        };
        let cancel = Arc::new(AtomicBool::new(false));
        self.jobs.cancel = cancel.clone();
        let (send, receive) = mpsc::channel();
        self.jobs.jobs = Some(receive);
        self.jobs.busy = true;
        let progress = self.track_progress_with_unit("Exporting .osz…", "files");
        std::thread::spawn(move || {
            let result = dawsu_osu_format::export_osz(&folder, &target, &|| cancel.load(Ordering::Relaxed), &mut |done, total| progress.report(done, total))
                .map(|outcome| {
                    let size = matches!(outcome, OszExport::Exported).then(|| std::fs::metadata(&target).ok().map(|m| m.len())).flatten();
                    (outcome, size)
                })
                .map_err(|e| e.to_string());
            let _ = send.send(JobResult::ExportOsz { target, result });
        });
    }

    /// "Exported Song.osz (1.2 MB / 20.0 MB Bancho limit)", with `size` once it is known.
    pub(crate) fn exported_osz_status(&self, name: &str, size: Option<u64>) -> String {
        let limit = self.bancho_osz_limit_bytes();
        let done = match size {
            Some(bytes) if bytes > limit => format!("Exported {name} ({} / {} Bancho limit — over limit)", format_byte_size(bytes), format_byte_size(limit)),
            Some(bytes) => format!("Exported {name} ({} / {} Bancho limit)", format_byte_size(bytes), format_byte_size(limit)),
            None => format!("Exported {name}"),
        };
        match self.left_out_videos().join(", ") {
            videos if videos.is_empty() => done,
            videos => format!("{done}. A project has no video, so this is not in it: {videos}"),
        }
    }

    pub(crate) fn finish_export_osz(&mut self, target: PathBuf, result: Result<(OszExport, Option<u64>), String>) {
        match result {
            Ok((OszExport::Exported, size)) => {
                let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "export.osz".into());
                self.shell.status = self.exported_osz_status(&name, size);
            }
            Ok((outcome @ OszExport::TargetInsideFolder, _)) => {
                self.shell.error = Some(refusals::export_osz(&outcome));
                self.shell.status = "Export .osz did not complete".into();
            }
            Ok((outcome @ OszExport::Cancelled, _)) => {
                self.shell.status = refusals::export_osz(&outcome);
            }
            Err(err) => {
                self.shell.error = Some(format!("Could not export .osz: {err}"));
                self.shell.status = "Export .osz did not complete".into();
            }
        }
    }
}

/// Strips Windows-invalid filename characters and control chars, trims outer spaces and trailing
/// dots/spaces, and rejects empty or reserved Windows device names.
pub(crate) fn sanitize_stem(raw: &str) -> Option<String> {
    let stripped: String = raw.chars().filter(|c| !c.is_control() && !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')).collect();
    let trimmed = stripped.trim().trim_end_matches(['.', ' ']);
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        return None;
    }
    let head = trimmed.split('.').next().unwrap_or("").trim_end_matches(' ').to_ascii_uppercase();
    let reserved = matches!(head.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (head.len() == 4 && (head.starts_with("COM") || head.starts_with("LPT")) && head.as_bytes()[3].is_ascii_digit());
    (!reserved).then(|| trimmed.to_string())
}

fn format_byte_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if b < MB {
        format!("{:.1} KB", b / KB)
    } else if b < GB {
        format!("{:.1} MB", b / MB)
    } else {
        format!("{:.2} GB", b / GB)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_stem_strips_invalid_chars_and_rejects_reserved_names() {
        assert_eq!(sanitize_stem("A:B*C?D<E>F\"G/H\\I|J...").as_deref(), Some("ABCDEFGHIJ"));
        assert_eq!(sanitize_stem("   ...  "), None);
        assert_eq!(sanitize_stem("CON"), None);
        assert_eq!(sanitize_stem("lpt1.txt"), None);
        assert_eq!(sanitize_stem("console"), Some("console".into()));
    }

    #[test]
    fn format_byte_size_formats_human_units() {
        assert_eq!(format_byte_size(512), "512 B");
        assert_eq!(format_byte_size(2048), "2.0 KB");
        assert_eq!(format_byte_size(3 * 1024 * 1024), "3.0 MB");
    }
}

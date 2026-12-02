use dawsu_application::{ExportStatus, ExportWriteMode};

pub(super) fn write_mode_label(mode: ExportWriteMode) -> &'static str {
    match mode {
        ExportWriteMode::Direct => "Into the mapset",
        ExportWriteMode::HitsoundOnly => "Hitsound-only folder",
    }
}

pub(super) fn completed_write(
    last_write: Option<(u64, ExportWriteMode)>,
    status: &ExportStatus<'_>,
) -> Option<(usize, ExportWriteMode)> {
    let (id, mode) = last_write?;
    if status.write_id != Some(id) || status.writing || status.write_error.is_some() {
        return None;
    }
    status.written.map(|count| (count, mode))
}

pub(super) fn write_success_text(written: usize, mode: ExportWriteMode, backups: &str) -> String {
    let noun = if written == 1 { "file" } else { "files" };
    match mode {
        ExportWriteMode::HitsoundOnly => format!("Exported {written} hitsound-only {noun}."),
        ExportWriteMode::Direct => format!("Wrote {written} {noun}. Backups in {backups}."),
    }
}

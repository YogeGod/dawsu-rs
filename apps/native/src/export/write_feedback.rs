use dawsu_application::{ExportStatus, ExportWriteMode};
use std::path::{Path, PathBuf};

/// The dry run's answer when its worker stopped without one.
pub(super) const DRY_RUN_STOPPED: &str = "Could not check for unused files: the check stopped unexpectedly.";
/// The dry run's answer when the map has no sample record to check against.
/// A normal state for a map dawsu! never wrote to, so it is shown muted, not as an error.
pub(super) const DRY_RUN_NO_RECORD: &str = "Nothing to check yet: dawsu! has not written sample files to this map.";

/// A failed action's short footer line; its full message shows wrapped above the footer.
pub(super) const PREVIEW_FAILED: &str = "Preview did not start. Details above.";
pub(super) const EXPORT_FAILED: &str = "Export did not finish. Details above.";
pub(super) const LISTEN_FAILED: &str = "Listen did not start. Details above.";

pub(super) fn write_mode_label(mode: ExportWriteMode) -> &'static str {
    match mode {
        ExportWriteMode::Direct => "Into the mapset",
        ExportWriteMode::HitsoundOnly => "Hitsound-only folder",
    }
}

pub(super) fn completed_write(last_write: Option<(u64, ExportWriteMode)>, status: &ExportStatus<'_>) -> Option<(usize, ExportWriteMode)> {
    let (id, mode) = last_write?;
    if status.write_id != Some(id) || status.writing || status.write_error.is_some() {
        return None;
    }
    status.written.map(|count| (count, mode))
}

/// The folder a hitsound-only Export writes: the chosen one, else
/// `<data root>/exports/<mapset folder>-hitsound-only`, as `dawsu_application`'s writer picks it.
pub(super) fn hitsound_only_folder(data_root: &Path, source: &Path, chosen: Option<&Path>) -> PathBuf {
    if let Some(dir) = chosen {
        return dir.to_path_buf();
    }
    let label = source.parent().and_then(Path::file_name).map_or_else(|| "mapset".into(), |n| n.to_string_lossy().into_owned());
    data_root.join("exports").join(format!("{label}-hitsound-only"))
}

/// The paths a write uses, shown in the Write to card before Export and in the footer after it.
pub(super) struct WritePlaces {
    /// The hitsound-only folder, ready to show.
    pub folder: String,
    /// The backups folder, ready to show.
    pub backups: String,
}

impl WritePlaces {
    /// The Write to card's path line for `mode`.
    pub fn card_line(&self, mode: ExportWriteMode) -> String {
        match mode {
            ExportWriteMode::HitsoundOnly => format!("Folder: {}", self.folder),
            ExportWriteMode::Direct => format!("Backups: {}", self.backups),
        }
    }
}

pub(super) fn write_success_text(written: usize, mode: ExportWriteMode) -> String {
    let noun = if written == 1 { "file" } else { "files" };
    match mode {
        ExportWriteMode::HitsoundOnly => format!("Exported {written} hitsound-only {noun}."),
        ExportWriteMode::Direct => format!("Wrote {written} {noun}."),
    }
}

/// Where a finished write went, shown as its own footer line beside `write_success_text`.
pub(super) fn write_place_text(mode: ExportWriteMode, folder: &str, backups: &str) -> String {
    match mode {
        ExportWriteMode::HitsoundOnly => format!("In {folder}"),
        ExportWriteMode::Direct => format!("Backups in {backups}"),
    }
}

/// What holds Export back, for the disabled button's hover text.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct ExportBlock {
    pub verify_failed: bool,
    pub count: usize,
    pub valid: bool,
    pub busy: bool,
    pub stale: bool,
    pub previewing: bool,
}

pub(super) fn export_disabled_reason(block: ExportBlock) -> &'static str {
    if block.verify_failed {
        "Read-back check failed — Export blocked"
    } else if block.count == 0 {
        "Include at least one difficulty to export"
    } else if !block.valid {
        "Fix invalid matching options first"
    } else if block.busy {
        "Wait for the current job to finish"
    } else if block.stale {
        "Preview is out of date — refresh first"
    } else if block.previewing {
        "Waiting for live preview to finish"
    } else {
        "No preview yet — press Refresh"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_hitsound_only_folder_is_in_the_data_folder_named_after_the_mapset() {
        let data = Path::new("D:/data");
        let source = Path::new("E:/Songs/123 Artist - Song/Artist - Song (Me) [Hard].osu");
        assert_eq!(hitsound_only_folder(data, source, None), Path::new("D:/data").join("exports").join("123 Artist - Song-hitsound-only"));
        let chosen = Path::new("F:/out");
        assert_eq!(hitsound_only_folder(data, source, Some(chosen)), chosen);
    }

    #[test]
    fn the_write_to_line_names_the_path_the_mode_uses() {
        let places = WritePlaces { folder: "D:\\data\\exports\\m-hitsound-only".into(), backups: "D:\\data\\backups".into() };
        assert_eq!(places.card_line(ExportWriteMode::HitsoundOnly), "Folder: D:\\data\\exports\\m-hitsound-only");
        assert_eq!(places.card_line(ExportWriteMode::Direct), "Backups: D:\\data\\backups");
    }

    #[test]
    fn success_and_place_are_separate_lines() {
        assert_eq!(write_success_text(1, ExportWriteMode::Direct), "Wrote 1 file.");
        assert_eq!(write_success_text(2, ExportWriteMode::HitsoundOnly), "Exported 2 hitsound-only files.");
        assert_eq!(write_place_text(ExportWriteMode::Direct, "f", "b"), "Backups in b");
        assert_eq!(write_place_text(ExportWriteMode::HitsoundOnly, "f", "b"), "In f");
    }

    #[test]
    fn an_idle_window_without_a_preview_never_says_a_preview_is_running() {
        let ready = ExportBlock { count: 1, valid: true, ..Default::default() };
        assert_eq!(export_disabled_reason(ready), "No preview yet — press Refresh");
        assert_eq!(export_disabled_reason(ExportBlock { previewing: true, ..ready }), "Waiting for live preview to finish");
        assert_eq!(export_disabled_reason(ExportBlock { stale: true, ..ready }), "Preview is out of date — refresh first");
        assert_eq!(export_disabled_reason(ExportBlock { busy: true, ..ready }), "Wait for the current job to finish");
    }
}

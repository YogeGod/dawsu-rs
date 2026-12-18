use crate::{Application, desktop_services::BackgroundPathCache};
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(serde::Serialize)]
pub struct PlannedFileSnapshot {
    added: usize,
    changed: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    diff: Option<crate::output::OsuDiffSummary>,
    path: PathBuf,
    removed: usize,
    replace: bool,
    timing: usize,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputReviewSnapshot {
    combinations: Value,
    created_mixes: Vec<PathBuf>,
    details: Vec<String>,
    files: Vec<PlannedFileSnapshot>,
    include_slider_audio: bool,
    label: String,
    mixes: Vec<PathBuf>,
    reused_mixes: Vec<PathBuf>,
    sample_warnings: Vec<String>,
    volume_summary: Vec<String>,
}

/// Builds the pending output review snapshot for the Save/Export review dialog.
pub fn snapshot_output_review(app: &Application) -> Option<OutputReviewSnapshot> {
    app.output_review().map(|plan| {
        let files = plan
            .files
            .iter()
            .map(|file| {
                let summary = file.file.change_summary();
                let diff = file.diff_summary();
                PlannedFileSnapshot {
                    added: summary.hit_objects_added,
                    changed: summary.hit_objects_changed,
                    diff: (!diff.is_empty()).then(|| diff.clone()),
                    path: file.path.clone(),
                    removed: summary.hit_objects_removed,
                    replace: file.expected.is_some(),
                    timing: summary.green_lines_added + summary.green_lines_edited + summary.green_lines_removed + summary.red_lines_changed,
                }
            })
            .collect::<Vec<_>>();
        let mut details = plan.details.clone();
        details.extend(plan.volume_clarity_lines());
        let sample_warnings = plan.sample_warning_lines();
        details.extend(sample_warnings.iter().cloned());
        OutputReviewSnapshot {
            combinations: serde_json::to_value(plan.export_combinations()).unwrap_or_default(),
            created_mixes: plan.created_mix_paths().map(Path::to_path_buf).collect(),
            details,
            files,
            include_slider_audio: plan.includes_slider_audio(),
            label: plan.label.clone(),
            mixes: plan.mix_paths().map(Path::to_path_buf).collect(),
            reused_mixes: plan.reused_mix_paths().map(Path::to_path_buf).collect(),
            sample_warnings,
            volume_summary: plan.volume_clarity_lines(),
        }
    })
}

pub fn resolve_mapset_background_path(osu_path: &Path) -> Option<PathBuf> {
    static CACHE: std::sync::OnceLock<BackgroundPathCache> = std::sync::OnceLock::new();
    CACHE.get_or_init(BackgroundPathCache::new).resolve(osu_path)
}

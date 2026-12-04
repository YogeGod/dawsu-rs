//! Read-back verification text for the Export window: per-card failure details and the error
//! that blocks Export (`exportVerificationError` in `lib/export.js`).

use super::{Choices, included_targets, name_of};
use dawsu_application::output::{ExportVerificationSummary, FileVerificationReport, WritePlan};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// First failure detail from a `FileVerificationReport` (`firstFailedCheckDetail` in `lib/export.js`).
pub fn first_failed_check_detail(report: &FileVerificationReport) -> String {
    if let Some(msg) = report.failure_message.as_deref().filter(|s| !s.is_empty()) {
        return msg.to_string();
    }
    if let Some(failed) = report.checks.iter().find(|c| !c.passed) {
        return if failed.detail.is_empty() { failed.label.clone() } else { format!("{}: {}", failed.label, failed.detail) };
    }
    "Read-back check failed.".into()
}

/// Failure alert string shown inside a target/base card (`failureText` in `ExportTargetsList.svelte`).
pub fn failure_text(report: &FileVerificationReport) -> String {
    let detail = first_failed_check_detail(report);
    if let Some(ms) = report.failure_time_ms.filter(|t| t.is_finite()) {
        let rounded = ms.round() as i64;
        let needle_a = format!("{rounded} ms");
        let needle_b = format!("{rounded}ms");
        let lower = detail.to_ascii_lowercase();
        if !lower.contains(&needle_a) && !lower.contains(&needle_b) {
            return format!("{rounded} ms — {detail}");
        }
    }
    detail
}

/// Pure check matching Tauri's `exportVerificationError`: returns the blocking error string if any
/// included file (or the overall verification summary) failed pre-write read-back verification.
pub fn verification_error_from_summary(
    summary: &ExportVerificationSummary,
    included: &[PathBuf],
    include_base: bool,
) -> Option<String> {
    if summary.passed || (summary.checked_files == 0 && summary.files.is_empty() && summary.first_error.is_none()) {
        return None;
    }
    let included_set: HashSet<&Path> = included.iter().map(PathBuf::as_path).collect();
    if let Some(failed) = summary.files.iter().find(|file| {
        !file.passed && ((file.is_base && include_base) || included_set.contains(Path::new(&file.path)))
    }) {
        let label = if failed.file_name.is_empty() { name_of(Path::new(&failed.path)) } else { failed.file_name.clone() };
        let detail = failed
            .failure_message
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| {
                failed.checks.iter().find(|c| !c.passed).map(|c| {
                    if c.detail.is_empty() { c.label.clone() } else { format!("{}: {}", c.label, c.detail) }
                })
            })
            .unwrap_or_else(|| "Verification check failed.".into());
        return Some(format!("Read-back check failed for {label}: {detail}"));
    }
    Some(format!(
        "Read-back check failed: {}",
        summary.first_error.as_deref().unwrap_or("Export blocked.")
    ))
}

pub fn verification_error(plan: Option<&WritePlan>, targets: &[PathBuf], choices: &Choices) -> Option<String> {
    let plan = plan?;
    let included = included_targets(targets, choices);
    if choices.base
        && let Some(base_path) = plan.generated_file()
        && let Some(report) = plan.files.iter().find(|f| f.path == base_path).and_then(|f| f.verification())
        && !report.passed
    {
        return Some(format!("Read-back check failed for {}: {}", name_of(base_path), first_failed_check_detail(report)));
    }
    for path in &included {
        if let Some(report) = plan.files.iter().find(|f| f.path == *path).and_then(|f| f.verification())
            && !report.passed
        {
            return Some(format!("Read-back check failed for {}: {}", name_of(path), first_failed_check_detail(report)));
        }
    }
    verification_error_from_summary(&plan.verification, &included, choices.base)
}

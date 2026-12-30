//! What the read-back check found wrong in a difficulty, for its row in the Export window.

use dawsu_application::output::FileVerificationReport;

fn first_failed_check_detail(report: &FileVerificationReport) -> String {
    if let Some(msg) = report.failure_message.as_deref().filter(|s| !s.is_empty()) {
        return msg.to_string();
    }
    if let Some(failed) = report.checks.iter().find(|c| !c.passed) {
        return if failed.detail.is_empty() { failed.label.clone() } else { format!("{}: {}", failed.label, failed.detail) };
    }
    "Read-back check failed.".into()
}

/// With its time, unless the text names it already.
pub(super) fn failure_text(report: &FileVerificationReport) -> String {
    let detail = first_failed_check_detail(report);
    if let Some(ms) = report.failure_time_ms.filter(|t| t.is_finite()) {
        let rounded = ms.round() as i64;
        let needle_a = format!("{rounded} ms");
        let needle_b = format!("{rounded}ms");
        let lower = detail.to_ascii_lowercase();
        if !lower.contains(&needle_a) && !lower.contains(&needle_b) {
            return format!("{rounded} ms: {detail}");
        }
    }
    detail
}

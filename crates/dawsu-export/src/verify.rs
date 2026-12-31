//! Four-part read-back verification for planned `.osu` exports.

use crate::osu_diff::{DEFAULT_DIFF_MAX_LINES, OsuDiffSummary, compute_osu_line_diff};
use dawsu_hitsounding::Hitsounds;
use dawsu_osu_format::{OsuFile, ReadWarning};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VerificationCheckItem {
    pub id: String,
    pub label: String,
    pub passed: bool,
    pub detail: String,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileVerificationReport {
    pub passed: bool,
    pub moments_checked: usize,
    pub bodies_checked: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure_time_ms: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure_message: Option<String>,
    pub checks: Vec<VerificationCheckItem>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportFileVerificationEntry {
    pub path: String,
    pub file_name: String,
    pub is_base: bool,
    pub passed: bool,
    pub moments_checked: usize,
    pub bodies_checked: usize,
    pub byte_identical: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure_time_ms: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure_message: Option<String>,
    pub checks: Vec<VerificationCheckItem>,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportVerificationSummary {
    pub passed: bool,
    pub checked_files: usize,
    pub failed_files: usize,
    pub moments_checked: usize,
    pub bodies_checked: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_error: Option<String>,
    pub files: Vec<ExportFileVerificationEntry>,
}

#[derive(Clone)]
pub enum VerifyExpectation {
    Hitsounds(Hitsounds),
    NewEmptyDiff,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RedLineSignature {
    time_bits: u64,
    beat_length_bits: u64,
    meter: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ObjectSignature {
    time_bits: u64,
    kind_tag: u8,
}

fn normalize_zero_bits(value: f64) -> u64 {
    if value == 0.0 { 0.0_f64.to_bits() } else { value.to_bits() }
}

fn red_line_signatures(file: &OsuFile) -> Vec<RedLineSignature> {
    let mut sigs: Vec<RedLineSignature> = file
        .timing_points()
        .iter()
        .filter(|tp| tp.uninherited())
        .map(|tp| RedLineSignature {
            time_bits: normalize_zero_bits(tp.time()),
            beat_length_bits: normalize_zero_bits(tp.beat_length()),
            meter: tp.meter().unwrap_or(4),
        })
        .collect();
    sigs.sort_by_key(|s| (s.time_bits, s.beat_length_bits, s.meter));
    sigs
}

fn object_signatures(file: &OsuFile) -> Vec<ObjectSignature> {
    file.hit_objects()
        .iter()
        .map(|obj| {
            let kind_tag = match obj.kind() {
                dawsu_osu_format::ObjectKind::Circle => 0,
                dawsu_osu_format::ObjectKind::Slider(_) => 1,
                dawsu_osu_format::ObjectKind::Spinner { .. } => 2,
                dawsu_osu_format::ObjectKind::Hold { .. } => 3,
            };
            ObjectSignature { time_bits: normalize_zero_bits(obj.time()), kind_tag }
        })
        .collect()
}

pub fn warning_counts_from_slice(warnings: &[ReadWarning]) -> BTreeMap<(String, String), usize> {
    let mut counts = BTreeMap::new();
    for warning in warnings {
        *counts.entry((warning.section.clone(), warning.reason.clone())).or_insert(0) += 1;
    }
    counts
}

fn warning_counts_from_file(file: &OsuFile) -> BTreeMap<(String, String), usize> {
    let bytes = if file.original_bytes().is_empty() { file.to_bytes() } else { file.original_bytes().to_vec() };
    warning_counts_from_slice(&OsuFile::read(bytes).warnings)
}

fn display_file_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| dawsu_foundation::display_path(path))
}

fn first_failure_reason(report: &FileVerificationReport) -> String {
    report
        .checks
        .iter()
        .find(|c| !c.passed)
        .map(|c| format!("{}: {}", c.label, c.detail))
        .or_else(|| report.failure_message.clone())
        .unwrap_or_else(|| "unknown verification failure".into())
}

pub struct PlannedFile {
    pub path: PathBuf,
    pub file: OsuFile,
    pub expected: Option<Vec<u8>>,
    diff_cache: OnceLock<OsuDiffSummary>,
    verify_expectation: VerifyExpectation,
    is_generated_base: bool,
    source_red_lines: Vec<RedLineSignature>,
    source_objects: Option<Vec<ObjectSignature>>,
    source_warning_counts: BTreeMap<(String, String), usize>,
    verification: Option<FileVerificationReport>,
}

impl PlannedFile {
    pub fn new(
        path: PathBuf,
        file: OsuFile,
        expected: Option<Vec<u8>>,
        verify_expectation: VerifyExpectation,
        is_generated_base: bool,
        baseline_file: Option<&OsuFile>,
        baseline_warning_counts: Option<BTreeMap<(String, String), usize>>,
    ) -> Self {
        let source_red_lines = red_line_signatures(baseline_file.unwrap_or(&file));
        let source_objects = (expected.is_some() && !is_generated_base).then(|| object_signatures(baseline_file.unwrap_or(&file)));
        let source_warning_counts = baseline_warning_counts.or_else(|| baseline_file.map(warning_counts_from_file)).unwrap_or_default();
        Self {
            path,
            file,
            expected,
            diff_cache: OnceLock::new(),
            verify_expectation,
            is_generated_base,
            source_red_lines,
            source_objects,
            source_warning_counts,
            verification: None,
        }
    }

    pub fn is_generated_base(&self) -> bool {
        self.is_generated_base
    }

    /// Cached changed-lines diff between the on-disk snapshot (`expected`) and the planned `.osu`.
    pub fn diff_summary(&self) -> &OsuDiffSummary {
        self.diff_cache.get_or_init(|| {
            let old = self.expected.as_deref().unwrap_or(&[]);
            let new = self.file.to_bytes();
            compute_osu_line_diff(old, &new, DEFAULT_DIFF_MAX_LINES)
        })
    }

    /// Replaces the planned `.osu` AST (for example after volume-curve, tick-render, or green-line cleanup)
    /// and clears both cached diff and verification so future reads recompute cleanly.
    pub fn replace_file(&mut self, file: OsuFile) {
        self.file = file;
        self.diff_cache = OnceLock::new();
        self.verification = None;
    }

    pub fn expected_hitsounds(&self) -> Option<&Hitsounds> {
        match &self.verify_expectation {
            VerifyExpectation::Hitsounds(hits) => Some(hits),
            VerifyExpectation::NewEmptyDiff => None,
        }
    }

    pub fn set_verify_hitsounds(&mut self, hits: Hitsounds) {
        self.verify_expectation = VerifyExpectation::Hitsounds(hits);
    }

    pub fn verification(&self) -> Option<&FileVerificationReport> {
        self.verification.as_ref()
    }
}

/// Validates staged sample paths and byte payloads before writing them into a mapset.
pub fn validate_staged_samples<'a>(samples: impl IntoIterator<Item = (&'a Path, &'a [u8])>) -> Option<String> {
    samples.into_iter().find_map(|(path, bytes)| {
        let name = path.file_name().and_then(|n| n.to_str()).ok_or_else(|| "Staged sample is missing a valid filename.".to_owned());
        match name {
            Err(e) => Some(e),
            Ok(n) => {
                if dawsu_osu_format::check_map_path(n).is_err() {
                    return Some(format!("Staged sample `{n}` has an unsafe filename."));
                }
                if bytes.is_empty() {
                    return Some(format!("Staged sample `{n}` has 0 bytes."));
                }
                None
            }
        }
    })
}

pub type SampleChecker<'a> = Box<dyn Fn(&Path, &OsuFile, &[String]) -> Result<(), String> + 'a>;

pub struct VerificationInput<'a> {
    pub root: Option<&'a Path>,
    pub is_hitsound_only: bool,
    pub planned_write_names: Vec<String>,
    pub planned_write_lower: HashSet<String>,
    pub after_disk_files: Vec<String>,
    pub check_samples: SampleChecker<'a>,
}

const HEADER_REQUIRED: &str = "Skipped: valid .osu file header required first.";

/// One line of the report: `Ok` passed and `Err` failed, each with its text.
fn check(id: &str, label: &str, result: Result<String, String>) -> VerificationCheckItem {
    let passed = result.is_ok();
    let (Ok(detail) | Err(detail)) = result;
    VerificationCheckItem { id: id.into(), label: label.into(), passed, detail }
}

fn check_parse(planned: &PlannedFile, reparsed: &dawsu_osu_format::Read, bytes: &[u8]) -> Result<String, String> {
    let Some(version) = reparsed.file.format_version() else {
        return Err("Planned .osu text is missing a valid osu file format header.".into());
    };
    if reparsed.file.to_bytes() != bytes {
        return Err("Re-reading planned .osu produced different bytes.".into());
    }
    let new_counts = warning_counts_from_slice(&reparsed.warnings);
    let extra_warning = reparsed.warnings.iter().find(|w| {
        let key = (w.section.clone(), w.reason.clone());
        let new_n = new_counts.get(&key).copied().unwrap_or(0);
        let old_n = planned.source_warning_counts.get(&key).copied().unwrap_or(0);
        new_n > old_n
    });
    match extra_warning {
        Some(w) => Err(format!("Re-reading planned .osu raised a new {} warning (line {}): {}", w.section, w.line_number, w.reason)),
        None => Ok(format!("Parsed osu file format v{version} cleanly.")),
    }
}

fn check_structure(planned: &PlannedFile, reparsed: &OsuFile) -> Result<String, String> {
    if reparsed.format_version().is_none() {
        return Err(HEADER_REQUIRED.into());
    }
    let reparsed_reds = red_line_signatures(reparsed);
    let expected_objects = planned.file.hit_objects().len();
    let actual_objects = reparsed.hit_objects().len();
    if reparsed_reds != planned.source_red_lines {
        return Err("Uninherited timing red lines changed or went missing when re-reading planned .osu.".into());
    }
    if planned.source_objects.as_ref().is_some_and(|expected| object_signatures(reparsed) != *expected) {
        return Err("Gameplay hit objects changed count, timestamp, or type in planned .osu.".into());
    }
    if actual_objects != expected_objects {
        return Err(format!("Hit object count mismatch ({expected_objects} planned, {actual_objects} re-read)."));
    }
    if planned.is_generated_base && !reparsed.value("Metadata", "Version").is_some_and(|v| !v.trim().is_empty()) {
        return Err("Base hitsound difficulty is missing its Version name.".into());
    }
    Ok(format!("{actual_objects} hit object(s), {} red line(s) verified.", reparsed_reds.len()))
}

/// A failure also carries the time of the first mismatch, when there is one.
fn check_hitsounds(planned: &PlannedFile, reparsed: &OsuFile, bytes: &[u8], folder_files: &[String]) -> Result<String, (Option<f64>, String)> {
    if reparsed.format_version().is_none() {
        return Err((None, HEADER_REQUIRED.into()));
    }
    match &planned.verify_expectation {
        VerifyExpectation::Hitsounds(expected) => match dawsu_hitsounding::verify_compiled_osu(bytes, expected, folder_files) {
            Ok(()) => Ok(format!("Matched {} hit moment(s) and {} slider body(s).", expected.moments().len(), expected.bodies().len())),
            Err(mismatch) => {
                let detail = match mismatch.time_ms {
                    Some(t) => format!("Mismatch at {t:.0} ms: {}", mismatch.detail),
                    None => mismatch.detail,
                };
                Err((mismatch.time_ms, detail))
            }
        },
        VerifyExpectation::NewEmptyDiff => match dawsu_hitsounding::decompile(reparsed, folder_files, &|| false, &mut |_, _| {}) {
            dawsu_hitsounding::Decompiled::Done(done) if done.moments().is_empty() && done.bodies().is_empty() => {
                Ok("Empty difficulty verified with 0 hitsounds.".into())
            }
            dawsu_hitsounding::Decompiled::Done(done) => {
                let (moments, bodies) = (done.moments().len(), done.bodies().len());
                Err((None, format!("Expected an empty difficulty, but re-reading found {moments} hit moment(s) and {bodies} slider body(s).")))
            }
            dawsu_hitsounding::Decompiled::UnsupportedMode { mode } => Err((None, format!("Compiled output parsed as unsupported game mode {mode}."))),
            dawsu_hitsounding::Decompiled::Cancelled => {
                unreachable!("read-back verification does not cancel")
            }
        },
    }
}

fn check_samples(reparsed: &OsuFile, input: &VerificationInput<'_>) -> Result<String, String> {
    if reparsed.format_version().is_none() {
        return Err(HEADER_REQUIRED.into());
    }
    let Some(root) = input.root.filter(|root| root.exists()) else {
        return Err("Missing mapset folder for sample verification.".into());
    };
    (input.check_samples)(root, reparsed, &input.planned_write_names)?;
    let played = dawsu_hitsounding::rules::played_beatmap_files(reparsed, &input.after_disk_files);
    if !input.is_hitsound_only {
        return Ok(format!("Verified {} played sample reference(s) and custom sample indexes.", played.len()));
    }
    let (references, staged) = (played.len(), input.planned_write_names.len());
    let existing_custom_count = played.iter().filter(|n| !input.planned_write_lower.contains(&n.to_ascii_lowercase())).count();
    Ok(if existing_custom_count > 0 {
        format!("Checked {staged} staged sample(s) for isolated hitsound-only export ({existing_custom_count} existing mapset sample(s) are copied along).")
    } else {
        format!("Checked {references} sample reference(s) for isolated hitsound-only export ({staged} staged file(s); sibling mapset index check skipped).")
    })
}

pub fn verify_single_planned_file(
    planned: &PlannedFile,
    pre_envelope_error: Option<&(Option<f64>, String)>,
    input: &VerificationInput<'_>,
) -> FileVerificationReport {
    let bytes = planned.file.to_bytes();
    let reparsed = OsuFile::read(bytes.clone());
    let (moments_checked, bodies_checked) = match &planned.verify_expectation {
        VerifyExpectation::Hitsounds(expected) => (expected.moments().len(), expected.bodies().len()),
        VerifyExpectation::NewEmptyDiff => (0, 0),
    };

    let mut failure_time_ms: Option<f64> = None;
    let parse = check_parse(planned, &reparsed, &bytes);
    let structure = check_structure(planned, &reparsed.file);
    let hitsounds = match pre_envelope_error {
        Some(error) => Err(error.clone()),
        None => check_hitsounds(planned, &reparsed.file, &bytes, &input.after_disk_files),
    }
    .map_err(|(time_ms, detail)| {
        failure_time_ms = time_ms;
        detail
    });
    let samples = check_samples(&reparsed.file, input);
    let checks = vec![
        check("parse", "Valid .osu file", parse),
        check("structure", "Hit objects & red lines", structure),
        check("hitsounds", "Hitsounds & volumes", hitsounds),
        check("samples", "Sample files", samples),
    ];

    let first_failed = checks.iter().find(|c| !c.passed);
    let passed = first_failed.is_none();
    let failure_message = first_failed.map(|c| format!("{}: {}", c.label, c.detail));
    if !first_failed.is_some_and(|c| c.id == "hitsounds") {
        failure_time_ms = None;
    }
    FileVerificationReport { passed, moments_checked, bodies_checked, failure_time_ms, failure_message, checks }
}

/// Runs the 4-part read-back verification across every planned `.osu` file, pre-warming every cached
/// `.osu` line diff and recording each file's verification report in place.
pub fn verify_planned_files(
    files: &mut [PlannedFile],
    pre_envelope_errors: &HashMap<PathBuf, (Option<f64>, String)>,
    input: &VerificationInput<'_>,
) -> ExportVerificationSummary {
    let byte_identicals: Vec<bool> = files.iter().map(|target| target.diff_summary().byte_identical).collect();
    let reports: Vec<FileVerificationReport> =
        files.iter().map(|target| verify_single_planned_file(target, pre_envelope_errors.get(&target.path), input)).collect();
    let mut entries = Vec::with_capacity(files.len());
    let mut failed_files = 0usize;
    let mut moments_checked = 0usize;
    let mut bodies_checked = 0usize;
    let mut first_error = None;
    for ((target, report), byte_identical) in files.iter_mut().zip(reports).zip(byte_identicals) {
        if !report.passed {
            failed_files += 1;
            if first_error.is_none() {
                let msg = report.failure_message.clone().unwrap_or_else(|| first_failure_reason(&report));
                first_error = Some(format!("{}: {msg}", display_file_name(&target.path)));
            }
        }
        moments_checked += report.moments_checked;
        bodies_checked += report.bodies_checked;
        let entry = ExportFileVerificationEntry {
            path: dawsu_foundation::display_path(&target.path),
            file_name: display_file_name(&target.path),
            is_base: target.is_generated_base,
            passed: report.passed,
            moments_checked: report.moments_checked,
            bodies_checked: report.bodies_checked,
            byte_identical,
            failure_time_ms: report.failure_time_ms,
            failure_message: report.failure_message.clone(),
            checks: report.checks.clone(),
        };
        target.verification = Some(report);
        entries.push(entry);
    }
    ExportVerificationSummary {
        passed: failed_files == 0,
        checked_files: entries.len(),
        failed_files,
        moments_checked,
        bodies_checked,
        first_error,
        files: entries,
    }
}

/// Hard pre-write verification gate preserving 3-stage fail-fast order:
/// 1. On-disk `expected` byte equality check (when `!is_hitsound_only`).
/// 2. Cached failed `target.verification` check (protects preview-time `pre_envelope_errors`).
/// 3. Lazy `build_input()` + fresh read-back verification across all targets.
pub fn verify_planned_files_pre_write<'a>(
    files: &[PlannedFile],
    is_hitsound_only: bool,
    build_input: impl FnOnce() -> VerificationInput<'a>,
) -> Result<(), String> {
    if !is_hitsound_only {
        for target in files {
            let current = std::fs::read(&target.path).ok();
            if current != target.expected {
                return Err(format!("{} changed since this review. Nothing was written.", dawsu_foundation::display_path(&target.path)));
            }
        }
    }
    for target in files {
        if let Some(report) = target.verification.as_ref().filter(|r| !r.passed) {
            let reason = first_failure_reason(report);
            return Err(format!("Save verification stopped before writing {}: {reason}", dawsu_foundation::display_path(&target.path)));
        }
    }
    let input = build_input();
    for target in files {
        let report = verify_single_planned_file(target, None, &input);
        if !report.passed {
            let reason = first_failure_reason(&report);
            return Err(format!("Save verification stopped before writing {}: {reason}", dawsu_foundation::display_path(&target.path)));
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-export/unit/verify.rs"]
mod tests;

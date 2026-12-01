//! The Export window (MAP.md W4-1, Tauri `ExportWindow`, `ExportReviewPane`, `ExportTargetsList`,
//! `ExportOptionsForm` and `lib/export.js`): the difficulties to write into, the copy and output
//! options, debounced live preview with per-target review cards and pre-write read-back
//! verification, then Export. Every step uses `Application`'s own calls (`request_export_preview`,
//! `export_status`, `run_export`, `listen_export_target`).

use dawsu_application::{
    AdditionOnlyNormal, Application, ExportOptions, ExportPreview, ExportWriteMode, MixFormat,
    SingleSampleFormat, Stale, TickPolicy, desktop_services::ExportCache,
    output::{ExportVerificationSummary, FileVerificationReport, OsuDiffKind, OsuDiffSummary, TargetCounts, WritePlan},
};
use dawsu_foundation::{Hitsound, SampleSet};
use dawsu_hitsounding::copy::{CopyCollisionPolicy, CopyOptions, FallbackSound, SliderEndMuteOptions};
use eframe::egui::{self, Color32, CornerRadius, RichText, Sense, Stroke, vec2};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Generate's name for the base difficulty it creates (`HITSOUNDS_VERSION`).
pub const BASE_NAME: &str = "Hitsounds";
/// Automatic preview debounce after open or option/target changes (matches Tauri's 300 ms).
pub const PREVIEW_DEBOUNCE_MS: u64 = 300;
const COVERAGE_BIN_COUNT: usize = 36;

/// The window's choices, as `defaultChoices` in `lib/export.js` sets them.
#[derive(Clone, Debug, PartialEq)]
pub struct Choices {
    pub left_out: Vec<String>,
    pub match_within: f64,
    pub copy_volumes: bool,
    pub later_wins: bool,
    pub base: bool,
    pub slider_audio: bool,
    pub mix_format: MixFormat,
    pub slider_end_mute: SliderEndMuteOptions,
    /// The hitsound an object no source hit matched takes (`fallbackSound`), off when none.
    pub fallback_sound: Option<FallbackSound>,
    pub auto_fix_staged_mixes: bool,
    pub write_mode: ExportWriteMode,
    pub hitsound_only_dir: Option<PathBuf>,
    pub single_format: SingleSampleFormat,
    pub addition_only_normal: AdditionOnlyNormal,
    pub tick_policy: TickPolicy,
    pub allow_schema_growth: bool,
    pub auto_cleanup_stale: bool,
    pub take_over_samples: bool,
    pub apply_volume_envelope: bool,
}

impl Default for Choices {
    fn default() -> Self {
        Choices {
            left_out: Vec::new(),
            match_within: 5.0,
            copy_volumes: true,
            later_wins: false,
            base: false,
            slider_audio: false,
            mix_format: MixFormat::Wav16,
            slider_end_mute: SliderEndMuteOptions::default(),
            fallback_sound: None,
            auto_fix_staged_mixes: false,
            write_mode: ExportWriteMode::Direct,
            hitsound_only_dir: None,
            single_format: SingleSampleFormat::Source,
            addition_only_normal: AdditionOnlyNormal::Difficulty,
            tick_policy: TickPolicy::Ignore,
            allow_schema_growth: true,
            auto_cleanup_stale: true,
            take_over_samples: false,
            apply_volume_envelope: true,
        }
    }
}

/// `clampFallbackVolume`: a fallback sound plays at 5 to 100 %.
pub fn clamp_fallback_volume(volume: i32) -> i32 {
    volume.clamp(5, 100)
}

/// `divisorPresets`: the Beat snap choices for slider-end muting, by the divisors they mute on.
pub const DIVISOR_PRESETS: [(&str, &[u32]); 6] = [
    ("Any beat", &[]),
    ("Off-beat (not 1/1)", &[2, 4, 3, 8, 6, 16, 12]),
    ("1/2 beats", &[2]),
    ("1/4 beats", &[4]),
    ("1/3 beats", &[3]),
    ("1/2 & 1/4", &[2, 4]),
];

/// `divisorPresetFrom`: the preset a divisor list is, Any beat for any other list.
pub fn divisor_preset(divisors: &[u32]) -> &'static str {
    DIVISOR_PRESETS.iter().find(|(_, d)| *d == divisors).map_or(DIVISOR_PRESETS[0].0, |(name, _)| name)
}

/// `matchWithinValid`: Match within is a number from 0 to 1000 ms.
pub fn match_within_valid(ms: f64) -> bool {
    ms.is_finite() && (0.0..=1000.0).contains(&ms)
}

/// `minBeatsValid`: minimum slider length for slider-end muting is 0 to 64 beats.
pub fn min_beats_valid(beats: f64) -> bool {
    beats.is_finite() && (0.0..=64.0).contains(&beats)
}

fn choices_valid(choices: &Choices) -> bool {
    match_within_valid(choices.match_within) && (!choices.slider_end_mute.enabled || min_beats_valid(choices.slider_end_mute.min_beats))
}

/// `exportLabel`: footer Export button text.
pub fn export_label(count: usize) -> String {
    match count {
        0 => "Export".into(),
        1 => "Export 1 difficulty".into(),
        n => format!("Export {n} difficulties"),
    }
}

/// `difficultyName`: `"Artist - Title (Mapper) [Insane].osu"` reads as `"Insane"`, else stem.
pub fn difficulty_name(path: &Path) -> String {
    let name = name_of(path);
    let stem = if name.len() >= 4 && name.as_bytes().get(name.len() - 4..).is_some_and(|ext| ext.eq_ignore_ascii_case(b".osu")) {
        &name[..name.len() - 4]
    } else {
        name.as_str()
    };
    if let Some(without_close) = stem.strip_suffix(']')
        && let Some(open) = without_close.rfind('[')
    {
        let version = &without_close[open + 1..];
        if !version.is_empty() && !version.contains(']') {
            return version.to_string();
        }
    }
    stem.to_string()
}

/// `included`: target paths not left out by `choices.left_out`.
pub fn included_targets(targets: &[PathBuf], choices: &Choices) -> Vec<PathBuf> {
    targets
        .iter()
        .filter(|t| !t.file_name().is_some_and(|n| choices.left_out.iter().any(|l| *l == n.to_string_lossy())))
        .cloned()
        .collect()
}

/// `copyOptions`: the old Copy dialog's defaults with Match within, Copy volumes, Later wins and the
/// slider-end mute from the window.
pub fn copy_options(choices: &Choices) -> CopyOptions {
    CopyOptions {
        leniency: choices.match_within,
        collision_policy: if choices.later_wins { CopyCollisionPolicy::LaterWins } else { CopyCollisionPolicy::Merge },
        copy_volumes: choices.copy_volumes,
        slider_end_mute: if choices.slider_end_mute.enabled { choices.slider_end_mute.clone() } else { SliderEndMuteOptions::default() },
        fallback_sound: choices.fallback_sound.map(|f| FallbackSound { volume: clamp_fallback_volume(f.volume), ..f }),
        ..CopyOptions::default()
    }
}

/// `previewRequest`: what Preview asks the backend to plan.
pub fn options(choices: &Choices, targets: &[PathBuf]) -> ExportOptions {
    ExportOptions {
        targets: included_targets(targets, choices),
        copy: copy_options(choices),
        base: choices.base,
        slider_audio: choices.slider_audio,
        auto_fix_staged_mixes: choices.auto_fix_staged_mixes,
        mix_format: choices.mix_format,
        write_mode: choices.write_mode,
        hitsound_only_dir: if choices.write_mode == ExportWriteMode::HitsoundOnly { choices.hitsound_only_dir.clone() } else { None },
        single_format: choices.single_format,
        addition_only_normal: choices.addition_only_normal,
        tick_policy: choices.tick_policy,
        allow_schema_growth: choices.allow_schema_growth,
        auto_cleanup_stale: choices.auto_cleanup_stale,
        take_over_samples: choices.take_over_samples,
        apply_volume_envelope: choices.apply_volume_envelope,
    }
}

/// Colour tone for a target count badge (`targetCounts` in `lib/export.js`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CountTone {
    Matched,
    Unmatched,
    Replaced,
    Kept,
    Muted,
    Fallback,
}

/// `targetCounts`: the non-zero per-target counts in Tauri order.
pub fn target_count_items(counts: &TargetCounts) -> Vec<(CountTone, String)> {
    let mut items = vec![
        (CountTone::Matched, format!("{} matched", counts.matched)),
        (CountTone::Unmatched, format!("{} unmatched", counts.unmatched)),
    ];
    if counts.collisions > 0 {
        items.push((CountTone::Replaced, format!("{} replaced", counts.collisions)));
    }
    if counts.kept_from_silent > 0 {
        items.push((CountTone::Kept, format!("{} kept to avoid silence", counts.kept_from_silent)));
    }
    if counts.muted > 0 {
        items.push((CountTone::Muted, format!("{} ends muted", counts.muted)));
    }
    if counts.fallback_applied > 0 {
        items.push((CountTone::Fallback, format!("{} fallback", counts.fallback_applied)));
    }
    items
}

/// `targetCoveragePct`: rounded match percentage for a target, or `None` when it has 0 moments.
pub fn target_coverage_pct(counts: &TargetCounts) -> Option<u32> {
    let total = counts.matched + counts.unmatched;
    (total > 0).then(|| ((counts.matched as f64 / total as f64) * 100.0).round() as u32)
}

/// One visual cell in a target card's coverage strip (`targetCoverageBins` in `lib/export.js`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoverageBin {
    Ok,
    Warn,
    Miss,
}

/// `targetCoverageBins`: distributes matched/warn/miss bins across `bin_count` slots.
pub fn target_coverage_bins(counts: &TargetCounts, bin_count: usize) -> Vec<CoverageBin> {
    let total = counts.matched + counts.unmatched;
    if total == 0 || bin_count == 0 {
        return Vec::new();
    }
    let warn = counts.collisions + counts.muted;
    let miss_bins = if counts.unmatched > 0 {
        (((counts.unmatched as f64 / total as f64) * bin_count as f64).round() as usize).clamp(1, bin_count)
    } else {
        0
    };
    let warn_bins = if warn > 0 {
        let cap = bin_count.saturating_sub(miss_bins);
        if cap == 0 {
            0
        } else {
            (((warn as f64 / total as f64) * bin_count as f64).round() as usize).clamp(1, cap)
        }
    } else {
        0
    };
    let mut bins = vec![CoverageBin::Ok; bin_count];
    for i in 0..miss_bins {
        let idx = ((((i as f64 + 0.5) * bin_count as f64) / miss_bins.max(1) as f64).floor() as usize).min(bin_count - 1);
        bins[idx] = CoverageBin::Miss;
    }
    let mut placed_warn = 0usize;
    for _ in 0..bin_count {
        if placed_warn >= warn_bins {
            break;
        }
        let idx = ((((placed_warn as f64 + 0.35) * bin_count as f64) / warn_bins.max(1) as f64).floor() as usize).min(bin_count - 1);
        if bins[idx] == CoverageBin::Ok {
            bins[idx] = CoverageBin::Warn;
            placed_warn += 1;
        } else if let Some(slot) = bins.iter_mut().find(|b| **b == CoverageBin::Ok) {
            *slot = CoverageBin::Warn;
            placed_warn += 1;
        } else {
            break;
        }
    }
    bins
}

/// Live summary totals for the right-hand Export review pane (`exportSummary` in `lib/export.js`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportSummary {
    pub count: usize,
    pub matched: usize,
    pub unmatched: usize,
    pub changed: usize,
    pub coverage_pct: Option<u32>,
}

/// Computes `ExportSummary` from target count rows (pure, unit-testable).
pub fn export_summary_from_counts(preview_targets: Option<&[TargetCounts]>, targets: &[PathBuf], choices: &Choices) -> ExportSummary {
    let included = included_targets(targets, choices);
    let count = included.len() + usize::from(choices.base);
    let Some(rows) = preview_targets else {
        return ExportSummary { count, matched: 0, unmatched: 0, changed: 0, coverage_pct: None };
    };
    let (mut matched, mut unmatched, mut changed) = (0usize, 0usize, 0usize);
    for path in &included {
        if let Some(row) = rows.iter().find(|r| r.path == *path) {
            matched += row.matched;
            unmatched += row.unmatched;
            changed += row.changed;
        }
    }
    let total = matched + unmatched;
    let coverage_pct = (total > 0).then(|| ((matched as f64 / total as f64) * 100.0).round() as u32);
    ExportSummary { count, matched, unmatched, changed, coverage_pct }
}

pub fn export_summary(plan: Option<&WritePlan>, targets: &[PathBuf], choices: &Choices) -> ExportSummary {
    export_summary_from_counts(plan.map(|p| p.targets.as_slice()), targets, choices)
}

/// Classification of one planned `.osu` file's diff (`diff` vs `byteIdentical` vs `lineEndingsOnly`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileDiffKind {
    Changed { added: usize, removed: usize },
    ByteIdentical,
    LineEndingsOnly,
}

pub fn file_diff_kind(diff: &OsuDiffSummary) -> FileDiffKind {
    if diff.added > 0 || diff.removed > 0 {
        FileDiffKind::Changed { added: diff.added, removed: diff.removed }
    } else if diff.byte_identical {
        FileDiffKind::ByteIdentical
    } else {
        FileDiffKind::LineEndingsOnly
    }
}

/// Aggregate `.osu` diff totals across all included difficulties (`exportDiffSummary` in `lib/export.js`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExportDiffTotals {
    pub added: usize,
    pub removed: usize,
    pub changed_files: usize,
    pub total_files: usize,
    pub byte_identical: bool,
    pub any_byte_changed: bool,
}

pub fn export_diff_totals_from_diffs<'a>(diffs: impl IntoIterator<Item = &'a OsuDiffSummary>) -> ExportDiffTotals {
    let mut added = 0usize;
    let mut removed = 0usize;
    let mut changed_files = 0usize;
    let mut total_files = 0usize;
    let mut all_byte_identical = true;
    let mut any_byte_changed = false;
    for diff in diffs {
        total_files += 1;
        if diff.added > 0 || diff.removed > 0 {
            changed_files += 1;
            added += diff.added;
            removed += diff.removed;
        }
        if !diff.byte_identical {
            all_byte_identical = false;
            any_byte_changed = true;
        }
    }
    ExportDiffTotals {
        added,
        removed,
        changed_files,
        total_files,
        byte_identical: total_files > 0 && added == 0 && removed == 0 && all_byte_identical,
        any_byte_changed: total_files > 0 && added == 0 && removed == 0 && any_byte_changed,
    }
}

pub fn export_diff_totals(plan: Option<&WritePlan>, targets: &[PathBuf], choices: &Choices) -> Option<ExportDiffTotals> {
    let plan = plan?;
    let included = included_targets(targets, choices);
    let mut diffs = Vec::new();
    if choices.base
        && let Some(base_path) = plan.generated_file()
        && let Some(planned) = plan.files.iter().find(|f| f.path == base_path)
    {
        diffs.push(planned.diff_summary());
    }
    for path in &included {
        if let Some(planned) = plan.files.iter().find(|f| f.path == *path) {
            diffs.push(planned.diff_summary());
        }
    }
    Some(export_diff_totals_from_diffs(diffs))
}

/// `baseStatus`: what the base `[Hitsounds]` card says once previewed.
pub fn base_status_text(replaces: bool) -> &'static str {
    if replaces { "Replaces earlier, backed up" } else { "New difficulty" }
}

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

fn mix_format_label(format: MixFormat) -> &'static str {
    match format {
        MixFormat::Wav16 => "16-bit WAV",
        MixFormat::Wav32f => "32-bit float WAV",
        MixFormat::OggVorbis => "OGG Vorbis",
    }
}

fn single_format_label(format: SingleSampleFormat) -> &'static str {
    match format {
        SingleSampleFormat::Source => "Keep as they are",
        SingleSampleFormat::MatchMixFormat => "Match the mix format",
    }
}

fn addition_only_label(policy: AdditionOnlyNormal) -> &'static str {
    match policy {
        AdditionOnlyNormal::Difficulty => "The difficulty's",
        AdditionOnlyNormal::AdditionsSet => "The additions' set",
        AdditionOnlyNormal::SkinNormal => "Skin normal",
        AdditionOnlyNormal::SkinSoft => "Skin soft",
        AdditionOnlyNormal::SkinDrum => "Skin drum",
        AdditionOnlyNormal::Silent => "Silent",
    }
}

fn tick_policy_label(policy: TickPolicy) -> &'static str {
    match policy {
        TickPolicy::Ignore => "Ignore unmatched ticks",
        TickPolicy::Render => "Render them as slider ticks",
    }
}

fn write_mode_label(mode: ExportWriteMode) -> &'static str {
    match mode {
        ExportWriteMode::Direct => "Into the mapset",
        ExportWriteMode::HitsoundOnly => "Hitsound-only folder",
    }
}

/// Everything a preview depends on (`optionsKey` in `lib/export.js`).
#[derive(Clone, Debug, PartialEq)]
struct PreviewKey {
    source: Option<PathBuf>,
    targets: Vec<PathBuf>,
    choices: Choices,
}

fn preview_is_mine(sent: Option<&(u64, PreviewKey)>, preview: Option<&ExportPreview>, current: &PreviewKey) -> bool {
    sent.is_some_and(|(id, sent_key)| preview.is_some_and(|p| p.id == *id) && sent_key == current)
}

/// The window's state: open, its choices for the map they were read for, debounced preview tracking,
/// listening target, unused-files dry run, and per-file diff drawers.
#[derive(Default)]
pub struct Export {
    pub open: bool,
    was_open: bool,
    choices: Choices,
    for_map: Option<PathBuf>,
    /// The preview this window asked for, and the key it was asked with.
    sent: Option<(u64, PreviewKey)>,
    /// Debounce tracking for automatic preview on open / option / target changes.
    debounce_key: Option<PreviewKey>,
    debounce_at: Option<Instant>,
    /// Write id started by this window, and any immediate action error.
    last_write_id: Option<u64>,
    action_error: Option<String>,
    cache: ExportCache,
    listening_target: Option<PathBuf>,
    listen_saw_playing: bool,
    show_warnings: bool,
    /// The unused-files dry run: running (its answer comes on the channel), or its files.
    dry_run: Option<std::sync::mpsc::Receiver<Result<Vec<dawsu_application::UnusedSampleCandidate>, String>>>,
    dry_run_files: Option<Result<Vec<dawsu_application::UnusedSampleCandidate>, String>>,
    /// Which target cards have their Compare `.osu` drawer expanded.
    open_base_diff: bool,
    open_diffs: HashSet<PathBuf>,
    /// The section each file's Compare `.osu` shows (`""` for all).
    diff_section: HashMap<PathBuf, String>,
}

fn name_of(path: &Path) -> String {
    path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

/// Draws a single-line truncated badge/pill with hover tooltip (`chrome.rs` header pattern).
fn truncated_pill(ui: &mut egui::Ui, text: &str, max_width: f32, fill: Color32, stroke: Stroke, ink: Color32, hover: &str) {
    let budget = (max_width - 16.0).max(24.0);
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), crate::theme::semibold(12.0), ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width(budget);
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let size = vec2((galley.size().x + 16.0).min(max_width.max(40.0)), 24.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect(rect, CornerRadius::same(6), fill, stroke, egui::StrokeKind::Inside);
    ui.painter().galley(egui::pos2(rect.left() + 8.0, rect.center().y - galley.size().y * 0.5), galley, ink);
    if !hover.is_empty() {
        resp.on_hover_text(hover);
    }
}

fn status_badge(ui: &mut egui::Ui, text: &str, fill: Color32, border: Color32, ink: Color32) {
    let g = ui.painter().layout_no_wrap(text.to_string(), crate::theme::semibold(11.0), ink);
    let (rect, _) = ui.allocate_exact_size(vec2(g.size().x + 14.0, 22.0), Sense::hover());
    ui.painter().rect(rect, CornerRadius::same(11), fill, Stroke::new(1.0, border), egui::StrokeKind::Inside);
    ui.painter().galley(egui::pos2(rect.center().x - g.size().x * 0.5, rect.center().y - g.size().y * 0.5), g, ink);
}

fn compact_toggle_button(ui: &mut egui::Ui, label: &str, active: bool) -> egui::Response {
    let p = crate::theme::palette();
    let ink = if active { p.accent_ink } else { p.text };
    let fill = if active { p.accent } else { p.control };
    let g = ui.painter().layout_no_wrap(label.to_string(), crate::theme::semibold(11.0), ink);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 16.0, 24.0), Sense::click());
    let bg = if active { fill } else if resp.hovered() { p.hover } else { fill };
    let border = if active || resp.hovered() { p.accent } else { p.border };
    ui.painter().rect(rect, CornerRadius::same(6), bg, Stroke::new(1.0, border), egui::StrokeKind::Inside);
    ui.painter().galley(egui::pos2(rect.center().x - g.size().x * 0.5, rect.center().y - g.size().y * 0.5), g, ink);
    resp
}

fn diff_toggle_button(ui: &mut egui::Ui, added: usize, removed: usize, open: bool) -> egui::Response {
    let p = crate::theme::palette();
    let mut job = egui::text::LayoutJob::default();
    let font = crate::theme::semibold(11.0);
    let base_ink = if open { p.accent_ink } else { p.text };
    let add_ink = if open { p.accent_ink } else { p.play };
    let rem_ink = if open { p.accent_ink } else { p.error };
    job.append("Diff ", 0.0, egui::TextFormat::simple(font.clone(), base_ink));
    job.append(&format!("+{added}"), 0.0, egui::TextFormat::simple(font.clone(), add_ink));
    job.append(" / ", 0.0, egui::TextFormat::simple(font.clone(), base_ink));
    job.append(&format!("-{removed}"), 0.0, egui::TextFormat::simple(font, rem_ink));
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + 16.0, 24.0), Sense::click());
    let bg = if open { p.accent } else if resp.hovered() { p.hover } else { p.control };
    let border = if open || resp.hovered() { p.accent } else { p.border };
    ui.painter().rect(rect, CornerRadius::same(6), bg, Stroke::new(1.0, border), egui::StrokeKind::Inside);
    ui.painter().galley(egui::pos2(rect.center().x - galley.size().x * 0.5, rect.center().y - galley.size().y * 0.5), galley, base_ink);
    resp
}

fn draw_progress_bar(ui: &mut egui::Ui, pct: u32, height: f32) {
    let p = crate::theme::palette();
    let w = ui.available_width().max(40.0);
    let (rect, _) = ui.allocate_exact_size(vec2(w, height), Sense::hover());
    let radius = CornerRadius::same((height * 0.5).ceil() as u8);
    ui.painter().rect_filled(rect, radius, Color32::from_rgba_unmultiplied(255, 255, 255, 22));
    let frac = (pct.min(100) as f32) / 100.0;
    if frac > 0.0 {
        let fill_rect = egui::Rect::from_min_size(rect.min, vec2((rect.width() * frac).max(height), rect.height()));
        ui.painter().rect_filled(fill_rect, radius, p.play);
    }
}

fn draw_coverage_bins(ui: &mut egui::Ui, bins: &[CoverageBin]) {
    if bins.is_empty() {
        return;
    }
    let p = crate::theme::palette();
    let w = ui.available_width().max(40.0);
    let (rect, _) = ui.allocate_exact_size(vec2(w, 8.0), Sense::hover());
    let gap = 2.0;
    let n = bins.len() as f32;
    let bin_w = ((rect.width() - gap * (n - 1.0)) / n).max(1.5);
    let ok_fill = Color32::from_rgba_unmultiplied(p.play.r(), p.play.g(), p.play.b(), 184);
    let warn_fill = Color32::from_rgb(0xe8, 0xa4, 0x27);
    for (i, bin) in bins.iter().enumerate() {
        let x = rect.left() + i as f32 * (bin_w + gap);
        let r = egui::Rect::from_min_size(egui::pos2(x, rect.top()), vec2(bin_w, rect.height()));
        let fill = match bin {
            CoverageBin::Ok => ok_fill,
            CoverageBin::Warn => warn_fill,
            CoverageBin::Miss => p.error,
        };
        ui.painter().rect_filled(r, CornerRadius::same(2), fill);
    }
}

fn draw_verify_alert(ui: &mut egui::Ui, text: &str) {
    let p = crate::theme::palette();
    egui::Frame::new()
        .fill(Color32::from_rgba_unmultiplied(255, 69, 58, 30))
        .stroke(Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 69, 58, 102)))
        .corner_radius(6)
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(RichText::new(text).size(11.5).color(p.error)).wrap_mode(egui::TextWrapMode::Wrap));
        });
}

fn draw_count_dot(ui: &mut egui::Ui, tone: CountTone, text: &str) {
    let p = crate::theme::palette();
    let dot_colour = match tone {
        CountTone::Matched => p.play,
        CountTone::Unmatched => p.error,
        CountTone::Replaced | CountTone::Kept | CountTone::Muted => p.warning,
        CountTone::Fallback => p.disabled,
    };
    let galley = ui.painter().layout_no_wrap(text.to_string(), egui::FontId::proportional(11.5), p.secondary);
    let size = vec2(11.0 + galley.size().x, galley.size().y.max(14.0));
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().circle_filled(egui::pos2(rect.left() + 3.0, rect.center().y), 3.0, dot_colour);
    ui.painter().galley(egui::pos2(rect.left() + 11.0, rect.center().y - galley.size().y * 0.5), galley, p.secondary);
}

fn close_cleanup(app: &mut Application, export: &mut Export, targets: &[PathBuf]) {
    if export.debounce_at.take().is_some() && choices_valid(&export.choices) && app.document().is_some() {
        let _ = app.request_export_preview(options(&export.choices, targets));
    }
    app.cancel_export_preview();
    if export.listening_target.take().is_some() {
        app.stop_export_listen();
        export.listen_saw_playing = false;
    }
    export.was_open = false;
    export.sent = None;
    export.debounce_key = None;
    export.show_warnings = false;
}

pub fn window(ctx: &egui::Context, app: &mut Application, export: &mut Export) {
    if !export.open {
        if export.was_open {
            let targets = export.cache.refresh_targets(app).to_vec();
            close_cleanup(app, export, &targets);
        }
        return;
    }
    export.was_open = true;
    let p = &crate::theme::palette();
    // The choices the difficulty keeps (`export_choices`), read when another map is shown.
    let path = app.document().map(|d| d.path.clone());
    if export.for_map != path {
        export.for_map = path.clone();
        export.sent = None;
        export.debounce_key = None;
        export.debounce_at = None;
        export.last_write_id = None;
        export.action_error = None;
        export.dry_run = None;
        export.dry_run_files = None;
        export.open_base_diff = false;
        export.open_diffs.clear();
        export.diff_section.clear();
        if export.listening_target.take().is_some() {
            app.stop_export_listen();
            export.listen_saw_playing = false;
        }
        let saved = app.document().and_then(|d| d.export_choices()).cloned();
        export.choices = saved.map_or_else(Choices::default, |c| Choices {
            left_out: c.left_out,
            match_within: c.match_within,
            copy_volumes: c.copy_volumes,
            later_wins: c.later_wins,
            base: c.base,
            slider_audio: c.slider_audio,
            mix_format: c.mix_format,
            slider_end_mute: c.slider_end_mute,
            fallback_sound: c.fallback_sound,
            auto_fix_staged_mixes: c.auto_fix_staged_mixes,
            write_mode: c.write_mode,
            single_format: c.single_format,
            addition_only_normal: c.addition_only_normal,
            tick_policy: c.tick_policy,
            allow_schema_growth: c.allow_schema_growth,
            auto_cleanup_stale: c.auto_cleanup_stale,
            take_over_samples: c.take_over_samples,
            apply_volume_envelope: c.apply_volume_envelope,
            ..Choices::default()
        });
    }
    let targets = export.cache.refresh_targets(app).to_vec();
    // Sync listening target state with playback and left-out toggles.
    if let Some(target) = export.listening_target.as_ref()
        && export.choices.left_out.contains(&name_of(target))
    {
        app.stop_export_listen();
        export.listening_target = None;
        export.listen_saw_playing = false;
    }
    if export.listening_target.is_some() {
        if app.is_playing() {
            export.listen_saw_playing = true;
        } else if export.listen_saw_playing {
            export.listening_target = None;
            export.listen_saw_playing = false;
        }
    }
    let version_name = app.document().and_then(|d| d.file.value("Metadata", "Version"));
    let title = dawsu_application::desktop_services::export_title_from_parts(app.document().map(|d| d.title.as_str()), version_name.as_deref());
    let mut open = export.open;
    let mut ask_preview = false;
    let mut ask_export = None;
    let mut toggle_listen: Option<PathBuf> = None;
    let mut stop_listen = false;
    let mut start_dry_run = false;
    if let Some(rx) = &export.dry_run {
        match rx.try_recv() {
            Ok(result) => {
                export.dry_run_files = Some(result);
                export.dry_run = None;
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => export.dry_run = None,
            Err(std::sync::mpsc::TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(100)),
        }
    }

    let current_key = PreviewKey {
        source: path.clone(),
        targets: included_targets(&targets, &export.choices),
        choices: export.choices.clone(),
    };
    let mut spec = crate::chrome::ModalSpec::new("export-window", &title, 1080.0);
    spec.max_height = 680.0;
    spec.radius = 12;
    spec.backdrop_alpha = 148;
    spec.fill = Some(p.canvas);

    struct FooterInfo {
        can_preview: bool,
        can_export: bool,
        count: usize,
        preview_id: Option<u64>,
        disabled_reason: String,
        status_tone: &'static str,
        status_text: String,
        show_refresh_link: bool,
        refresh_label: &'static str,
        warnings: Vec<String>,
    }
    let mut footer_info: Option<FooterInfo> = None;
    let mut needs_poll_repaint = false;

    crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
        m.body(|ui| {
            let Some(document) = app.document() else {
                ui.label("Open a difficulty to export it.");
                return;
            };
            let version = document.composer.history.version();
            let source = document.path.clone();
            let source_name = difficulty_name(&source);
            let source_lanes = document.composer.lanes.len();
            let source_hits = document.composer.hitsounds().moments().len();
            let backups_display = crate::prompts::display_path(&app.backups_folder().to_string_lossy());
            let is_busy = app.is_busy();
            let status = app.export_status();
            let mine = preview_is_mine(export.sent.as_ref(), status.preview, &current_key);
            let preview = status.preview.filter(|_| mine);
            let stale = preview.is_some_and(|pr| status.stale || pr.plan.version != version || pr.plan.source != source);
            let active_preview = preview.filter(|_| !stale);
            let active_plan = active_preview.map(|pr| &pr.plan);
            let c = &mut export.choices;
            let count = included_targets(&targets, c).len() + usize::from(c.base);
            let verify_err = verification_error(active_plan, &targets, c);
            let previewing = status.running || status.waiting || export.debounce_at.is_some();
            if status.running || status.waiting || status.writing {
                needs_poll_repaint = true;
            }
            let valid = choices_valid(c);
            let can_export = active_preview.is_some() && count > 0 && !is_busy && !status.writing && valid && verify_err.is_none();
            let can_preview = !status.running && !status.waiting && count > 0 && valid;

            let summary = export_summary(active_plan, &targets, c);
            let diff_totals = export_diff_totals(active_plan, &targets, c);

            let own_write_error = export.last_write_id.and_then(|wid| {
                (status.write_id == Some(wid) && !status.writing).then_some(status.write_error).flatten()
            });
            let own_written = export.last_write_id.and_then(|wid| {
                (status.write_id == Some(wid) && !status.writing && status.write_error.is_none()).then_some(status.written).flatten()
            });
            let problems: Vec<String> = if active_preview.is_some() {
                status.problems.iter().map(|pr| format!("{} · {}", name_of(&pr.target), pr.message)).collect()
            } else {
                Vec::new()
            };

            let (status_tone, status_text, show_refresh_link, refresh_label) = if let Some(err) = export.action_error.as_deref() {
                ("error", err.to_string(), true, "Preview again")
            } else if let Some(err) = own_write_error {
                ("error", err.to_string(), true, "Preview again")
            } else if status.writing {
                ("busy", "Writing…".to_string(), false, "Refresh")
            } else if status.running || status.waiting {
                let text = match status.progress {
                    Some((done, total)) => format!("Previewing {done}/{total}…"),
                    None => "Previewing…".to_string(),
                };
                ("busy", text, false, "Refresh")
            } else if export.debounce_at.is_some() {
                ("busy", "Updating preview…".to_string(), false, "Refresh")
            } else if let Some(err) = status.error {
                ("error", err.to_string(), true, "Preview again")
            } else if stale {
                let text = match status.stale_reason {
                    Some(Stale::MergeSettings) => "Merge settings changed since preview",
                    _ => "Map changed since preview",
                };
                ("stale", text.to_string(), true, "Refresh")
            } else if let Some(err) = verify_err.as_deref() {
                ("error", err.to_string(), true, "Preview again")
            } else if let Some(written) = own_written {
                (
                    "ok",
                    format!("Wrote {written} {}. Backups in {backups_display}.", if written == 1 { "file" } else { "files" }),
                    false,
                    "Refresh",
                )
            } else if let Some(first) = problems.first() {
                ("warning", first.clone(), false, "Refresh")
            } else {
                ("", String::new(), false, "Refresh")
            };

            let disabled_reason = if verify_err.is_some() {
                "Read-back check failed — Export blocked".into()
            } else if count == 0 {
                "Include at least one difficulty to export".into()
            } else if !valid {
                "Fix invalid matching options first".into()
            } else if status.writing || is_busy {
                "Wait for the current job to finish".into()
            } else if stale {
                "Preview is out of date — refresh first".into()
            } else {
                "Waiting for live preview to finish".into()
            };

            footer_info = Some(FooterInfo {
                can_preview,
                can_export,
                count,
                preview_id: active_preview.map(|pr| pr.id),
                disabled_reason,
                status_tone,
                status_text,
                show_refresh_link,
                refresh_label,
                warnings: problems,
            });

            // Two-column layout: scrollable left main (options + per-target cards) + right Review pane.
            let inner_w = ui.available_width();
            let warnings_h = if export.show_warnings && footer_info.as_ref().is_some_and(|i| !i.warnings.is_empty()) { 134.0 } else { 0.0 };
            let body_h = (ui.available_height() - warnings_h).clamp(200.0, 560.0);
            let gap = 12.0;
            let side_w = (inner_w * 0.34).clamp(260.0, 350.0);
            let main_w = (inner_w - side_w - gap).max(280.0);

            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;

                // LEFT COLUMN: source + options + per-target review cards + dry run.
                ui.allocate_ui_with_layout(vec2(main_w, body_h), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                    ui.set_max_width(main_w);
                    egui::ScrollArea::vertical()
                        .id_salt("export-main-col")
                        .max_height(body_h)
                        .auto_shrink(false)
                        .show(ui, |ui| {
                            let col_w = (ui.available_width() - 4.0).max(200.0);
                            ui.set_max_width(col_w);
                            ui.spacing_mut().item_spacing.y = 10.0;

                            // 1. Source & Matching/Output Options card (strictly bounded inside col_w).
                            draw_options_card(ui, c, &source_name, source_lanes, source_hits, col_w);

                            // 2. Per-target review cards (Base + every sibling difficulty).
                            ui.label(RichText::new("Difficulties").size(13.0).family(crate::theme::semi_family()));

                            draw_base_card(
                                ui,
                                c,
                                active_plan,
                                previewing,
                                col_w,
                                &mut export.open_base_diff,
                                &mut export.diff_section,
                            );

                            if targets.is_empty() {
                                ui.label(RichText::new("This mapset has no other difficulties to copy into.").color(p.muted));
                            }
                            for target in &targets {
                                draw_target_card(
                                    ui,
                                    target,
                                    c,
                                    active_plan,
                                    previewing,
                                    col_w,
                                    export.listening_target.as_deref() == Some(target.as_path()),
                                    &mut toggle_listen,
                                    &mut export.open_diffs,
                                    &mut export.diff_section,
                                );
                            }

                            // 3. Unused files dry-run.
                            draw_dry_run(ui, &export.dry_run, &export.dry_run_files, &mut start_dry_run);
                        });
                });

                ui.add_space(gap);

                // RIGHT COLUMN: ExportReviewPane (live summary + read-back verification + write card + mixes/warnings).
                ui.allocate_ui_with_layout(vec2(side_w, body_h), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                    ui.set_max_width(side_w);
                    egui::ScrollArea::vertical()
                        .id_salt("export-review-pane")
                        .max_height(body_h)
                        .auto_shrink(false)
                        .show(ui, |ui| {
                            let pane_w = (ui.available_width() - 4.0).max(200.0);
                            ui.set_max_width(pane_w);
                            ui.spacing_mut().item_spacing.y = 10.0;
                            draw_review_pane(ui, c, active_preview, &summary, diff_totals.as_ref(), pane_w);
                        });
                });
            });

            // Optional expandable warnings drawer above the footer.
            if export.show_warnings
                && let Some(info) = footer_info.as_ref()
                && !info.warnings.is_empty()
            {
                ui.add_space(6.0);
                egui::Frame::new()
                    .fill(p.panel)
                    .stroke(Stroke::new(1.0, Color32::from_rgba_unmultiplied(239, 193, 106, 95)))
                    .corner_radius(8)
                    .inner_margin(egui::Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        egui::ScrollArea::vertical().id_salt("export-warnings-list").max_height(110.0).show(ui, |ui| {
                            for msg in &info.warnings {
                                ui.add(egui::Label::new(RichText::new(format!("• {msg}")).small().color(p.text)).wrap_mode(egui::TextWrapMode::Wrap));
                            }
                        });
                    });
            }
        });

        let mut close_now = false;
        m.footer(|ui| {
            if export.listening_target.is_some() && crate::chrome::secondary_button(ui, "Stop listening", true).clicked() {
                stop_listen = true;
            }
            if let Some(info) = footer_info.as_ref() {
                if !info.warnings.is_empty() {
                    let w_label = format!("{} {}", info.warnings.len(), if info.warnings.len() == 1 { "warning" } else { "warnings" });
                    if compact_toggle_button(ui, &w_label, export.show_warnings).clicked() {
                        export.show_warnings = !export.show_warnings;
                    }
                }
                if !info.status_text.is_empty() {
                    let colour = match info.status_tone {
                        "error" => p.error,
                        "stale" | "warning" => p.warning,
                        "ok" => p.play,
                        "busy" => p.accent,
                        _ => p.secondary,
                    };
                    let show_link = info.show_refresh_link && info.can_preview;
                    let right_reserve = if show_link { 400.0 } else { 310.0 };
                    let budget = (ui.available_width() - right_reserve).max(80.0);
                    let mut job = egui::text::LayoutJob::simple_singleline(info.status_text.clone(), egui::FontId::proportional(12.0), colour);
                    job.wrap = egui::text::TextWrapping::truncate_at_width(budget);
                    let galley = ui.fonts_mut(|f| f.layout_job(job));
                    ui.label(galley).on_hover_text(&info.status_text);
                }
                if info.show_refresh_link && info.can_preview && ui.link(RichText::new(info.refresh_label).size(12.0).color(p.accent)).clicked() {
                    ask_preview = true;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if let Some(info) = footer_info.as_ref() {
                    let label = export_label(info.count);
                    if crate::chrome::primary_button(ui, &label, info.can_export)
                        .on_disabled_hover_text(&info.disabled_reason)
                        .clicked()
                    {
                        ask_export = info.preview_id;
                    }
                    if crate::chrome::secondary_button(ui, "Refresh", info.can_preview)
                        .on_hover_text("Re-run live preview now")
                        .clicked()
                    {
                        ask_preview = true;
                    }
                }
                if crate::chrome::secondary_button(ui, "Close", true).clicked() {
                    close_now = true;
                }
            });
        });
        if close_now {
            m.close();
        }
    });

    export.open = open;
    if !export.open {
        close_cleanup(app, export, &targets);
        return;
    }

    // Debounced automatic preview whenever Export opens or options/targets change.
    let key_after = PreviewKey {
        source: path.clone(),
        targets: included_targets(&targets, &export.choices),
        choices: export.choices.clone(),
    };
    let has_targets = !key_after.targets.is_empty() || export.choices.base;
    let can_run_preview = has_targets && choices_valid(&export.choices) && path.is_some();
    if export.debounce_key.as_ref() != Some(&key_after) {
        export.sent = None;
        export.action_error = None;
        export.debounce_key = Some(key_after.clone());
        if can_run_preview {
            export.debounce_at = Some(Instant::now() + Duration::from_millis(PREVIEW_DEBOUNCE_MS));
            ctx.request_repaint_after(Duration::from_millis(PREVIEW_DEBOUNCE_MS + 15));
        } else {
            export.debounce_at = None;
        }
    } else if !ask_preview
        && let Some(deadline) = export.debounce_at
    {
        let now = Instant::now();
        if now >= deadline {
            export.debounce_at = None;
            if can_run_preview {
                ask_preview = true;
            }
        } else {
            ctx.request_repaint_after(deadline.saturating_duration_since(now) + Duration::from_millis(10));
        }
    }

    if start_dry_run {
        match app.plan_sweep_snapshot() {
            Some(snapshot) => {
                let (tx, rx) = std::sync::mpsc::channel();
                let ctx = ctx.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(dawsu_application::run_plan_sweep(snapshot));
                    ctx.request_repaint();
                });
                export.dry_run = Some(rx);
            }
            None => export.dry_run_files = Some(Ok(Vec::new())),
        }
    }
    if ask_preview && can_run_preview {
        export.debounce_at = None;
        export.debounce_key = Some(key_after.clone());
        let opts = options(&export.choices, &targets);
        match app.request_export_preview(opts) {
            Ok(id) => {
                export.sent = Some((id, key_after));
                export.action_error = None;
                ctx.request_repaint_after(Duration::from_millis(100));
            }
            Err(error) => export.action_error = Some(error),
        }
    }
    if let Some(id) = ask_export
        && export.sent.is_some()
    {
        match app.run_export(id) {
            Ok(write_id) => {
                export.last_write_id = Some(write_id);
                export.action_error = None;
                ctx.request_repaint_after(Duration::from_millis(100));
            }
            Err(error) => export.action_error = Some(error),
        }
    }
    if stop_listen {
        app.stop_export_listen();
        export.listening_target = None;
        export.listen_saw_playing = false;
    } else if let Some(target) = toggle_listen {
        if export.listening_target.as_ref() == Some(&target) {
            app.stop_export_listen();
            export.listening_target = None;
            export.listen_saw_playing = false;
        } else {
            match app.listen_export_target(&target) {
                Ok(()) => {
                    export.listening_target = Some(target);
                    export.listen_saw_playing = false;
                }
                Err(error) => export.action_error = Some(error),
            }
        }
    }
    if needs_poll_repaint {
        ctx.request_repaint_after(Duration::from_millis(100));
    }
}

fn draw_options_card(ui: &mut egui::Ui, c: &mut Choices, source_name: &str, lanes: usize, hits: usize, col_w: f32) {
    let p = crate::theme::palette();
    egui::Frame::new()
        .fill(Color32::from_rgba_unmultiplied(90, 200, 250, 15))
        .stroke(Stroke::new(1.0, Color32::from_rgba_unmultiplied(90, 200, 250, 72)))
        .corner_radius(8)
        .inner_margin(12)
        .show(ui, |ui| {
            let inner = (col_w - 24.0).max(160.0);
            ui.set_width(inner);
            ui.set_max_width(inner);
            ui.spacing_mut().item_spacing.y = 8.0;

            ui.horizontal(|ui| {
                truncated_pill(ui, source_name, (inner - 180.0).max(120.0), p.selected, Stroke::NONE, p.text, source_name);
                ui.label(RichText::new("Source").size(12.0).color(p.muted));
                ui.label(
                    RichText::new(format!(
                        "{lanes} {} · {hits} {}",
                        if lanes == 1 { "lane" } else { "lanes" },
                        if hits == 1 { "hit" } else { "hits" }
                    ))
                    .size(11.5)
                    .color(p.muted),
                );
            });

            // Matching options (flat inside horizontal_wrapped so nothing ever overruns the column).
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(10.0, 6.0);
                ui.label("Match within");
                ui.add(egui::DragValue::new(&mut c.match_within).range(0.0..=1000.0).speed(0.5).suffix(" ms"));
                ui.checkbox(&mut c.copy_volumes, "Copy volumes");
                ui.checkbox(&mut c.later_wins, "Later moment wins")
                    .on_hover_text("Off: combine all source hits in the match window. On: the later moment replaces earlier ones.");
                ui.checkbox(&mut c.auto_fix_staged_mixes, "Auto-fix samples")
                    .on_hover_text("Trim leading silence and pad samples shorter than 25 ms to meet osu! Ranking Criteria.");
            });

            // Format & destination row.
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(10.0, 6.0);
                egui::ComboBox::from_id_salt("export-mix-format")
                    .width(120.0)
                    .selected_text(mix_format_label(c.mix_format))
                    .show_ui(ui, |ui| {
                        for format in [MixFormat::Wav16, MixFormat::Wav32f, MixFormat::OggVorbis] {
                            ui.selectable_value(&mut c.mix_format, format, mix_format_label(format));
                        }
                    });
                egui::ComboBox::from_id_salt("export-write-mode")
                    .width(142.0)
                    .selected_text(write_mode_label(c.write_mode))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut c.write_mode, ExportWriteMode::Direct, write_mode_label(ExportWriteMode::Direct));
                        ui.selectable_value(&mut c.write_mode, ExportWriteMode::HitsoundOnly, write_mode_label(ExportWriteMode::HitsoundOnly));
                    });
                if c.write_mode == ExportWriteMode::HitsoundOnly {
                    let tip = c
                        .hitsound_only_dir
                        .as_ref()
                        .map_or_else(|| "Default: a folder beside the mapset".to_string(), |d| crate::prompts::display_path(&d.to_string_lossy()));
                    let btn = if c.hitsound_only_dir.is_some() { "Change folder…" } else { "Choose folder…" };
                    if ui.small_button(btn).on_hover_text(tip).clicked()
                        && let Some(folder) = rfd::FileDialog::new().set_title("Hitsound-only folder").pick_folder()
                    {
                        c.hitsound_only_dir = Some(folder);
                    }
                }
            });

            // Slider-end mute & fallback sound row.
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(10.0, 6.0);
                ui.checkbox(&mut c.slider_end_mute.enabled, "Mute un-hit slider ends")
                    .on_hover_text("Set un-hit slider ends to 5% volume. Ends with a matched hitsound are never muted.");
                ui.label(RichText::new("Fallback").color(p.secondary));
                let sets = [(None, "Off"), (Some(SampleSet::Normal), "Normal"), (Some(SampleSet::Soft), "Soft"), (Some(SampleSet::Drum), "Drum")];
                let now = c.fallback_sound.as_ref().map(|f| f.set);
                let shown = sets.iter().find(|(s, _)| *s == now).map_or("Off", |(_, n)| *n);
                egui::ComboBox::from_id_salt("export-fallback-set")
                    .width(78.0)
                    .selected_text(shown)
                    .show_ui(ui, |ui| {
                        for (set, name) in sets {
                            if ui.selectable_label(set == now, name).clicked() {
                                let volume = c.fallback_sound.as_ref().map_or(80, |f| f.volume);
                                c.fallback_sound = set.map(|set| FallbackSound { set, sound: Hitsound::Normal, volume });
                            }
                        }
                    })
                    .response
                    .on_hover_text("Optional hitsound for target objects that did not match any source hit");
                if let Some(fallback) = c.fallback_sound.as_mut() {
                    ui.add(egui::DragValue::new(&mut fallback.volume).range(5..=100).suffix(" %"));
                }
            });

            if c.slider_end_mute.enabled {
                egui::Frame::new()
                    .fill(p.panel)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(6)
                    .inner_margin(egui::Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        let sub_w = (inner - 20.0).max(140.0);
                        ui.set_width(sub_w);
                        ui.set_max_width(sub_w);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                            ui.label("Min length");
                            ui.add(egui::DragValue::new(&mut c.slider_end_mute.min_beats).range(0.0..=64.0).speed(0.05).suffix(" beats"));
                            egui::ComboBox::from_id_salt("export-mute-snap")
                                .width(136.0)
                                .selected_text(divisor_preset(&c.slider_end_mute.divisors))
                                .show_ui(ui, |ui| {
                                    for (name, divisors) in DIVISOR_PRESETS {
                                        if ui.selectable_label(divisor_preset(&c.slider_end_mute.divisors) == name, name).clicked() {
                                            c.slider_end_mute.divisors = divisors.to_vec();
                                        }
                                    }
                                });
                            ui.checkbox(&mut c.slider_end_mute.mute_spinner_ends, "Spinner ends");
                            ui.checkbox(&mut c.slider_end_mute.only_unhit, "Only un-hit ends");
                            ui.label(RichText::new("5% volume · keeps hitsounded ends").small().color(p.muted));
                        });
                    });
            }

            egui::CollapsingHeader::new(RichText::new("Advanced output options").size(12.0).color(p.secondary))
                .id_salt("export-advanced-opts")
                .show(ui, |ui| {
                    ui.set_max_width((inner - 12.0).max(140.0));
                    egui::Grid::new("export-adv-grid").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
                        ui.label(RichText::new("Single samples").small().color(p.secondary));
                        egui::ComboBox::from_id_salt("export-single-fmt")
                            .width(164.0)
                            .selected_text(single_format_label(c.single_format))
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut c.single_format, SingleSampleFormat::Source, single_format_label(SingleSampleFormat::Source));
                                ui.selectable_value(&mut c.single_format, SingleSampleFormat::MatchMixFormat, single_format_label(SingleSampleFormat::MatchMixFormat));
                            });
                        ui.end_row();
                        ui.label(RichText::new("Addition-only normal").small().color(p.secondary));
                        egui::ComboBox::from_id_salt("export-addition-only")
                            .width(164.0)
                            .selected_text(addition_only_label(c.addition_only_normal))
                            .show_ui(ui, |ui| {
                                for policy in [
                                    AdditionOnlyNormal::Difficulty,
                                    AdditionOnlyNormal::AdditionsSet,
                                    AdditionOnlyNormal::SkinNormal,
                                    AdditionOnlyNormal::SkinSoft,
                                    AdditionOnlyNormal::SkinDrum,
                                    AdditionOnlyNormal::Silent,
                                ] {
                                    ui.selectable_value(&mut c.addition_only_normal, policy, addition_only_label(policy));
                                }
                            });
                        ui.end_row();
                        ui.label(RichText::new("Slider ticks").small().color(p.secondary));
                        egui::ComboBox::from_id_salt("export-tick-policy")
                            .width(164.0)
                            .selected_text(tick_policy_label(c.tick_policy))
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut c.tick_policy, TickPolicy::Ignore, tick_policy_label(TickPolicy::Ignore));
                                ui.selectable_value(&mut c.tick_policy, TickPolicy::Render, tick_policy_label(TickPolicy::Render));
                            });
                        ui.end_row();
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(12.0, 4.0);
                        ui.checkbox(&mut c.allow_schema_growth, "Allow new custom indexes");
                        ui.checkbox(&mut c.auto_cleanup_stale, "Archive stale dawsu! mixes");
                        ui.checkbox(&mut c.take_over_samples, "Archive unused mapper samples (backed up)");
                        ui.checkbox(&mut c.apply_volume_envelope, "Apply volume envelope");
                    });
                });
        });
}

fn draw_base_card(
    ui: &mut egui::Ui,
    c: &mut Choices,
    plan: Option<&WritePlan>,
    previewing: bool,
    col_w: f32,
    open_diff: &mut bool,
    diff_section: &mut HashMap<PathBuf, String>,
) {
    let p = crate::theme::palette();
    let planned = plan.and_then(|pl| pl.generated_file().and_then(|bp| pl.files.iter().find(|f| f.path == bp)));
    let diff = planned.map(|f| f.diff_summary());
    let verification = planned.and_then(|f| f.verification());
    let border = if c.base && verification.is_some_and(|v| !v.passed) {
        Color32::from_rgba_unmultiplied(255, 69, 58, 128)
    } else {
        p.border
    };
    let fill = if c.base { p.panel } else { p.chrome };
    egui::Frame::new().fill(fill).stroke(Stroke::new(1.0, border)).corner_radius(8).inner_margin(12).show(ui, |ui| {
        let inner = (col_w - 24.0).max(160.0);
        ui.set_width(inner);
        ui.set_max_width(inner);
        ui.spacing_mut().item_spacing.y = 6.0;

        ui.horizontal(|ui| {
            truncated_pill(ui, BASE_NAME, 120.0, p.selected, Stroke::NONE, if c.base { p.text } else { p.muted }, "Base [Hitsounds] difficulty");
            ui.label(RichText::new("Base difficulty").size(12.0).color(p.muted));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if crate::chrome::switch(ui, c.base).on_hover_text("Include the base hitsound difficulty").clicked() {
                    c.base = !c.base;
                }
                if c.base {
                    if let Some(v) = verification {
                        if v.passed {
                            status_badge(ui, "✓ Verified", Color32::from_rgba_unmultiplied(52, 199, 89, 36), Color32::from_rgba_unmultiplied(52, 199, 89, 97), p.play);
                        } else {
                            status_badge(ui, "✕ Check failed", Color32::from_rgba_unmultiplied(255, 69, 58, 41), Color32::from_rgba_unmultiplied(255, 69, 58, 115), p.error);
                        }
                    }
                    if let Some(d) = diff {
                        match file_diff_kind(d) {
                            FileDiffKind::Changed { added, removed } => {
                                if diff_toggle_button(ui, added, removed, *open_diff).clicked() {
                                    *open_diff = !*open_diff;
                                }
                            }
                            FileDiffKind::ByteIdentical => {
                                status_badge(ui, "No .osu changes", p.chrome, p.border, p.muted);
                            }
                            FileDiffKind::LineEndingsOnly => {
                                status_badge(ui, "Line endings only", p.chrome, p.border, p.muted);
                            }
                        }
                    }
                }
            });
        });

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(12.0, 4.0);
            let status_str = if !c.base {
                "Left out"
            } else if let Some(pl) = planned {
                base_status_text(pl.expected.is_some())
            } else if previewing {
                "Previewing…"
            } else {
                ""
            };
            if !status_str.is_empty() {
                ui.label(RichText::new(status_str).size(11.5).color(p.muted));
            }
            ui.add_enabled(c.base, egui::Checkbox::new(&mut c.slider_audio, "Slider slide, whistle and tick audio"));
        });

        if c.base
            && let Some(v) = verification.filter(|v| !v.passed)
        {
            draw_verify_alert(ui, &failure_text(v));
        }

        if c.base
            && let Some(pl) = planned
            && let Some(d) = diff.filter(|d| !d.is_empty())
            && *open_diff
        {
            compare_drawer(ui, &pl.path, d, diff_section);
        }
    });
}

#[expect(clippy::too_many_arguments, reason = "card renders one sibling target with preview, listen and diff drawer state")]
fn draw_target_card(
    ui: &mut egui::Ui,
    target: &Path,
    c: &mut Choices,
    plan: Option<&WritePlan>,
    previewing: bool,
    col_w: f32,
    is_listening: bool,
    toggle_listen: &mut Option<PathBuf>,
    open_diffs: &mut HashSet<PathBuf>,
    diff_section: &mut HashMap<PathBuf, String>,
) {
    let p = crate::theme::palette();
    let file_name = name_of(target);
    let diff_label = difficulty_name(target);
    let on = !c.left_out.contains(&file_name);
    let counts = if on { plan.and_then(|pl| pl.targets.iter().find(|t| t.path == target)) } else { None };
    let planned = if on { plan.and_then(|pl| pl.files.iter().find(|f| f.path == target)) } else { None };
    let diff = planned.map(|f| f.diff_summary());
    let verification = planned.and_then(|f| f.verification());
    let diff_open = open_diffs.contains(target);
    let border = if on && verification.is_some_and(|v| !v.passed) {
        Color32::from_rgba_unmultiplied(255, 69, 58, 128)
    } else {
        p.border
    };
    let fill = if on { p.panel } else { p.chrome };

    egui::Frame::new().fill(fill).stroke(Stroke::new(1.0, border)).corner_radius(8).inner_margin(12).show(ui, |ui| {
        let inner = (col_w - 24.0).max(160.0);
        ui.set_width(inner);
        ui.set_max_width(inner);
        ui.spacing_mut().item_spacing.y = 6.0;

        // Top row: cleanly truncated difficulty pill (with full filename tooltip) + right-aligned actions & switch.
        ui.horizontal(|ui| {
            let right_reserve = if on { 340.0 } else { 44.0 };
            let pill_max = (inner - right_reserve).clamp(88.0, 260.0);
            truncated_pill(ui, &diff_label, pill_max, p.selected, Stroke::NONE, if on { p.text } else { p.muted }, &file_name);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if crate::chrome::switch(ui, on).on_hover_text(format!("Include {diff_label}")).clicked() {
                    if on {
                        c.left_out.push(file_name.clone());
                    } else {
                        c.left_out.retain(|l| *l != file_name);
                    }
                }
                if on {
                    if let Some(v) = verification {
                        if v.passed {
                            status_badge(ui, "✓ Verified", Color32::from_rgba_unmultiplied(52, 199, 89, 36), Color32::from_rgba_unmultiplied(52, 199, 89, 97), p.play);
                        } else {
                            status_badge(ui, "✕ Check failed", Color32::from_rgba_unmultiplied(255, 69, 58, 41), Color32::from_rgba_unmultiplied(255, 69, 58, 115), p.error);
                        }
                    }
                    if let Some(d) = diff {
                        match file_diff_kind(d) {
                            FileDiffKind::Changed { added, removed } => {
                                if diff_toggle_button(ui, added, removed, diff_open).clicked() {
                                    if diff_open {
                                        open_diffs.remove(target);
                                    } else {
                                        open_diffs.insert(target.to_path_buf());
                                    }
                                }
                            }
                            FileDiffKind::ByteIdentical => {
                                status_badge(ui, "No .osu changes", p.chrome, p.border, p.muted);
                            }
                            FileDiffKind::LineEndingsOnly => {
                                status_badge(ui, "Line endings only", p.chrome, p.border, p.muted);
                            }
                        }
                    }
                    let listen_label = if is_listening { "■ Stop" } else { "▶ Listen" };
                    let listen_tip = if is_listening { "Stop preview" } else { "Preview this target difficulty as Export would write it" };
                    if compact_toggle_button(ui, listen_label, is_listening).on_hover_text(listen_tip).clicked() {
                        *toggle_listen = Some(target.to_path_buf());
                    }
                }
            });
        });

        // Counts & coverage percentage row.
        if !on {
            ui.label(RichText::new("Left out · keeps its own hitsounds").size(11.5).color(p.muted));
        } else if let Some(cnt) = counts {
            let pct = target_coverage_pct(cnt);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(12.0, 4.0);
                for (tone, text) in target_count_items(cnt) {
                    draw_count_dot(ui, tone, &text);
                }
                ui.label(RichText::new(format!("{} changed", cnt.changed)).size(11.5).color(p.muted));
                if let Some(pct) = pct {
                    ui.label(RichText::new(format!("{pct}% covered")).size(11.5).family(crate::theme::semi_family()).color(p.secondary));
                }
            });
            let bins = target_coverage_bins(cnt, COVERAGE_BIN_COUNT);
            if !bins.is_empty() {
                draw_coverage_bins(ui, &bins);
            } else if let Some(pct) = pct {
                draw_progress_bar(ui, pct, 4.0);
            }
        } else if previewing {
            ui.label(RichText::new("Previewing…").size(11.5).color(p.muted));
        }

        // Verification failure alert.
        if on
            && let Some(v) = verification.filter(|v| !v.passed)
        {
            draw_verify_alert(ui, &failure_text(v));
        }

        // Expandable Compare .osu drawer (opened via Diff +N / -M button).
        if on
            && let Some(d) = diff.filter(|d| !d.is_empty())
            && open_diffs.contains(target)
        {
            compare_drawer(ui, target, d, diff_section);
        }
    });
}

fn draw_review_pane(
    ui: &mut egui::Ui,
    c: &Choices,
    preview: Option<&ExportPreview>,
    summary: &ExportSummary,
    diff_totals: Option<&ExportDiffTotals>,
    pane_w: f32,
) {
    let p = crate::theme::palette();
    let card_inner = (pane_w - 24.0).max(160.0);

    // 1. Live Export summary card.
    egui::Frame::new().fill(p.chrome).stroke(Stroke::new(1.0, p.border)).corner_radius(8).inner_margin(12).show(ui, |ui| {
        ui.set_width(card_inner);
        ui.set_max_width(card_inner);
        ui.spacing_mut().item_spacing.y = 6.0;

        ui.horizontal(|ui| {
            ui.label(RichText::new("Included").size(12.0).color(p.muted));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{} {}", summary.count, if summary.count == 1 { "difficulty" } else { "difficulties" }))
                        .size(12.5)
                        .family(crate::theme::semi_family()),
                );
            });
        });

        if let Some(dt) = diff_totals.filter(|d| d.total_files > 0) {
            ui.horizontal(|ui| {
                ui.label(RichText::new(".osu diff").size(12.0).color(p.muted));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if dt.added == 0 && dt.removed == 0 {
                        let text = if dt.any_byte_changed { "Line endings only" } else { "No .osu changes" };
                        ui.label(RichText::new(text).size(12.0).family(crate::theme::semi_family()));
                    } else {
                        let mut job = egui::text::LayoutJob::default();
                        let font = crate::theme::semibold(12.0);
                        job.append(&format!("+{}", dt.added), 0.0, egui::TextFormat::simple(font.clone(), p.play));
                        job.append(" / ", 0.0, egui::TextFormat::simple(font.clone(), p.text));
                        job.append(&format!("-{}", dt.removed), 0.0, egui::TextFormat::simple(font.clone(), p.error));
                        job.append(" lines", 0.0, egui::TextFormat::simple(font, p.text));
                        ui.label(job);
                    }
                });
            });
        }

        if let Some(pct) = summary.coverage_pct {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Match coverage").size(12.0).color(p.muted));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(format!("{pct}%")).size(12.5).family(crate::theme::semi_family()));
                });
            });
            draw_progress_bar(ui, pct, 5.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(10.0, 2.0);
                ui.label(RichText::new(format!("{} matched", summary.matched)).size(11.0).color(p.play));
                ui.label(RichText::new(format!("{} unmatched", summary.unmatched)).size(11.0).color(p.error));
                ui.label(RichText::new(format!("{} changed", summary.changed)).size(11.0).color(p.muted));
            });
        }
    });

    // 2. Pre-write Read-back Verification card.
    if let Some(pr) = preview {
        let v = &pr.plan.verification;
        if v.checked_files > 0 || !v.passed {
            let (fill, border, title_ink, title_text) = if v.passed {
                (
                    p.chrome,
                    Color32::from_rgba_unmultiplied(52, 199, 89, 97),
                    p.play,
                    "Read-back check passed",
                )
            } else {
                (
                    Color32::from_rgba_unmultiplied(255, 69, 58, 20),
                    Color32::from_rgba_unmultiplied(255, 69, 58, 128),
                    p.error,
                    "Read-back check failed — Export blocked",
                )
            };
            egui::Frame::new().fill(fill).stroke(Stroke::new(1.0, border)).corner_radius(8).inner_margin(12).show(ui, |ui| {
                ui.set_width(card_inner);
                ui.set_max_width(card_inner);
                ui.spacing_mut().item_spacing.y = 5.0;

                ui.add(egui::Label::new(RichText::new(title_text).size(12.0).family(crate::theme::semi_family()).color(title_ink)).wrap_mode(egui::TextWrapMode::Wrap));
                let meta = if v.passed {
                    format!(
                        "{} {} verified · {} moments · {} slider bodies",
                        v.checked_files,
                        if v.checked_files == 1 { "difficulty" } else { "difficulties" },
                        v.moments_checked,
                        v.bodies_checked
                    )
                } else {
                    format!(
                        "{} of {} {} failed",
                        v.failed_files,
                        v.checked_files,
                        if v.checked_files == 1 { "difficulty" } else { "difficulties" }
                    )
                };
                ui.add(egui::Label::new(RichText::new(meta).size(11.0).color(p.muted)).wrap_mode(egui::TextWrapMode::Wrap));

                if !v.files.is_empty() {
                    egui::CollapsingHeader::new(RichText::new("Check details").size(11.5).color(p.secondary))
                        .id_salt(("export-verify-details", pr.id, v.passed))
                        .default_open(!v.passed)
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 6.0;
                            for file in &v.files {
                                egui::Frame::new()
                                    .fill(p.panel)
                                    .stroke(Stroke::new(1.0, p.border))
                                    .corner_radius(6)
                                    .inner_margin(8)
                                    .show(ui, |ui| {
                                        let file_w = ui.available_width().max(120.0);
                                        ui.set_width(file_w);
                                        ui.set_max_width(file_w);
                                        let shown_name = if file.file_name.is_empty() { name_of(Path::new(&file.path)) } else { file.file_name.clone() };
                                        let mut job = egui::text::LayoutJob::simple_singleline(shown_name, crate::theme::semibold(11.0), p.text);
                                        job.wrap = egui::text::TextWrapping::truncate_at_width((file_w - 4.0).max(80.0));
                                        let g = ui.fonts_mut(|f| f.layout_job(job));
                                        ui.label(g).on_hover_text(crate::prompts::display_path(&file.path));
                                        for check in &file.checks {
                                            let (icon, icon_ink, label_ink, detail_ink) = if check.passed {
                                                ("✓", p.play, p.secondary, p.muted)
                                            } else {
                                                ("✕", p.error, p.error, p.error)
                                            };
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 5.0;
                                                ui.label(RichText::new(icon).size(11.0).color(icon_ink));
                                                let mut cj = egui::text::LayoutJob::default();
                                                cj.append(&check.label, 0.0, egui::TextFormat::simple(crate::theme::semibold(11.0), label_ink));
                                                if !check.detail.is_empty() {
                                                    cj.append("  ", 0.0, egui::TextFormat::simple(egui::FontId::proportional(11.0), detail_ink));
                                                    cj.append(&check.detail, 0.0, egui::TextFormat::simple(egui::FontId::proportional(11.0), detail_ink));
                                                }
                                                ui.add(egui::Label::new(cj).wrap_mode(egui::TextWrapMode::Wrap));
                                            });
                                        }
                                    });
                            }
                        });
                } else if !v.passed
                    && let Some(err) = v.first_error.as_deref()
                {
                    ui.add(egui::Label::new(RichText::new(err).size(11.0).color(p.error)).wrap_mode(egui::TextWrapMode::Wrap));
                }
            });
        }
    }

    // 3. Write to summary card.
    ui.label(RichText::new("Write to").size(12.5).family(crate::theme::semi_family()).color(p.secondary));
    egui::Frame::new().fill(p.control).stroke(Stroke::new(1.0, p.accent)).corner_radius(8).inner_margin(12).show(ui, |ui| {
        ui.set_width(card_inner);
        ui.set_max_width(card_inner);
        if c.write_mode == ExportWriteMode::HitsoundOnly {
            ui.label(RichText::new("Hitsound-only folder").size(12.5).family(crate::theme::semi_family()));
            let folder = c
                .hitsound_only_dir
                .as_ref()
                .map_or_else(|| "dawsu! exports folder".into(), |d| crate::prompts::display_path(&d.to_string_lossy()));
            ui.add(
                egui::Label::new(
                    RichText::new(format!(
                        "Writes a separate folder ({folder}) with the song, samples, and hitsound .osu files. Your mapset folder stays untouched."
                    ))
                    .size(11.5)
                    .color(p.muted),
                )
                .wrap_mode(egui::TextWrapMode::Wrap),
            );
        } else {
            ui.label(RichText::new("Into the mapset").size(12.5).family(crate::theme::semi_family()));
            ui.add(
                egui::Label::new(
                    RichText::new("Updates every included difficulty in place. Each changed file is backed up first.")
                        .size(11.5)
                        .color(p.muted),
                )
                .wrap_mode(egui::TextWrapMode::Wrap),
            );
        }
    });

    // 4. Sample mixes, volumes, warnings and details from the active preview.
    if let Some(pr) = preview {
        let created: Vec<PathBuf> = pr.plan.created_mix_paths().map(Path::to_path_buf).collect();
        let reused: Vec<PathBuf> = pr.plan.reused_mix_paths().map(Path::to_path_buf).collect();
        let volumes = pr.plan.volume_clarity_lines();
        let warnings = pr.plan.sample_warning_lines();

        for (heading, paths) in [
            ("New sample files dawsu! creates", created.as_slice()),
            ("Existing sample files reused", reused.as_slice()),
        ] {
            if !paths.is_empty() {
                ui.label(RichText::new(heading).size(12.0).family(crate::theme::semi_family()).color(p.secondary));
                for path in paths {
                    let fname = name_of(path);
                    let full = crate::prompts::display_path(&path.to_string_lossy());
                    egui::Frame::new().fill(p.chrome).stroke(Stroke::new(1.0, p.border)).corner_radius(6).inner_margin(egui::Margin::symmetric(8, 5)).show(ui, |ui| {
                        ui.set_width((pane_w - 16.0).max(120.0));
                        ui.add(egui::Label::new(RichText::new(&fname).size(11.5)).wrap_mode(egui::TextWrapMode::Wrap)).on_hover_text(full);
                    });
                }
            }
        }

        if !volumes.is_empty() {
            ui.label(RichText::new("Volumes").size(12.0).family(crate::theme::semi_family()).color(p.secondary));
            for line in &volumes {
                ui.add(egui::Label::new(RichText::new(line).size(11.5).color(p.muted)).wrap_mode(egui::TextWrapMode::Wrap));
            }
        }

        if !warnings.is_empty() {
            egui::Frame::new()
                .fill(Color32::from_rgba_unmultiplied(239, 193, 106, 20))
                .stroke(Stroke::new(1.0, Color32::from_rgba_unmultiplied(239, 193, 106, 90)))
                .corner_radius(8)
                .inner_margin(10)
                .show(ui, |ui| {
                    ui.set_width((pane_w - 20.0).max(120.0));
                    ui.label(RichText::new("Sample warnings").size(12.0).family(crate::theme::semi_family()).color(p.warning));
                    for warning in &warnings {
                        ui.add(egui::Label::new(RichText::new(format!("• {warning}")).size(11.0).color(p.text)).wrap_mode(egui::TextWrapMode::Wrap));
                    }
                });
        }

        for line in pr.plan.details.iter().filter(|d| !volumes.contains(d)) {
            ui.add(egui::Label::new(RichText::new(line).size(11.5).color(p.secondary)).wrap_mode(egui::TextWrapMode::Wrap));
        }
    }
}

fn draw_dry_run(
    ui: &mut egui::Ui,
    dry_run: &Option<std::sync::mpsc::Receiver<Result<Vec<dawsu_application::UnusedSampleCandidate>, String>>>,
    dry_run_files: &Option<Result<Vec<dawsu_application::UnusedSampleCandidate>, String>>,
    start_dry_run: &mut bool,
) {
    let p = crate::theme::palette();
    let found = dry_run_files.as_ref().and_then(|f| f.as_ref().ok()).map(Vec::len);
    let head = match found {
        Some(n) => format!("Unused files dry-run ({n} removable)"),
        None => "Unused files dry-run".into(),
    };
    egui::Frame::new().fill(p.panel).stroke(Stroke::new(1.0, p.border)).corner_radius(8).inner_margin(10).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let collapsing = egui::CollapsingHeader::new(RichText::new(head).size(12.0).color(p.secondary))
            .id_salt("export-dry-run")
            .show(ui, |ui| {
                let busy = dry_run.is_some();
                if crate::chrome::secondary_button(ui, if busy { "Checking…" } else { "Refresh dry-run" }, !busy).clicked() {
                    *start_dry_run = true;
                }
                match dry_run_files {
                    Some(Ok(files)) if files.is_empty() => {
                        ui.label(RichText::new("No unused dawsu! sample files found.").size(12.0).color(p.muted));
                    }
                    Some(Ok(files)) => {
                        egui::ScrollArea::vertical().id_salt("export-dry-run-list").max_height(150.0).show(ui, |ui| {
                            for file in files {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(RichText::new(&file.name).size(12.0));
                                    ui.label(
                                        RichText::new(format!("{} KB · {}", (file.size_bytes / 1024).max(1), file.reason))
                                            .size(11.0)
                                            .color(p.muted),
                                    );
                                });
                            }
                        });
                    }
                    Some(Err(error)) => {
                        ui.add(egui::Label::new(RichText::new(error).color(p.error)).wrap_mode(egui::TextWrapMode::Wrap));
                    }
                    None => {}
                }
            });
        if collapsing.header_response.clicked() && dry_run_files.is_none() && dry_run.is_none() {
            *start_dry_run = true;
        }
    });
}

/// Tauri's `OsuDiffDrawer`: Compare `.osu` with section filter chips and monospace added/removed lines.
fn compare_drawer(ui: &mut egui::Ui, path: &Path, diff: &OsuDiffSummary, sections: &mut HashMap<PathBuf, String>) {
    let p = crate::theme::palette();
    ui.separator();
    let active = sections.entry(path.to_path_buf()).or_default();
    if !diff.sections.iter().any(|s| s.section == *active) {
        active.clear();
    }
    if diff.sections.len() > 1 {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
            if ui.selectable_label(active.is_empty(), "All").clicked() {
                active.clear();
            }
            for s in &diff.sections {
                if ui.selectable_label(*active == s.section, format!("{} +{}/-{}", s.section, s.added, s.removed)).clicked() {
                    *active = s.section.clone();
                }
            }
        });
    }
    egui::Frame::new().fill(p.canvas).stroke(Stroke::new(1.0, p.border)).corner_radius(6).inner_margin(8).show(ui, |ui| {
        ui.set_width(ui.available_width());
        egui::ScrollArea::both().id_salt(("export-diff-scroll", path)).max_height(210.0).show(ui, |ui| {
            let mut last: Option<&str> = None;
            for entry in diff.entries.iter().filter(|e| active.is_empty() || e.section.as_deref().unwrap_or("Header") == active.as_str()) {
                if entry.section.as_deref() != last {
                    last = entry.section.as_deref();
                    if let Some(section) = last {
                        ui.label(RichText::new(section).size(11.0).family(crate::theme::semi_family()).color(p.accent));
                    }
                }
                let added = entry.kind == OsuDiffKind::Added;
                let sign_colour = if added { p.play } else { p.error };
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.label(RichText::new(format!("{:>5}", entry.line)).monospace().size(11.0).color(p.disabled));
                    ui.label(RichText::new(if added { "+" } else { "-" }).monospace().size(11.0).color(sign_colour));
                    ui.label(RichText::new(&entry.text).monospace().size(11.0).color(sign_colour));
                });
            }
            let truncated = if active.is_empty() {
                diff.truncated
            } else {
                diff.sections.iter().find(|s| s.section == *active).map_or(0, |s| s.truncated)
            };
            if truncated > 0 {
                ui.label(
                    RichText::new(format!("… {truncated} more changed {}", if truncated == 1 { "line" } else { "lines" }))
                        .size(11.0)
                        .italics()
                        .color(p.muted),
                );
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_application::output::{ExportFileVerificationEntry, VerificationCheckItem};

    fn sample_counts(path: &str, matched: usize, unmatched: usize, changed: usize) -> TargetCounts {
        TargetCounts {
            path: PathBuf::from(path),
            matched,
            unmatched,
            changed,
            collisions: 0,
            kept_from_silent: 0,
            muted: 0,
            fallback_applied: 0,
        }
    }

    /// `divisorPresetFrom` and `divisorsFromPreset`: a list reads as its preset, any other as Any beat;
    /// `clampFallbackVolume` keeps a fallback between 5 and 100 %, and copy options carry it.
    #[test]
    fn divisor_presets_and_the_fallback_sound_follow_the_js() {
        assert_eq!((divisor_preset(&[]), divisor_preset(&[2, 4]), divisor_preset(&[4, 2]), divisor_preset(&[2, 4, 3, 8, 6, 16, 12])), ("Any beat", "1/2 & 1/4", "Any beat", "Off-beat (not 1/1)"));
        assert_eq!((clamp_fallback_volume(0), clamp_fallback_volume(80), clamp_fallback_volume(120)), (5, 80, 100));
        let fallback = FallbackSound { set: SampleSet::Soft, sound: Hitsound::Normal, volume: 2 };
        let copy = copy_options(&Choices { fallback_sound: Some(fallback), ..Choices::default() });
        assert_eq!(copy.fallback_sound.map(|f| (f.set, f.volume)), Some((SampleSet::Soft, 5)));
        assert_eq!(copy_options(&Choices::default()).fallback_sound, None);
    }

    /// The window's defaults are `defaultChoices` (lib/export.js), and Preview asks with the old Copy
    /// dialog's options plus the window's (`copyOptions`, `previewRequest`).
    #[test]
    fn preview_asks_with_the_js_options() {
        let c = Choices::default();
        assert_eq!((c.match_within, c.copy_volumes, c.later_wins, c.base, c.mix_format, c.write_mode, c.single_format, c.addition_only_normal, c.tick_policy), (5.0, true, false, false, MixFormat::Wav16, ExportWriteMode::Direct, SingleSampleFormat::Source, AdditionOnlyNormal::Difficulty, TickPolicy::Ignore));
        assert!(c.allow_schema_growth && c.auto_cleanup_stale && !c.take_over_samples && c.apply_volume_envelope && !c.auto_fix_staged_mixes);
        let copy = copy_options(&Choices { match_within: 12.0, later_wins: true, copy_volumes: false, ..Choices::default() });
        assert_eq!((copy.leniency, copy.collision_policy, copy.copy_volumes, copy.start_index, copy.copy_body_hitsounds), (12.0, CopyCollisionPolicy::LaterWins, false, 100, true));
        let targets = [PathBuf::from("a/Song [Easy].osu"), PathBuf::from("a/Song [Hard].osu")];
        let asked = options(&Choices { left_out: vec!["Song [Easy].osu".into()], write_mode: ExportWriteMode::Direct, hitsound_only_dir: Some(PathBuf::from("x")), ..Choices::default() }, &targets);
        assert_eq!(asked.targets, [PathBuf::from("a/Song [Hard].osu")]);
        assert_eq!(asked.hitsound_only_dir, None, "a folder only counts in hitsound-only mode");
        assert!(match_within_valid(0.0) && match_within_valid(1000.0) && !match_within_valid(-1.0) && !match_within_valid(f64::NAN));
        assert!(min_beats_valid(0.0) && min_beats_valid(64.0) && !min_beats_valid(-0.1) && !min_beats_valid(65.0) && !min_beats_valid(f64::NAN));
    }

    #[test]
    fn difficulty_name_and_export_label_match_tauri() {
        assert_eq!(difficulty_name(Path::new("dir/Artist - Title (Mapper) [Insane].osu")), "Insane");
        assert_eq!(difficulty_name(Path::new("dir/Artist - Title [Easy] [Extra].OSU")), "Extra");
        assert_eq!(difficulty_name(Path::new("dir/PlainMap.osu")), "PlainMap");
        assert_eq!(difficulty_name(Path::new("dir/日本語 [難しい].osu")), "難しい");
        assert_eq!(export_label(0), "Export");
        assert_eq!(export_label(1), "Export 1 difficulty");
        assert_eq!(export_label(3), "Export 3 difficulties");
        assert_eq!(base_status_text(true), "Replaces earlier, backed up");
        assert_eq!(base_status_text(false), "New difficulty");
    }

    #[test]
    fn export_summary_and_coverage_bins_match_tauri() {
        let targets = [PathBuf::from("a/Song [Easy].osu"), PathBuf::from("a/Song [Hard].osu")];
        let rows = [
            TargetCounts { collisions: 2, kept_from_silent: 1, muted: 3, fallback_applied: 4, ..sample_counts("a/Song [Easy].osu", 8, 2, 7) },
            sample_counts("a/Song [Hard].osu", 10, 0, 9),
        ];
        // No preview yet still reports included count (2 targets + base = 3).
        let before = export_summary_from_counts(None, &targets, &Choices { base: true, ..Choices::default() });
        assert_eq!(before, ExportSummary { count: 3, matched: 0, unmatched: 0, changed: 0, coverage_pct: None });

        // With preview and both included: 18 matched, 2 unmatched -> 90%, 16 changed.
        let both = export_summary_from_counts(Some(&rows), &targets, &Choices::default());
        assert_eq!(both, ExportSummary { count: 2, matched: 18, unmatched: 2, changed: 16, coverage_pct: Some(90) });

        // Leaving Easy out counts only Hard (100% covered).
        let hard_only = export_summary_from_counts(Some(&rows), &targets, &Choices { left_out: vec!["Song [Easy].osu".into()], ..Choices::default() });
        assert_eq!(hard_only, ExportSummary { count: 1, matched: 10, unmatched: 0, changed: 9, coverage_pct: Some(100) });

        // Target count items hide zeros and keep Tauri order.
        let items = target_count_items(&rows[0]);
        assert_eq!(items.len(), 6);
        assert_eq!(items[0], (CountTone::Matched, "8 matched".into()));
        assert_eq!(items[2], (CountTone::Replaced, "2 replaced".into()));
        assert_eq!(items[5], (CountTone::Fallback, "4 fallback".into()));
        assert_eq!(target_count_items(&rows[1]).len(), 2);

        // Coverage bins produce expected length and reflect miss/warn counts.
        let bins = target_coverage_bins(&rows[0], 36);
        assert_eq!(bins.len(), 36);
        assert!(bins.contains(&CoverageBin::Miss));
        assert!(bins.contains(&CoverageBin::Warn));
        assert!(bins.contains(&CoverageBin::Ok));
        assert!(target_coverage_bins(&sample_counts("x", 0, 0, 0), 36).is_empty());
    }

    #[test]
    fn export_diff_totals_distinguish_changes_identical_and_line_endings() {
        let identical = OsuDiffSummary { byte_identical: true, ..Default::default() };
        let crlf_only = OsuDiffSummary { byte_identical: false, added: 0, removed: 0, ..Default::default() };
        let changed = OsuDiffSummary { byte_identical: false, added: 5, removed: 2, ..Default::default() };

        assert_eq!(file_diff_kind(&identical), FileDiffKind::ByteIdentical);
        assert_eq!(file_diff_kind(&crlf_only), FileDiffKind::LineEndingsOnly);
        assert_eq!(file_diff_kind(&changed), FileDiffKind::Changed { added: 5, removed: 2 });

        let all_id = export_diff_totals_from_diffs([&identical, &identical]);
        assert!(all_id.byte_identical && !all_id.any_byte_changed && all_id.total_files == 2 && all_id.changed_files == 0);

        let line_endings = export_diff_totals_from_diffs([&identical, &crlf_only]);
        assert!(!line_endings.byte_identical && line_endings.any_byte_changed && line_endings.added == 0 && line_endings.removed == 0);

        let mixed = export_diff_totals_from_diffs([&identical, &changed]);
        assert_eq!((mixed.added, mixed.removed, mixed.changed_files, mixed.total_files), (5, 2, 1, 2));
        assert!(!mixed.byte_identical && !mixed.any_byte_changed);
    }

    #[test]
    fn verification_errors_block_export_and_format_failure_timestamps() {
        let ok_summary = ExportVerificationSummary {
            passed: true,
            checked_files: 1,
            failed_files: 0,
            moments_checked: 10,
            bodies_checked: 2,
            first_error: None,
            files: vec![],
        };
        assert_eq!(verification_error_from_summary(&ok_summary, &[PathBuf::from("a/Hard.osu")], false), None);

        let fail_summary = ExportVerificationSummary {
            passed: false,
            checked_files: 1,
            failed_files: 1,
            moments_checked: 10,
            bodies_checked: 2,
            first_error: Some("fallback err".into()),
            files: vec![ExportFileVerificationEntry {
                path: "a/Hard.osu".into(),
                file_name: "Hard.osu".into(),
                is_base: false,
                passed: false,
                moments_checked: 10,
                bodies_checked: 2,
                byte_identical: false,
                failure_time_ms: Some(1234.4),
                failure_message: Some("Hitsounds & volumes: Missing clap".into()),
                checks: vec![VerificationCheckItem {
                    id: "hitsounds".into(),
                    label: "Hitsounds & volumes".into(),
                    passed: false,
                    detail: "Missing clap".into(),
                }],
            }],
        };
        let err = verification_error_from_summary(&fail_summary, &[PathBuf::from("a/Hard.osu")], false).unwrap();
        assert!(err.contains("Hard.osu") && err.contains("Missing clap"), "{err}");

        let mut empty_msg_summary = fail_summary;
        empty_msg_summary.files[0].failure_message = Some(String::new());
        let fallback_err = verification_error_from_summary(&empty_msg_summary, &[PathBuf::from("a/Hard.osu")], false).unwrap();
        assert_eq!(fallback_err, "Read-back check failed for Hard.osu: Hitsounds & volumes: Missing clap");

        // failure_text prepends timestamp once, without duplicating if already in detail.
        let report_no_time = FileVerificationReport {
            passed: false,
            failure_time_ms: Some(2500.4),
            failure_message: Some("Missing finish".into()),
            ..Default::default()
        };
        assert_eq!(failure_text(&report_no_time), "2500 ms — Missing finish");
        let report_with_time = FileVerificationReport {
            passed: false,
            failure_time_ms: Some(2500.0),
            failure_message: Some("Mismatch at 2500 ms: Missing finish".into()),
            ..Default::default()
        };
        assert_eq!(failure_text(&report_with_time), "Mismatch at 2500 ms: Missing finish");
    }

    #[test]
    fn options_and_long_target_cards_never_overrun_their_column() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        let mut choices = Choices {
            base: true,
            slider_end_mute: SliderEndMuteOptions { enabled: true, ..SliderEndMuteOptions::default() },
            fallback_sound: Some(FallbackSound { set: SampleSet::Soft, sound: Hitsound::Normal, volume: 80 }),
            ..Choices::default()
        };
        let long_target = PathBuf::from(
            "E:/Maps/Artist - Extremely Long Song Title (Collaborator & Mapper) [Ultra Long Difficulty Version Name That Would Clip Without Truncation].osu",
        );
        let mut toggle_listen = None;
        let mut open_diffs = HashSet::new();
        let mut diff_section = HashMap::new();
        let col_w = 520.0;
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0))),
            ..Default::default()
        };
        let mut used_w = 0.0f32;
        let mut pill_right = 0.0f32;
        let mut listen_left = 0.0f32;
        let mut out = ctx.run_ui(raw, |ui| {
            let p = crate::theme::palette();
            let resp = ui.allocate_ui_with_layout(vec2(col_w, 600.0), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                ui.set_max_width(col_w);
                draw_options_card(ui, &mut choices, "Very Long Source Difficulty Name For Testing", 12, 420, col_w);
                draw_target_card(ui, &long_target, &mut choices, None, false, col_w, false, &mut toggle_listen, &mut open_diffs, &mut diff_section);
                // Verify worst-case populated top row (long pill + Switch + Check failed + No .osu changes + Listen) never overlaps.
                let inner = col_w - 24.0;
                ui.allocate_ui_with_layout(vec2(inner, 28.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    let pill_max = (inner - 340.0).clamp(88.0, 260.0);
                    let pill_resp = ui.scope(|ui| {
                        truncated_pill(ui, "Ultra Long Difficulty Version Name That Would Clip Without Truncation", pill_max, p.selected, Stroke::NONE, p.text, "tip");
                    });
                    pill_right = pill_resp.response.rect.right();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let _ = crate::chrome::switch(ui, true);
                        status_badge(ui, "✕ Check failed", Color32::from_rgba_unmultiplied(255, 69, 58, 41), Color32::from_rgba_unmultiplied(255, 69, 58, 115), p.error);
                        status_badge(ui, "No .osu changes", p.chrome, p.border, p.muted);
                        listen_left = compact_toggle_button(ui, "▶ Listen", false).rect.left();
                    });
                });
                let busy_counts = TargetCounts {
                    collisions: 4,
                    kept_from_silent: 2,
                    muted: 6,
                    fallback_applied: 3,
                    ..sample_counts("a/Hard.osu", 40, 10, 35)
                };
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(12.0, 4.0);
                    for (tone, text) in target_count_items(&busy_counts) {
                        draw_count_dot(ui, tone, &text);
                    }
                });
            });
            used_w = resp.response.rect.width();
        });
        out.textures_delta.clear();
        assert!(used_w <= col_w + 4.0, "left column overran its width budget: {used_w} > {col_w}");
        assert!(pill_right <= listen_left, "populated top-row badges overlapped pill: pill_right={pill_right} > listen_left={listen_left}");
    }

    #[test]
    fn preview_key_invalidates_stale_choices_and_targets() {
        let key_a = PreviewKey {
            source: Some(PathBuf::from("a/Source.osu")),
            targets: vec![PathBuf::from("a/Hard.osu")],
            choices: Choices::default(),
        };
        let key_b = PreviewKey {
            choices: Choices { match_within: 10.0, ..Choices::default() },
            ..key_a.clone()
        };
        let sent = Some((7, key_a.clone()));
        assert!(!preview_is_mine(sent.as_ref(), None, &key_a), "no preview returned yet");
        assert_ne!(key_a, key_b, "changing an option changes the preview key");
        assert!(!preview_is_mine(sent.as_ref(), None, &key_b));
    }
}

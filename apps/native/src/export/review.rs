//! The Export window's review pane (Tauri `ExportReviewPane`): per-target counts and coverage, the
//! Write to card (first, with the real folder or backups path), the live summary and `.osu` diff
//! totals, the read-back verification card, and the Compare `.osu` drawer.

use super::{Choices, draw_progress_bar, included_targets, name_of, write_feedback::WritePlaces};
use dawsu_application::{
    ExportPreview, ExportWriteMode, StaleCleanupReport,
    export_manifest::StaleCleanupPlan,
    output::{OsuDiffKind, OsuDiffSummary, TargetCounts, WritePlan},
    verdict::{NothingLandedReason, TargetVerdict},
};
use eframe::egui::{self, Color32, RichText, Stroke, vec2};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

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
    let mut items = vec![(CountTone::Matched, format!("{} matched", counts.matched)), (CountTone::Unmatched, format!("{} unmatched", counts.unmatched))];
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
    let miss_bins = if counts.unmatched > 0 { (((counts.unmatched as f64 / total as f64) * bin_count as f64).round() as usize).clamp(1, bin_count) } else { 0 };
    let warn_bins = if warn > 0 {
        let cap = bin_count.saturating_sub(miss_bins);
        if cap == 0 { 0 } else { (((warn as f64 / total as f64) * bin_count as f64).round() as usize).clamp(1, cap) }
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
    pub mute_candidates: usize,
    pub coverage_pct: Option<u32>,
}

/// Computes `ExportSummary` from target count rows (pure, unit-testable).
pub fn export_summary_from_counts(preview_targets: Option<&[TargetCounts]>, targets: &[PathBuf], choices: &Choices) -> ExportSummary {
    let included = included_targets(targets, choices);
    let count = included.len() + usize::from(choices.base);
    let Some(rows) = preview_targets else {
        return ExportSummary { count, matched: 0, unmatched: 0, changed: 0, mute_candidates: 0, coverage_pct: None };
    };
    let (mut matched, mut unmatched, mut changed, mut mute_candidates) = (0usize, 0usize, 0usize, 0usize);
    for path in &included {
        if let Some(row) = rows.iter().find(|r| r.path == *path) {
            matched += row.matched;
            unmatched += row.unmatched;
            changed += row.changed;
            mute_candidates += row.mute_candidates;
        }
    }
    let total = matched + unmatched;
    let coverage_pct = (total > 0).then(|| ((matched as f64 / total as f64) * 100.0).round() as u32);
    ExportSummary { count, matched, unmatched, changed, mute_candidates, coverage_pct }
}

pub fn export_summary(plan: Option<&WritePlan>, targets: &[PathBuf], choices: &Choices) -> ExportSummary {
    export_summary_from_counts(plan.map(|p| p.targets.as_slice()), targets, choices)
}

/// The plain reason a target is not ready, or `None` when its verdict is `Ok`.
pub fn verdict_reason(verdict: &TargetVerdict) -> Option<String> {
    Some(match verdict {
        TargetVerdict::Ok => return None,
        TargetVerdict::ReadBackFailed => "read-back check failed".into(),
        TargetVerdict::Refused => "Copy refused this difficulty".into(),
        TargetVerdict::NotCopied => "hitsounds were not copied".into(),
        TargetVerdict::NothingLanded(NothingLandedReason::TargetEmpty) => "nothing landed: target has no hit objects".into(),
        TargetVerdict::NothingLanded(NothingLandedReason::NothingFits) => "nothing landed: no hit fits on its object".into(),
        // `nearest_ms` is the full distance, not the amount past Match within.
        TargetVerdict::NothingLanded(NothingLandedReason::AllOutsideTolerance { nearest_ms }) => {
            format!("nothing landed: nearest moment is {} ms away, outside Match within", nearest_ms.round())
        }
    })
}

/// "Hard: nothing landed — …" for each included target whose verdict is not `Ok`.
pub fn verdict_warnings(verdicts: &[(PathBuf, TargetVerdict)], choices: &Choices) -> Vec<String> {
    verdicts
        .iter()
        .filter(|(path, _)| !choices.left_out.contains(&name_of(path)))
        .filter_map(|(path, verdict)| verdict_reason(verdict).map(|reason| format!("{}: {reason}", super::difficulty_name(path))))
        .collect()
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

/// Read-only inputs for [`draw_review_pane`], grouped so the pane takes few arguments.
#[derive(Clone, Copy)]
pub(super) struct ReviewPaneInputs<'a> {
    pub c: &'a Choices,
    pub preview: Option<&'a ExportPreview>,
    pub summary: &'a ExportSummary,
    pub diff_totals: Option<&'a ExportDiffTotals>,
    pub places: &'a WritePlaces,
    pub bancho_budget: Option<(Option<u64>, u64)>,
    pub pane_w: f32,
}

pub(super) fn draw_review_pane(ui: &mut egui::Ui, inputs: ReviewPaneInputs<'_>, moments: &mut super::review_list::ReviewList) -> Option<f64> {
    let ReviewPaneInputs { c, preview, summary, diff_totals, places, bancho_budget, pane_w } = inputs;
    let p = crate::theme::palette();
    let card_inner = (pane_w - 24.0).max(160.0);

    // 1. Write to card first (ui-spec WRITE TO), with the real folder or backups path before Export.
    ui.label(RichText::new("Write to").size(12.5).family(crate::theme::semi_family()).color(p.secondary));
    egui::Frame::new().fill(p.control).stroke(Stroke::new(1.0, p.accent)).corner_radius(crate::theme::RADIUS_PANEL).inner_margin(12).show(ui, |ui| {
        ui.set_width(card_inner);
        ui.set_max_width(card_inner);
        let (title, text) = if c.write_mode == ExportWriteMode::HitsoundOnly {
            ("Hitsound-only folder", "Writes a separate folder with the song, samples, and hitsound .osu files. Your mapset folder stays untouched.")
        } else {
            ("Into the mapset", "Updates every included difficulty in place. Each changed file is backed up first.")
        };
        ui.label(RichText::new(title).size(12.5).family(crate::theme::semi_family()));
        ui.add(egui::Label::new(RichText::new(text).size(11.5).color(p.muted)).wrap_mode(egui::TextWrapMode::Wrap));
        ui.add(egui::Label::new(RichText::new(places.card_line(c.write_mode)).size(11.5).color(p.secondary)).wrap_mode(egui::TextWrapMode::Wrap));
    });

    // 2. Live Export summary card.
    egui::Frame::new().fill(p.chrome).stroke(Stroke::new(1.0, p.border)).corner_radius(crate::theme::RADIUS_PANEL).inner_margin(12).show(ui, |ui| {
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

        // Default sound copies are held back unless chosen: say so here, not only at the bottom.
        if let Some(text) = preview.and_then(|pr| super::default_copies::summary_text(&pr.default_copies, &pr.write_copies)) {
            ui.horizontal(|ui| {
                ui.label(RichText::new(super::default_copies::TITLE).size(12.0).color(p.muted));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(text).size(12.5).family(crate::theme::semi_family()))
                        .on_hover_text("Choose Write the copy or Leave it out under Default sound copies below.");
                });
            });
        }

        if let Some((projected, limit)) = bancho_budget {
            let note = if c.write_mode == ExportWriteMode::HitsoundOnly {
                "Hitsound-only folder, mapset unchanged"
            } else {
                "Projected post-export mapset total (new mixes minus archived stale files)"
            };
            ui.scope(|ui| {
                crate::budget_bar::show_bancho_budget_bar(ui, "Projected .osz (est. uncompressed)", projected, limit, None);
            })
            .response
            .on_hover_text(note);
        }
    });

    // 3. Pre-write Read-back Verification card.
    if let Some(pr) = preview {
        let v = &pr.plan.verification;
        if v.checked_files > 0 || !v.passed {
            // Q2: a target where nothing landed warns but never blocks Export.
            let warnings = if v.passed { verdict_warnings(&pr.plan.target_verdicts(), c) } else { Vec::new() };
            let (fill, border, title_ink, title_text) = if !warnings.is_empty() {
                (
                    Color32::from_rgba_unmultiplied(255, 159, 10, 20),
                    Color32::from_rgba_unmultiplied(255, 159, 10, 128),
                    p.warning,
                    "Some difficulties got no hitsounds",
                )
            } else if v.passed {
                (p.chrome, Color32::from_rgba_unmultiplied(52, 199, 89, 97), p.play, "Read-back check passed")
            } else {
                (
                    Color32::from_rgba_unmultiplied(255, 69, 58, 20),
                    Color32::from_rgba_unmultiplied(255, 69, 58, 128),
                    p.error,
                    "Read-back check failed. Export blocked.",
                )
            };
            egui::Frame::new().fill(fill).stroke(Stroke::new(1.0, border)).corner_radius(crate::theme::RADIUS_PANEL).inner_margin(12).show(ui, |ui| {
                ui.set_width(card_inner);
                ui.set_max_width(card_inner);
                ui.spacing_mut().item_spacing.y = 5.0;

                ui.add(
                    egui::Label::new(RichText::new(title_text).size(12.0).family(crate::theme::semi_family()).color(title_ink))
                        .wrap_mode(egui::TextWrapMode::Wrap),
                );
                for warning in &warnings {
                    ui.add(egui::Label::new(RichText::new(warning).size(11.5).color(p.warning)).wrap_mode(egui::TextWrapMode::Wrap));
                }
                let meta = if v.passed {
                    format!(
                        "{} {} verified · {} moments · {} slider bodies",
                        v.checked_files,
                        if v.checked_files == 1 { "difficulty" } else { "difficulties" },
                        v.moments_checked,
                        v.bodies_checked
                    )
                } else {
                    format!("{} of {} {} failed", v.failed_files, v.checked_files, if v.checked_files == 1 { "difficulty" } else { "difficulties" })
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
                                    .corner_radius(crate::theme::RADIUS_PANEL)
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
                                            let (icon, icon_ink, label_ink, detail_ink) =
                                                if check.passed { ("✓", p.play, p.secondary, p.muted) } else { ("✕", p.error, p.error, p.error) };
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

    // 4. Per-moment review list (P3-01 S3); a picked row's source time goes back to the caller.
    moments.refresh(preview);
    let jump = moments.draw(ui);

    // 5. Sample mixes, volumes, warnings and details from the active preview.
    if let Some(pr) = preview {
        let created: Vec<PathBuf> = pr.plan.created_mix_paths().map(Path::to_path_buf).collect();
        let reused: Vec<PathBuf> = pr.plan.reused_mix_paths().map(Path::to_path_buf).collect();
        let volumes = pr.plan.volume_clarity_lines();
        let warnings = pr.plan.sample_warning_lines();

        for (heading, paths) in [("New sample files dawsu! creates", created.as_slice()), ("Existing sample files reused", reused.as_slice())] {
            if !paths.is_empty() {
                ui.label(RichText::new(heading).size(12.0).family(crate::theme::semi_family()).color(p.secondary));
                for path in paths {
                    let fname = name_of(path);
                    let full = crate::prompts::display_path(&path.to_string_lossy());
                    egui::Frame::new()
                        .fill(p.chrome)
                        .stroke(Stroke::new(1.0, p.border))
                        .corner_radius(crate::theme::RADIUS_PANEL)
                        .inner_margin(egui::Margin::symmetric(8, 5))
                        .show(ui, |ui| {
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
                .corner_radius(crate::theme::RADIUS_PANEL)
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
    jump
}

/// Tauri's `OsuDiffDrawer`: Compare `.osu` with section filter chips and monospace added/removed lines.
pub(super) fn compare_drawer(ui: &mut egui::Ui, path: &Path, diff: &OsuDiffSummary, sections: &mut HashMap<PathBuf, String>) {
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
    egui::Frame::new().fill(p.canvas).stroke(Stroke::new(1.0, p.border)).corner_radius(crate::theme::RADIUS_PANEL).inner_margin(8).show(ui, |ui| {
        ui.set_width(ui.available_width());
        egui::ScrollArea::both().id_salt(("export-diff-scroll", path)).max_height(210.0).show(ui, |ui| {
            let mut last: Option<&str> = None;
            for entry in diff.entries.iter().filter(|e| active.is_empty() || e.section.as_deref().unwrap_or("Header") == active.as_str()) {
                if entry.section.as_deref() != last {
                    last = entry.section.as_deref();
                    if let Some(section) = last {
                        ui.label(RichText::new(section).size(11.0).family(crate::theme::semi_family()).color(p.accent_text_on(p.canvas)));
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
            let truncated = if active.is_empty() { diff.truncated } else { diff.sections.iter().find(|s| s.section == *active).map_or(0, |s| s.truncated) };
            if truncated > 0 {
                ui.label(
                    RichText::new(format!("… {truncated} more changed {}", if truncated == 1 { "line" } else { "lines" })).size(11.0).italics().color(p.muted),
                );
            }
        });
    });
}

pub(super) const CLEANUP_TITLE: &str = "Moved out of the mapset";
pub(super) const STALE_MIXES: &str = "Stale dawsu! mixes";
pub(super) const MAPPER_SAMPLES: &str = "Unused mapper samples (backed up first)";

/// The review's list of what Export will move to dawsu!'s removed-samples folder: stale
/// dawsu! mixes, and with Archive unused mapper samples the mapper's unused samples. Draws
/// nothing when Export moves and keeps nothing. Counts the dawsu! mixes it keeps, one line each.
pub(super) fn cleanup_section(ui: &mut egui::Ui, plan: &StaleCleanupPlan) {
    let kept = cleanup_kept_lines(plan);
    if plan.stale_mixes.is_empty() && plan.mapper_samples.is_empty() && kept.is_empty() {
        return;
    }
    let p = crate::theme::palette();
    ui.label(RichText::new(CLEANUP_TITLE).size(12.5).family(crate::theme::semi_family()).color(p.secondary));
    for (title, names) in [(STALE_MIXES, &plan.stale_mixes), (MAPPER_SAMPLES, &plan.mapper_samples)] {
        if names.is_empty() {
            continue;
        }
        ui.label(RichText::new(title).size(12.0).color(p.text));
        for name in names {
            ui.add(egui::Label::new(RichText::new(name).size(11.5).color(p.muted)).wrap_mode(egui::TextWrapMode::Wrap));
        }
    }
    for line in kept {
        ui.add(egui::Label::new(RichText::new(line).size(11.5).color(p.muted)).wrap_mode(egui::TextWrapMode::Wrap));
    }
}

/// The lines for the dawsu! mixes the clean-up keeps, only when some are kept.
pub(super) fn cleanup_kept_lines(plan: &StaleCleanupPlan) -> Vec<String> {
    let mixes = |n: usize| if n == 1 { "1 dawsu! mix".to_string() } else { format!("{n} dawsu! mixes") };
    let mut lines = Vec::new();
    if !plan.skipped_modified.is_empty() {
        lines.push(format!("{} kept: changed outside dawsu!", mixes(plan.skipped_modified.len())));
    }
    if !plan.skipped_retained.is_empty() {
        lines.push(format!("{} kept: still played or in undo history", mixes(plan.skipped_retained.len())));
    }
    lines
}

/// The most file names the result line spells out; the rest are counted.
const RESULT_NAMES: usize = 3;

/// The result line after a Direct write: the files the clean-up moved (the first few by name),
/// or why it stopped, and whether it stopped. None when it moved nothing and nothing went wrong.
pub(super) fn cleanup_result_text(report: Option<&StaleCleanupReport>) -> Option<(String, bool)> {
    let report = report?;
    let moved = &report.moved_to_removed;
    let names = moved.iter().take(RESULT_NAMES).cloned().collect::<Vec<_>>().join(", ");
    let more = moved.len().saturating_sub(RESULT_NAMES);
    let moved = match (moved.is_empty(), more) {
        (true, _) => None,
        (false, 0) => Some(format!("Archived: {names}")),
        (false, more) => Some(format!("Archived: {names} and {more} more")),
    };
    let text = match (moved, report.error.as_deref()) {
        (Some(moved), Some(error)) => format!("{moved}. Then stopped: {error}"),
        (Some(moved), None) => moved,
        (None, Some(error)) => format!("Archive stopped: {error}"),
        (None, None) => return None,
    };
    Some((text, report.error.is_some()))
}

/// The row while the clean-up still moves files after the write.
pub(super) const CLEANUP_RUNNING: &str = "Archiving the listed files...";

/// The clean-up row's text: running, or its result once it reported.
pub(super) fn cleanup_row_text(running: bool, report: Option<&StaleCleanupReport>) -> Option<(String, bool)> {
    if running {
        return Some((CLEANUP_RUNNING.to_string(), false));
    }
    cleanup_result_text(report)
}

/// The result line's row under the footer: one line, in the warning color when the clean-up
/// stopped; the full text shows on hover.
pub(super) fn cleanup_result_row(ui: &mut egui::Ui, text: &str, stopped: bool) {
    let p = crate::theme::palette();
    let color = if stopped { p.warning } else { p.secondary };
    ui.add(egui::Label::new(RichText::new(text).size(12.0).color(color)).truncate()).on_hover_text(text);
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    /// The review names each file Export will move, under its list; the result line names
    /// the files the write moved, or why the clean-up stopped.
    #[test]
    fn the_review_and_the_result_name_the_moved_files() {
        let plan = StaleCleanupPlan {
            stale_mixes: vec!["dawsu-mix-old.wav".to_string()],
            mapper_samples: vec!["soft-hitclap9.wav".to_string()],
            skipped_modified: vec!["dawsu-mix-edited.wav".to_string()],
            skipped_retained: Vec::new(),
        };
        let mut harness = Harness::builder()
            .with_size(egui::vec2(600.0, 400.0))
            .with_step_dt(1.0 / 60.0)
            .allow_missing_glyphs()
            .build_ui(move |ui| cleanup_section(ui, &plan));
        harness.run();
        for label in [CLEANUP_TITLE, STALE_MIXES, MAPPER_SAMPLES, "dawsu-mix-old.wav", "soft-hitclap9.wav", "1 dawsu! mix kept: changed outside dawsu!"] {
            assert!(harness.query_by_label(label).is_some(), "{label}");
        }
        assert!(harness.query_by_label_contains("still played").is_none(), "no line for a zero count");
        let mut empty =
            Harness::builder().with_size(egui::vec2(600.0, 400.0)).allow_missing_glyphs().build_ui(|ui| cleanup_section(ui, &StaleCleanupPlan::default()));
        empty.run();
        assert!(empty.query_by_label(CLEANUP_TITLE).is_none(), "nothing to move: no section");
        let kept = StaleCleanupPlan { skipped_retained: vec!["a.wav".into(), "b.wav".into()], ..Default::default() };
        assert_eq!(cleanup_kept_lines(&kept), vec!["2 dawsu! mixes kept: still played or in undo history"]);

        let report = StaleCleanupReport { moved_to_removed: vec!["dawsu-mix-old.wav".into()], ..Default::default() };
        let (text, stopped) = cleanup_result_text(Some(&report)).unwrap();
        assert_eq!((text.as_str(), stopped), ("Archived: dawsu-mix-old.wav", false));
        let mut result =
            Harness::builder().with_size(egui::vec2(600.0, 100.0)).allow_missing_glyphs().build_ui(move |ui| cleanup_result_row(ui, &text, stopped));
        result.run();
        assert!(result.query_by_label_contains("dawsu-mix-old.wav").is_some(), "the result line names the moved file");

        let stopped = StaleCleanupReport { error: Some("Could not archive stale sample: locked".into()), ..report };
        assert_eq!(
            cleanup_result_text(Some(&stopped)),
            Some(("Archived: dawsu-mix-old.wav. Then stopped: Could not archive stale sample: locked".into(), true))
        );
        let many = StaleCleanupReport { moved_to_removed: (1..=5).map(|i| format!("soft-hitclap{}.wav", i + 1)).collect(), ..Default::default() };
        assert_eq!(
            cleanup_result_text(Some(&many)).map(|(text, _)| text).as_deref(),
            Some("Archived: soft-hitclap2.wav, soft-hitclap3.wav, soft-hitclap4.wav and 2 more"),
            "a long list stays one line"
        );
        assert_eq!(cleanup_result_text(Some(&StaleCleanupReport::default())), None);
        assert_eq!(cleanup_result_text(None), None);
        // While the clean-up runs the row says so, and its result replaces it.
        assert_eq!(cleanup_row_text(true, None), Some((CLEANUP_RUNNING.to_string(), false)));
        assert_eq!(cleanup_row_text(false, Some(&many)), cleanup_result_text(Some(&many)));
        let mut running =
            Harness::builder().with_size(egui::vec2(600.0, 100.0)).allow_missing_glyphs().build_ui(|ui| cleanup_result_row(ui, CLEANUP_RUNNING, false));
        running.run();
        assert!(running.query_by_label_contains("Archiving the listed files").is_some());
    }

    fn outside(ms: f64) -> TargetVerdict {
        TargetVerdict::NothingLanded(NothingLandedReason::AllOutsideTolerance { nearest_ms: ms })
    }

    #[test]
    fn verdict_reasons_use_plain_mapper_words() {
        assert_eq!(verdict_reason(&TargetVerdict::Ok), None);
        assert_eq!(
            verdict_reason(&TargetVerdict::NothingLanded(NothingLandedReason::TargetEmpty)).as_deref(),
            Some("nothing landed: target has no hit objects")
        );
        assert_eq!(verdict_reason(&outside(12.4)).as_deref(), Some("nothing landed: nearest moment is 12 ms away, outside Match within"));
        assert!(verdict_reason(&TargetVerdict::ReadBackFailed).is_some());
        assert!(verdict_reason(&TargetVerdict::Refused).is_some());
        assert!(verdict_reason(&TargetVerdict::NotCopied).is_some());
    }

    #[test]
    fn one_nothing_landed_target_among_several_is_not_green() {
        let verdicts = vec![
            (PathBuf::from("m/a - b (c) [Easy].osu"), TargetVerdict::Ok),
            (PathBuf::from("m/a - b (c) [Hard].osu"), TargetVerdict::NothingLanded(NothingLandedReason::TargetEmpty)),
            (PathBuf::from("m/a - b (c) [Insane].osu"), TargetVerdict::Ok),
        ];
        let choices = Choices::default();
        assert_eq!(verdict_warnings(&verdicts, &choices), vec!["Hard: nothing landed: target has no hit objects".to_string()]);
    }

    #[test]
    fn left_out_targets_never_warn() {
        let verdicts = vec![(PathBuf::from("m/a - b (c) [Hard].osu"), outside(30.0))];
        let mut choices = Choices::default();
        assert_eq!(verdict_warnings(&verdicts, &choices).len(), 1);
        choices.left_out.push("a - b (c) [Hard].osu".into());
        assert!(verdict_warnings(&verdicts, &choices).is_empty());
    }
}

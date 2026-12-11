//! Cross-difficulty integrity UI and Import Master HS for the Overview screen (P3-03 S6/S7).
//!
//! Renders per-row integrity badges, live Missing/Extra/Master markers, the Master picker, the
//! findings popup, and the reviewed Import master hitsounds flow through `CopyDialog::start_import`.
//! Read-only in the overview: nothing here edits a difficulty or writes a file until the mapper
//! reviews and applies the Copy plan.

use super::view::Mapping;
use crate::copy_dialog::CopyDialog;
use dawsu_application::Application;
use dawsu_application::mapset_overview::integrity::{MasterPick, RowIntegrity, same_path};
use dawsu_application::mapset_overview::{DiffSummary, MapsetOverview, RowStatus};
use dawsu_application::view::SceneSnapshot;
use dawsu_foundation::{Hitsound, SampleIdentity, SampleSet, SliderSound, Sound};
use dawsu_hitsounding::integrity::{Finding, FindingKind, IntegrityReport};
use eframe::egui::{self, Color32, Rect, RichText, Sense, Stroke, pos2, vec2};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Cap on rows rendered inside the findings popup (plan § 3.4).
const MAX_FINDING_ROWS: usize = 2_000;
/// Frames a pending import waits with nothing under way before being dropped.
const PENDING_IDLE_FRAMES: u8 = 3;

/// Faint red column for Missing moments on child rows.
const MISSING_COLOR: Color32 = Color32::from_rgba_unmultiplied_const(0xe8, 0x4d, 0x74, 120);
/// Hollow yellow diamond for Extra / ChildOnly moments on child rows.
const EXTRA_COLOR: Color32 = Color32::from_rgb(0xf6, 0xc1, 0x5c);
/// Amber column for unresolved pile-up moments on child rows.
const PILE_UP_COLOR: Color32 = Color32::from_rgba_unmultiplied_const(0xff, 0xaa, 0x28, 120);
/// Red downward arrow (`▼`) in the top 6 px of the Master row at every time any child misses.
const MASTER_ARROW_COLOR: Color32 = Color32::from_rgb(0xe8, 0x4d, 0x74);

/// A request to open the reviewed Import Master HS flow (`CopyDialog::start_import`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ImportAsk {
    pub(crate) master: PathBuf,
    pub(crate) targets: Vec<PathBuf>,
}

/// Actions emitted by the Overview integrity UI.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum IntegrityAsk {
    SetMaster(PathBuf),
    Import(ImportAsk),
    Seek(f64),
    Open { path: PathBuf, ms: f64 },
}

/// Waiting for the master difficulty to open before launching `CopyDialog::start_import`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PendingImport {
    pub(crate) master: PathBuf,
    pub(crate) targets: Vec<PathBuf>,
    pub(crate) idle: u8,
}

/// `(overview generation, rows revision, integrity revision)` and the Master row's `▼` times for them.
type MissingCache = ((u64, u64, u64), Arc<[f64]>);

/// Session UI state for integrity popups and pending imports (stored on `overview_screen::State`).
#[derive(Debug, Default)]
pub(crate) struct IntegrityUiState {
    pub(crate) pending_import: Option<PendingImport>,
    pub(crate) open_findings: Option<PathBuf>,
    pub(crate) selected_finding: Option<(PathBuf, usize)>,
    /// `master_missing_times` for the overview's revisions, so a frame never re-sorts.
    missing: Option<MissingCache>,
}

impl IntegrityUiState {
    /// The Master row's `▼` times, rebuilt only when the rows or their reports change.
    pub(crate) fn missing_times(&mut self, ov: &MapsetOverview) -> Arc<[f64]> {
        // Both revisions restart at 0 in another folder; the generation does not.
        let key = (ov.overview_generation, ov.revision, ov.integrity_revision);
        match &self.missing {
            Some((k, times)) if *k == key => times.clone(),
            _ => {
                let times: Arc<[f64]> = master_missing_times(ov).into();
                self.missing = Some((key, times.clone()));
                times
            }
        }
    }

    /// Clears any pending import (e.g. when the Overview is hidden or Keysounds mode starts, m6).
    pub(crate) fn clear_pending_import(&mut self) {
        self.pending_import = None;
    }

    pub(crate) fn prune(&mut self, rows: &[DiffSummary]) {
        if let Some(open) = &self.open_findings
            && !rows.iter().any(|r| same_path(&r.path, open))
        {
            self.open_findings = None;
        }
        if let Some((path, _)) = &self.selected_finding
            && !rows.iter().any(|r| same_path(&r.path, path))
        {
            self.selected_finding = None;
        }
    }
}

/// Drives the pending Import flow once per frame (plan § 3.4, m5, m6).
pub(crate) fn drive_import(app: &mut Application, copy: &mut CopyDialog, scene: Option<&SceneSnapshot>, st: &mut IntegrityUiState, ask: Option<ImportAsk>) {
    if let Some(req) = ask {
        if app.document().is_some_and(|d| same_path(&d.path, &req.master)) {
            if app.is_busy() {
                show_busy_toast();
                st.pending_import = None;
            } else if let Some(scene) = scene {
                *copy = CopyDialog::start_import(scene, &req.targets);
                st.pending_import = None;
            }
            return;
        }
        if app.is_busy() {
            show_busy_toast();
            st.pending_import = None;
            return;
        }
        st.pending_import = Some(PendingImport { master: req.master.clone(), targets: req.targets, idle: 0 });
        app.request_open(req.master);
        return;
    }

    let Some(pending) = st.pending_import.as_mut() else {
        return;
    };
    if let Some(scene) = scene
        && same_path(&scene.path, &pending.master)
        && !app.is_busy()
    {
        let targets = pending.targets.clone();
        st.pending_import = None;
        *copy = CopyDialog::start_import(scene, &targets);
        return;
    }
    if app.is_busy() || app.has_pending_open() {
        pending.idle = 0;
    } else {
        pending.idle += 1;
        if pending.idle >= PENDING_IDLE_FRAMES {
            st.pending_import = None;
        }
    }
}

fn show_busy_toast() {
    crate::toasts::show(crate::toasts::Input { tone: "warning", title: "Busy".into(), body: "Busy — try again in a moment.".into(), ..Default::default() });
}

/// The Master tag on the active master row. A click opens the master menu, so the picker and
/// "Import into all flagged (N)…" take no room in the top bar (plan § 3.4).
pub(crate) fn master_tag(ui: &egui::Ui, tag: Rect, ov: &MapsetOverview) -> Option<IntegrityAsk> {
    let p = crate::theme::palette();
    let resp = ui.interact(tag, egui::Id::unique("overview-master-tag"), Sense::CLICK);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, MASTER_MENU));
    let painter = ui.painter_at(tag);
    painter.rect_filled(tag, 3.0, p.warning);
    painter.text(tag.center(), egui::Align2::CENTER_CENTER, super::MASTER, crate::theme::semibold(10.0), p.accent_ink);
    let resp = resp.on_hover_text("Pick the master difficulty, or import its hitsounds into the flagged difficulties");
    master_menu(&resp, ov)
}

/// The accessible name of the Master tag's menu button.
pub(crate) const MASTER_MENU: &str = "Master difficulty menu";

/// The master menu under `resp`: every readable difficulty to pick as master (session only),
/// then "Import into all flagged (N)…" while a master is active.
fn master_menu(resp: &egui::Response, ov: &MapsetOverview) -> Option<IntegrityAsk> {
    egui::Popup::menu(resp).show(|ui| master_menu_items(ui, ov)).and_then(|r| r.inner)
}

fn master_menu_items(ui: &mut egui::Ui, ov: &MapsetOverview) -> Option<IntegrityAsk> {
    let mut ask = None;
    let p = crate::theme::palette();
    let active_master = ov.master.path();
    let hint = match &ov.master {
        MasterPick::Ambiguous(_) => "Several hitsound difficulties: pick the master",
        MasterPick::None => "Pick a master difficulty to compare against",
        _ => "Master difficulty (this session only)",
    };
    ui.label(RichText::new(hint).size(11.0).color(if active_master.is_some() { p.muted } else { p.warning }));
    for row in ov.rows.iter().filter(|r| r.status == RowStatus::Ready) {
        let is_selected = active_master.is_some_and(|mp| same_path(mp, &row.path));
        if ui.selectable_label(is_selected, &row.version).clicked() && !is_selected {
            ask = Some(IntegrityAsk::SetMaster(row.path.clone()));
        }
    }
    if let Some(master_path) = active_master {
        ui.separator();
        let mut targets = Vec::new();
        let mut blocked_count = 0usize;
        let mut pending_count = 0usize;
        for row in &ov.rows {
            if same_path(&row.path, master_path) {
                continue;
            }
            match &row.integrity {
                RowIntegrity::Pending => pending_count += 1,
                RowIntegrity::Report(r) => {
                    if r.blocking > 0 {
                        blocked_count += 1;
                    } else if r.import_would_change() {
                        targets.push(row.path.clone());
                    }
                }
                _ => {}
            }
        }
        let enabled = pending_count == 0 && !targets.is_empty();
        let label = format!("Import into all flagged ({})…", targets.len());
        let mut tip = if targets.is_empty() {
            "No flagged difficulties can be imported.".to_string()
        } else {
            format!("Open Copy review with {} flagged difficulties pre-ticked.", targets.len())
        };
        if blocked_count > 0 {
            tip.push_str(&format!(" Skips {blocked_count} blocked difficulty(ies) that need a green-line fix first."));
        }
        if pending_count > 0 {
            tip = "Waiting for integrity checks to finish…".to_string();
        }
        let btn = ui.add_enabled(enabled, egui::Button::new(RichText::new(label).size(11.0)));
        if btn.on_hover_text(&tip).on_disabled_hover_text(&tip).clicked() {
            ask = Some(IntegrityAsk::Import(ImportAsk { master: master_path.to_path_buf(), targets }));
        }
    }
    ask
}

/// Draws the per-row integrity badge (and optional `Import…` button) in the row header.
/// Shrinks `name_right` so the difficulty name clips cleanly before the badge.
pub(crate) fn row_header_controls(
    ui: &egui::Ui,
    rect: Rect,
    diff: &DiffSummary,
    ov: &MapsetOverview,
    st: &mut IntegrityUiState,
    name_right: &mut f32,
) -> Option<IntegrityAsk> {
    let master_path = ov.master.path();
    let is_active_master = master_path.is_some_and(|mp| same_path(mp, &diff.path));
    if is_active_master || matches!(diff.integrity, RowIntegrity::Master) {
        return None;
    }
    let p = crate::theme::palette();
    let master_name = master_path.and_then(|mp| ov.rows.iter().find(|r| same_path(&r.path, mp))).map_or("Master", |r| r.version.as_str());

    let mut ask = None;

    // Optional `Import…` button when `import_would_change()` or disabled on `blocking > 0` (C1, 8.2 item 17).
    if let (Some(mp), RowIntegrity::Report(report)) = (master_path, &diff.integrity) {
        let show_import = report.import_would_change() || report.blocking > 0;
        if show_import {
            let enabled = report.blocking == 0 && report.import_would_change();
            let btn_w = 46.0;
            let btn_rect = Rect::from_min_size(pos2(*name_right - btn_w, rect.top() + 6.0), vec2(btn_w, 16.0));
            *name_right = btn_rect.left() - 4.0;
            let resp = ui.interact(btn_rect, egui::Id::unique(("overview-import", &diff.path)), if enabled { Sense::CLICK } else { Sense::hover() });
            let tip = if report.blocking > 0 {
                format!("{} objects need a green-line fix before Import can run", report.blocking)
            } else {
                format!("Import master hitsounds from {master_name} into {}", diff.version)
            };
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, format!("Import master hitsounds: {}", diff.version)));
            let (fill, ink) = if !enabled {
                (p.canvas, p.disabled)
            } else if resp.hovered() {
                (p.accent, p.accent_ink)
            } else {
                (p.hover, p.text)
            };
            let painter = ui.painter_at(btn_rect);
            painter.rect_filled(btn_rect, 3.0, fill);
            painter.rect_stroke(btn_rect, 3.0, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
            painter.text(btn_rect.center(), egui::Align2::CENTER_CENTER, "Import…", egui::FontId::proportional(9.5), ink);
            if resp.on_hover_text(tip).clicked() && enabled {
                ask = Some(IntegrityAsk::Import(ImportAsk { master: mp.to_path_buf(), targets: vec![diff.path.clone()] }));
            }
        }
    }

    // Badge: ✓, count, ?, !N, –, or …
    let (badge_text, fill, ink, tooltip, clickable) = badge_presentation(&diff.integrity, master_name, &p);
    let badge_w = (badge_text.len() as f32 * 6.5 + 10.0).clamp(20.0, 44.0);
    let badge_rect = Rect::from_min_size(pos2(*name_right - badge_w, rect.top() + 6.0), vec2(badge_w, 16.0));
    *name_right = badge_rect.left() - 4.0;
    // With no master, the `–` badge opens the master menu (the picker has no other home then).
    let picks_master = diff.integrity == RowIntegrity::NoMaster;
    let sense = if clickable || picks_master { Sense::CLICK } else { Sense::hover() };
    let resp = ui.interact(badge_rect, egui::Id::unique(("overview-integrity-badge", &diff.path)), sense);
    let info_text = format!("Integrity {}: {}", diff.version, tooltip);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, clickable || picks_master, info_text.clone()));
    let painter = ui.painter_at(badge_rect);
    painter.rect_filled(badge_rect, 3.0, fill);
    painter.text(badge_rect.center(), egui::Align2::CENTER_CENTER, badge_text, crate::theme::semibold(10.0), ink);
    let resp = resp.on_hover_text(tooltip);
    if picks_master {
        return master_menu(&resp, ov).or(ask);
    }
    if resp.clicked() && clickable {
        if st.open_findings.as_ref().is_some_and(|p| same_path(p, &diff.path)) {
            st.open_findings = None;
        } else {
            st.open_findings = Some(diff.path.clone());
        }
    }
    ask
}

fn badge_presentation(integrity: &RowIntegrity, master_name: &str, p: &crate::theme::Palette) -> (String, Color32, Color32, String, bool) {
    match integrity {
        RowIntegrity::Master => ("Master".into(), p.warning, p.accent_ink, "Active master difficulty".into(), false),
        RowIntegrity::Pending => ("…".into(), p.hover, p.muted, format!("Checking against {master_name}…"), false),
        RowIntegrity::NoMaster => ("–".into(), p.hover, p.muted, "Pick a master difficulty to compare".into(), false),
        RowIntegrity::NotChecked(reason) => ("–".into(), p.hover, p.muted, reason.clone(), false),
        RowIntegrity::Report(r) => {
            let clickable = !r.findings.is_empty() || !r.pile_ups.is_empty();
            let tip = report_tooltip(r, master_name);
            if r.nothing_to_compare() {
                ("?".into(), p.warning, p.accent_ink, tip, clickable)
            } else if r.blocking > 0 {
                (format!("!{}", r.blocking), p.warning, p.accent_ink, tip, clickable)
            } else if r.is_clean() {
                ("✓".into(), p.play, p.accent_ink, tip, clickable)
            } else {
                (r.discrepancies().to_string(), p.warning, p.accent_ink, tip, clickable)
            }
        }
    }
}

/// Plain-language tooltip describing an `IntegrityReport` (never color alone).
pub(crate) fn report_tooltip(r: &IntegrityReport, master_name: &str) -> String {
    if r.nothing_to_compare() {
        return format!("The master ({master_name}) has no sounds within 5 ms of this difficulty's objects.");
    }
    let mut parts = vec![format!("Master covers {} of {} objects", r.covered, r.child_objects)];
    if r.blocking > 0 {
        parts.push(format!("{} objects need a green-line fix before Import can run", r.blocking));
    }
    if r.missing > 0 {
        parts.push(format!("{} missing", r.missing));
    }
    if r.extra > 0 {
        parts.push(format!("{} extra", r.extra));
    }
    if r.child_only > 0 {
        parts.push(format!("{} child-only (Import keeps these; remove by hand or Import with Overwrite everything)", r.child_only));
    }
    if r.volume_only > 0 {
        parts.push(format!("{} volume only", r.volume_only));
    }
    if r.unresolved_pile_ups() > 0 {
        parts.push(format!("{} layered moments not mixed", r.unresolved_pile_ups()));
    }
    if r.uncovered_neutral > 0 {
        parts.push(format!("{} uncovered plain hitnormals", r.uncovered_neutral));
    }
    if r.is_clean() {
        format!("Every object plays the master's sounds (volumes and slider bodies may still differ) — {} — compared with {master_name}", parts.join(" · "))
    } else {
        format!("{} — compared with {master_name}", parts.join(" · "))
    }
}

/// Computes the sorted deduplicated union of Missing times across all child rows (for Master `▼` arrows).
pub(crate) fn master_missing_times(ov: &MapsetOverview) -> Vec<f64> {
    let mut times = Vec::new();
    let master_path = ov.master.path();
    for row in &ov.rows {
        if master_path.is_some_and(|mp| same_path(mp, &row.path)) {
            continue;
        }
        if let RowIntegrity::Report(report) = &row.integrity {
            for f in &report.findings {
                if matches!(f.kind, FindingKind::Missing | FindingKind::MissingAndExtra) {
                    times.push(f.time.ms());
                }
            }
        }
    }
    times.sort_by(f64::total_cmp);
    times.dedup_by(|a, b| (*a - *b).abs() < 0.5);
    times
}

/// Paints Missing (faint red 1 px full-height columns), Extra/ChildOnly (hollow yellow diamonds),
/// and unresolved pile-ups onto a child row's live lane painter.
pub(crate) fn paint_child_markers(painter: &egui::Painter, inside: Rect, m: &Mapping, report: &IntegrityReport) {
    if !m.valid() || inside.width() <= 0.0 || inside.height() <= 0.0 {
        return;
    }
    let (start, end) = m.window();
    let cy = inside.center().y;
    for f in &report.findings {
        let ms = f.time.ms();
        if ms < start || ms > end {
            continue;
        }
        let x = m.x_of(ms);
        if matches!(f.kind, FindingKind::Missing | FindingKind::MissingAndExtra) {
            painter.line_segment([pos2(x, inside.top()), pos2(x, inside.bottom())], Stroke::new(1.0, MISSING_COLOR));
        }
        if matches!(f.kind, FindingKind::Extra | FindingKind::MissingAndExtra | FindingKind::ChildOnly) {
            let r = 3.5;
            let pts = vec![pos2(x, cy - r), pos2(x + r, cy), pos2(x, cy + r), pos2(x - r, cy)];
            painter.add(egui::Shape::closed_line(pts, Stroke::new(1.2, EXTRA_COLOR)));
        }
    }
    for pile in &report.pile_ups {
        let ms = pile.time.ms();
        if ms < start || ms > end {
            continue;
        }
        let x = m.x_of(ms);
        painter.line_segment([pos2(x, inside.top()), pos2(x, inside.bottom())], Stroke::new(1.0, PILE_UP_COLOR));
    }
}

/// Paints red `▼` arrows in the top 6 px of the Master row's lane at every time any child misses.
pub(crate) fn paint_master_arrows(painter: &egui::Painter, inside: Rect, m: &Mapping, missing_times: &[f64]) {
    if !m.valid() || inside.width() <= 0.0 || missing_times.is_empty() {
        return;
    }
    let (start, end) = m.window();
    let first = missing_times.partition_point(|&t| t < start);
    let top = inside.top();
    for &ms in &missing_times[first..] {
        if ms > end {
            break;
        }
        let x = m.x_of(ms);
        let pts = vec![pos2(x - 3.0, top), pos2(x + 3.0, top), pos2(x, top + 5.5)];
        painter.add(egui::Shape::convex_polygon(pts, MASTER_ARROW_COLOR, Stroke::NONE));
    }
}

/// Shows the findings popup window for the clicked row's badge (capped at 2,000 rows).
pub(crate) fn show_findings_window(ctx: &egui::Context, ov: &MapsetOverview, anchor: Option<&Path>, st: &mut IntegrityUiState) -> Option<IntegrityAsk> {
    let target_path = st.open_findings.clone()?;
    let row = ov.rows.iter().find(|r| same_path(&r.path, &target_path))?;
    let RowIntegrity::Report(report) = &row.integrity else {
        st.open_findings = None;
        return None;
    };
    let is_open = anchor.is_some_and(|a| same_path(a, &row.path));
    let mut keep_open = true;
    let mut ask = None;
    let total = report.findings.len().min(MAX_FINDING_ROWS);
    let p = crate::theme::palette();

    egui::Window::new(format!("Integrity findings — {}", row.version))
        .id(egui::Id::unique("overview-integrity-findings"))
        .open(&mut keep_open)
        .collapsible(false)
        .resizable(true)
        .default_size(vec2(460.0, 320.0))
        .show(ctx, |ui| {
            let hint = if is_open { "Click a finding to seek the playhead." } else { "Click to select, double-click to open this difficulty at that time." };
            ui.label(RichText::new(hint).size(11.0).color(p.muted));
            if report.findings.len() > MAX_FINDING_ROWS {
                ui.label(RichText::new(format!("Showing first {MAX_FINDING_ROWS} of {} findings.", report.findings.len())).size(11.0).color(p.warning));
            }
            ui.separator();
            egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, 20.0, total, |ui, range| {
                for idx in range {
                    let f = &report.findings[idx];
                    let selected = st.selected_finding.as_ref().is_some_and(|(sp, si)| same_path(sp, &row.path) && *si == idx);
                    let line = format_finding_line(f);
                    let resp = ui.selectable_label(selected, line);
                    if resp.clicked() {
                        st.selected_finding = Some((row.path.clone(), idx));
                        if is_open {
                            ask = Some(IntegrityAsk::Seek(f.time.ms()));
                        }
                    }
                    if resp.double_clicked() && !is_open {
                        ask = Some(IntegrityAsk::Open { path: row.path.clone(), ms: f.time.ms() });
                    }
                }
            });
        });

    if !keep_open {
        st.open_findings = None;
    }
    ask
}

fn format_finding_line(f: &Finding) -> String {
    let time = crate::transport::clock(f.time.ms());
    let kind = match f.kind {
        FindingKind::Missing => "Missing",
        FindingKind::Extra => "Extra",
        FindingKind::MissingAndExtra => "Missing & Extra",
        FindingKind::VolumeOnly => "Volume only",
        FindingKind::ChildOnly => "Child-only",
    };
    let detail = match f.kind {
        FindingKind::VolumeOnly => {
            if f.mixed_gains {
                "mixed gains".to_string()
            } else if let Some((cur, exp)) = f.volume {
                format!("{cur}% → {exp}%")
            } else {
                "volume differs".to_string()
            }
        }
        _ => {
            let mut parts = Vec::new();
            if !f.add.is_empty() {
                let names: Vec<String> = f.add.iter().map(plain_sample_name).collect();
                parts.push(format!("+ {}", names.join(", ")));
            }
            if !f.remove.is_empty() {
                let names: Vec<String> = f.remove.iter().map(plain_sample_name).collect();
                parts.push(format!("− {}", names.join(", ")));
            }
            parts.join("  ")
        }
    };
    format!("{time}  [{kind}]  {detail}")
}

fn plain_sample_name(id: &SampleIdentity) -> String {
    match id {
        SampleIdentity::Standard { set, sound, index } => {
            let set_s = match set {
                SampleSet::Normal => "normal",
                SampleSet::Soft => "soft",
                SampleSet::Drum => "drum",
            };
            let sound_s = match sound {
                Sound::Hit(Hitsound::Normal) => "hitnormal",
                Sound::Hit(Hitsound::Whistle) => "hitwhistle",
                Sound::Hit(Hitsound::Finish) => "hitfinish",
                Sound::Hit(Hitsound::Clap) => "hitclap",
                Sound::Slider(SliderSound::Slide) => "sliderslide",
                Sound::Slider(SliderSound::Tick) => "slidertick",
                Sound::Slider(SliderSound::Whistle) => "sliderwhistle",
            };
            if index.get() > 1 { format!("{set_s}-{sound_s}{}", index.get()) } else { format!("{set_s}-{sound_s}") }
        }
        SampleIdentity::File(name) => name.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_application::mapset_overview::{DiffSummary, RowSource};
    use dawsu_foundation::{CustomIndex, SongTime};
    use dawsu_hitsounding::Place;
    use std::sync::Arc;

    fn make_row(name: &str, integrity: RowIntegrity) -> DiffSummary {
        DiffSummary {
            path: PathBuf::from(format!("set/{name}.osu")),
            version: name.into(),
            creator: "m".into(),
            mode: 0,
            status: RowStatus::Ready,
            is_hs: name == "Hitsounds",
            hits: Vec::new(),
            stamp: None,
            revision: 1,
            source: RowSource::Disk,
            stale: false,
            integrity,
            integrity_rev: 1,
        }
    }

    #[test]
    fn master_missing_times_unions_and_deduplicates_child_missing_findings() {
        let f_miss = |ms: f64| Finding {
            time: SongTime::from_ms(ms),
            place: Place::NoObject,
            kind: FindingKind::Missing,
            add: Vec::new(),
            remove: Vec::new(),
            volume: None,
            mixed_gains: false,
        };
        let f_extra = |ms: f64| Finding { kind: FindingKind::Extra, ..f_miss(ms) };
        let r1 = IntegrityReport { findings: vec![f_miss(2000.0), f_extra(1500.0)], missing: 1, extra: 1, covered: 2, child_objects: 2, ..Default::default() };
        let r2 = IntegrityReport { findings: vec![f_miss(1000.0), f_miss(2000.0)], missing: 2, covered: 2, child_objects: 2, ..Default::default() };
        let ov = MapsetOverview {
            master: MasterPick::Auto(PathBuf::from("set/Hitsounds.osu")),
            rows: vec![
                make_row("Hitsounds", RowIntegrity::Master),
                make_row("Hard", RowIntegrity::Report(Arc::new(r1))),
                make_row("Easy", RowIntegrity::Report(Arc::new(r2))),
            ],
            ..Default::default()
        };
        assert_eq!(master_missing_times(&ov), vec![1000.0, 2000.0]);
    }

    #[test]
    fn missing_times_cache_does_not_carry_into_another_mapset() {
        let miss = Finding {
            time: SongTime::from_ms(1000.0),
            place: Place::NoObject,
            kind: FindingKind::Missing,
            add: Vec::new(),
            remove: Vec::new(),
            volume: None,
            mixed_gains: false,
        };
        let report = IntegrityReport { findings: vec![miss], missing: 1, covered: 1, child_objects: 1, ..Default::default() };
        let first = MapsetOverview {
            overview_generation: 1,
            master: MasterPick::Auto(PathBuf::from("set/Hitsounds.osu")),
            rows: vec![make_row("Hitsounds", RowIntegrity::Master), make_row("Hard", RowIntegrity::Report(Arc::new(report)))],
            ..Default::default()
        };
        let mut st = IntegrityUiState::default();
        assert_eq!(&*st.missing_times(&first), &[1000.0]);
        // Another folder: both revisions restart at 0, only the generation moves on.
        let second = MapsetOverview { overview_generation: 2, rows: vec![make_row("Hitsounds", RowIntegrity::Master)], ..first.clone() };
        assert!(st.missing_times(&second).is_empty(), "the old mapset's arrows must not show");
    }

    #[test]
    fn plain_sample_name_formats_standard_and_file_identities() {
        let std_clap = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(2) };
        assert_eq!(plain_sample_name(&std_clap), "soft-hitclap2");
        let skin_norm = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(0) };
        assert_eq!(plain_sample_name(&skin_norm), "normal-hitnormal");
        assert_eq!(plain_sample_name(&SampleIdentity::File("snare.wav".into())), "snare.wav");
    }
}

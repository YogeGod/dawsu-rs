//! Map › Shared Base layer…: capture this difficulty's hitsounds as the mapset's Shared Base, apply
//! it here or to every difficulty, and per difficulty keep lane rules and a volume envelope on top.
//! Every change goes through the backend's `shared_base_*` calls; this file only words and lays it out.

use crate::theme::{RADIUS_PANEL, RADIUS_SMALL};
use dawsu_application::{
    Application, BaseRule, CurveKind, DiffProjectionTab, SharedBaseApplyAllResult, SharedBaseStatus, TimeRangeMs, ViewStateToken, VolumeEnvelope, VolumePoint,
};
use eframe::egui::{self, RichText};

pub const DEFAULT_LENIENCY_MS: f64 = 5.0;
pub const MAX_LENIENCY_MS: f64 = 50.0;

fn plural(count: usize, word: &str) -> String {
    format!("{count} {word}{}", if count == 1 { "" } else { "s" })
}

/// 0 to 50 ms, 5 ms when it is no number.
pub fn clamp_leniency(value: &str) -> f64 {
    match value.trim().parse::<f64>() {
        Ok(v) if v.is_finite() => v.clamp(0.0, MAX_LENIENCY_MS),
        _ => DEFAULT_LENIENCY_MS,
    }
}

/// What the Match hits within field uses when it is not what was typed: `None` for a number from 0 to
/// 50 ms, else a short note with the value Apply uses.
pub fn leniency_note(value: &str) -> Option<String> {
    let used = clamp_leniency(value);
    match value.trim().parse::<f64>() {
        Ok(v) if v.is_finite() && v == used => None,
        Ok(v) if v.is_finite() => Some(format!("Using {used} ms (0 to {MAX_LENIENCY_MS} ms)")),
        _ => Some(format!("Not a number: using {used} ms")),
    }
}

pub fn status_line(status: &SharedBaseStatus) -> String {
    if !status.has_base {
        return "No Shared Base captured for this mapset yet.".into();
    }
    format!("Base from {} · {}", status.source_difficulty.as_deref().unwrap_or("Unknown difficulty"), plural(status.base_moment_count, "moment"))
}

pub fn apply_summary(applied: usize, skipped: usize, unmatched: usize) -> String {
    let mut parts = vec![format!("Applied to {}", plural(applied, "moment"))];
    if skipped > 0 {
        parts.push(format!("{} kept", plural(skipped, "override")));
    }
    if unmatched > 0 {
        parts.push(format!("{unmatched} unmatched"));
    }
    format!("{}. Press Ctrl+Z to undo in one step.", parts.join(" · "))
}

pub fn apply_all_summary(updated: usize, moments: usize, skipped: usize, failed: usize) -> String {
    let mut parts = vec![format!("Updated {} ({})", plural(updated, "diff"), plural(moments, "moment"))];
    if skipped > 0 {
        parts.push(format!("{} kept", plural(skipped, "override")));
    }
    if failed > 0 {
        parts.push(format!("{} skipped with issues", plural(failed, "diff")));
    }
    format!("{}.", parts.join(" · "))
}

pub fn format_apply_all_summary(r: &SharedBaseApplyAllResult) -> String {
    let summary = apply_all_summary(r.updated_diffs, r.total_applied_moments, r.total_skipped_overrides, r.failed_diffs.len());
    if r.failed_diffs.is_empty() { summary } else { format!("{summary} Not updated: {}", r.failed_diffs.join("; ")) }
}

pub fn apply_all_toast(result: Result<SharedBaseApplyAllResult, String>) -> crate::toasts::Input {
    match result {
        Ok(r) => crate::toasts::Input {
            tone: if r.failed_diffs.is_empty() { "success" } else { "warning" },
            title: "Shared Base".into(),
            body: format_apply_all_summary(&r),
            ..Default::default()
        },
        Err(err) => crate::toasts::Input { tone: "error", title: "Shared Base".into(), body: err, ..Default::default() },
    }
}

/// A question asked before a step that writes or forgets something.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ask {
    Capture,
    ApplyAll,
    ResetOverrides,
    Clear,
}

const BACKUP_HINT: &str = "dawsu! keeps backups: File › Revert mapset to original…";

fn ask_text(ask: Ask, status: &SharedBaseStatus, others: usize, leniency: f64) -> (&'static str, String, &'static str) {
    match ask {
        Ask::Capture => (
            "Replace the Shared Base?",
            format!(
                "The current Base ({} from {}) is replaced by this difficulty's hitsounds.",
                plural(status.base_moment_count, "moment"),
                status.source_difficulty.as_deref().unwrap_or("another difficulty")
            ),
            "Capture",
        ),
        Ask::ApplyAll => (
            "Apply Shared Base to all difficulties?",
            format!(
                "Applies the Shared Base to this difficulty (Ctrl+Z undoes that) and writes it into {others} other difficulty {} on disk, matching hits within {leniency} ms. Ctrl+Z does not undo the files on disk. {BACKUP_HINT}",
                if others == 1 { "file" } else { "files" }
            ),
            "Apply to all",
        ),
        Ask::ResetOverrides => (
            "Reset overrides for this difficulty?",
            "This difficulty's own changes to the Shared Base are forgotten, so the next Apply writes the Base over them.".into(),
            "Reset overrides",
        ),
        Ask::Clear => (
            "Clear Shared Base for this mapset?",
            "The captured Base, its overrides, lane rules and volume curve are removed. The .osu files are not changed.".into(),
            "Clear Shared Base",
        ),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Tab {
    #[default]
    Overview,
    Rules,
    Volume,
}

/// The window's state: open, its tab, the difficulty the Rules and Volume tabs are for, the
/// leniency and overwrite choice, the rule being written, a question and the last result.
#[derive(Default)]
pub struct SharedBase {
    open: bool,
    tab: Tab,
    diff_file: Option<String>,
    leniency: String,
    overwrite: bool,
    rule_op: usize,
    rule_lane: String,
    rule_to: String,
    rule_range: bool,
    rule_start: String,
    rule_end: String,
    rule_time: String,
    rule_volume: String,
    rule_sample_set: String,
    rule_whistle: bool,
    point_volume: String,
    asking: Option<Ask>,
    /// The question last shown, so a new one scrolls into view once.
    shown_ask: Option<Ask>,
    notice: String,
    error: String,
    /// The error last shown, so a new one scrolls into view once.
    shown_error: String,
    cached_key: Option<(ViewStateToken, u64)>,
    /// The leniency bits the last sibling scan was asked for. A scan's end bumps the view state, so
    /// asking again on every view change would rescan the folder every frame while the window is open.
    scan_asked: Option<u64>,
    cached_status: SharedBaseStatus,
    cached_projections: Vec<DiffProjectionTab>,
}

impl SharedBase {
    pub fn modal(&self) -> bool {
        self.open
    }

    /// The match leniency in ms the difficulty tabs count at: this window's field while it is open,
    /// the default while it is closed (the field resets to the default on the next open).
    pub fn leniency(&self) -> f64 {
        if self.open { clamp_leniency(&self.leniency) } else { DEFAULT_LENIENCY_MS }
    }

    pub fn show_window(&mut self) {
        *self = SharedBase {
            open: true,
            leniency: "5".into(),
            rule_volume: "80".into(),
            rule_sample_set: "normal".into(),
            point_volume: "100".into(),
            ..SharedBase::default()
        };
    }

    /// Opens the window on a question the strip's Capture or Apply all asks first.
    pub fn confirm(&mut self, ask: Ask) {
        self.show_window();
        self.asking = Some(ask);
    }

    fn result<T>(&mut self, result: Result<T, String>, notice: impl FnOnce(&T) -> String) {
        self.cached_key = None;
        self.scan_asked = None;
        match result {
            Ok(value) => {
                self.notice = notice(&value);
                self.error.clear();
            }
            Err(error) => {
                self.error = error;
                // The same error again after a fix attempt scrolls into view again.
                self.shown_error.clear();
            }
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, app: &mut Application, lane_names: &[String]) {
        if !self.open {
            return;
        }
        app.set_shared_base_modal_open(true);
        if let Some(done) = app.take_shared_base_apply_all_result() {
            self.result(done, format_apply_all_summary);
        }
        let mut open = true;
        let mut spec = crate::chrome::ModalSpec::new("shared-base", "Shared Base layer", 620.0);
        spec.max_height = 580.0;
        crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
            m.header(|ui| {
                crate::chrome::segmented_tabs(
                    ui,
                    &mut self.tab,
                    &[(Tab::Overview, "Overview", true), (Tab::Rules, "Rules", true), (Tab::Volume, "Volume", true)],
                );
            });
            m.body(|ui| {
                let busy = app.is_busy();
                let applying_all = app.is_shared_base_applying_all();
                let leniency = clamp_leniency(&self.leniency);
                let cache_key = (app.view_state_token(), leniency.to_bits());
                if self.cached_key != Some(cache_key) {
                    if self.scan_asked != Some(cache_key.1) {
                        app.request_shared_base_scan(leniency);
                        self.scan_asked = Some(cache_key.1);
                    }
                    self.cached_status = app.shared_base_status();
                    self.cached_projections = app.shared_base_diff_projections(leniency);
                    self.cached_key = Some(cache_key);
                }
                let status = self.cached_status.clone();
                let projections = self.cached_projections.clone();
                let others = projections.iter().filter(|p| !p.is_active).count();
                // The difficulty the Rules and Volume tabs are for: the open one unless another is picked.
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                    let p = crate::theme::palette();
                    for tab in &projections {
                        let picked = self.diff_file.as_deref().map_or(tab.is_active, |f| f == tab.file);
                        let tip = if tab.loading {
                            format!("{} · Scanning… · {}", tab.version, plural(tab.rule_count, "rule"))
                        } else {
                            format!(
                                "{} matched · {} empty · {} orphaned · {} · {}",
                                tab.matched,
                                tab.empty,
                                tab.orphaned,
                                plural(tab.rule_count, "rule"),
                                if tab.has_volume_envelope { "volume curve" } else { "no volume curve" }
                            )
                        };
                        let g = ui.painter().layout_no_wrap(
                            tab.version.clone(),
                            if picked { crate::theme::semibold(12.0) } else { egui::FontId::proportional(12.0) },
                            if picked { p.text } else { p.secondary },
                        );
                        let (r, resp) = ui.allocate_exact_size(egui::vec2(g.size().x + 18.0, 26.0), egui::Sense::click());
                        let fill = if picked {
                            p.control
                        } else if resp.hovered() {
                            p.hover
                        } else {
                            egui::Color32::TRANSPARENT
                        };
                        let stroke = if picked { egui::Stroke::new(1.0, p.border) } else { egui::Stroke::NONE };
                        ui.painter().rect(r, egui::CornerRadius::same(RADIUS_SMALL), fill, stroke, egui::StrokeKind::Inside);
                        ui.painter().galley(
                            egui::pos2(r.center().x - g.size().x * 0.5, r.center().y - g.size().y * 0.5),
                            g,
                            if picked { p.text } else { p.secondary },
                        );
                        if resp.on_hover_text(tip).clicked() {
                            self.diff_file = Some(tab.file.clone());
                        }
                    }
                });
                ui.separator();
                let diff = self.diff_file.clone();
                let max_h = ui.available_height().clamp(120.0, 460.0);
                egui::ScrollArea::vertical().id_salt("sb-body").max_height(max_h).auto_shrink([false, true]).show(ui, |ui| {
                    match self.tab {
                        Tab::Overview => {
                            ui.label(status_line(&status));
                            let mut enabled = status.enabled;
                            let was_enabled = enabled;
                            crate::chrome::switch_row(ui, &mut enabled, "Use the Shared Base for this mapset", !busy);
                            if enabled != was_enabled {
                                let r = app.shared_base_set_enabled(enabled);
                                self.result(r, |_| String::new());
                            }
                            for tab in &projections {
                                ui.horizontal(|ui| {
                                    let counts = if tab.loading {
                                        "Scanning…".to_string()
                                    } else {
                                        format!("{} matched · {} empty · {} orphaned", tab.matched, tab.empty, tab.orphaned)
                                    };
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if !tab.is_active && crate::controls::add_enabled(ui, !busy, egui::Button::new("Open").small()).clicked() {
                                            app.request_open(std::path::PathBuf::from(&tab.path));
                                        }
                                        ui.label(RichText::new(counts).small().weak());
                                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                            ui.add(egui::Label::new(RichText::new(&tab.version).strong()).truncate()).on_hover_text(&tab.version);
                                        });
                                    });
                                });
                            }
                            if applying_all {
                                ui.label(RichText::new("Applying Shared Base across difficulties…").small().weak());
                            }
                            ui.separator();
                            if crate::chrome::primary_button(ui, "Capture this difficulty as the Base", !busy).clicked() {
                                if status.has_base {
                                    self.asking = Some(Ask::Capture);
                                } else {
                                    let r = app.shared_base_capture_current();
                                    self.result(r, status_line);
                                }
                            }
                            ui.horizontal(|ui| {
                                ui.label(crate::hs_labels::MATCH_WITHIN);
                                crate::controls::add_enabled(ui, status.has_base, egui::TextEdit::singleline(&mut self.leniency).desired_width(48.0));
                                ui.label("ms");
                                if let Some(note) = leniency_note(&self.leniency) {
                                    ui.label(RichText::new(note).small().color(crate::theme::palette().warning));
                                }
                            });
                            crate::chrome::switch_row(ui, &mut self.overwrite, "Overwrite this difficulty's overrides", status.has_base);
                            ui.horizontal(|ui| {
                                let can_apply = !busy && status.has_base;
                                let apply_why = if busy { "Wait for the current job to finish" } else { "Capture a Shared Base first" };
                                let apply_one = crate::chrome::primary_button(ui, "Apply to this difficulty", can_apply);
                                let apply_one = if can_apply { apply_one } else { apply_one.on_hover_text(apply_why).on_disabled_hover_text(apply_why) };
                                if apply_one.clicked() {
                                    let r = app.shared_base_apply_to_current(leniency, self.overwrite);
                                    self.result(r, |r| apply_summary(r.applied_moments, r.skipped_overrides, r.unmatched_base_moments));
                                }
                                let apply_all = crate::chrome::secondary_button(ui, "Apply to all difficulties", can_apply);
                                let apply_all = if can_apply { apply_all } else { apply_all.on_hover_text(apply_why).on_disabled_hover_text(apply_why) };
                                if apply_all.clicked() {
                                    self.asking = Some(Ask::ApplyAll);
                                }
                            });
                            ui.horizontal(|ui| {
                                let can_reset = !busy && status.current_diff_overrides > 0;
                                let reset_why = if busy { "Wait for the current job to finish" } else { "This difficulty has no overrides to reset" };
                                let reset = crate::chrome::secondary_button(ui, "Reset overrides", can_reset);
                                let reset = if can_reset { reset } else { reset.on_hover_text(reset_why).on_disabled_hover_text(reset_why) };
                                if reset.clicked() {
                                    self.asking = Some(Ask::ResetOverrides);
                                }
                                let can_clear = !busy && (status.has_base || status.enabled);
                                let clear_why = if busy { "Wait for the current job to finish" } else { "No Shared Base to clear" };
                                let clear = crate::chrome::danger_button(ui, "Clear Shared Base", false, can_clear);
                                let clear = if can_clear { clear } else { clear.on_hover_text(clear_why).on_disabled_hover_text(clear_why) };
                                if clear.clicked() {
                                    self.asking = Some(Ask::Clear);
                                }
                            });
                        }
                        Tab::Rules => {
                            let rules = app.shared_base_rules(diff.as_deref());
                            if rules.is_empty() {
                                ui.label(RichText::new("No lane rules for this difficulty").weak());
                            }
                            let mut remove = None;
                            for (index, rule) in rules.iter().enumerate() {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(rule_text(rule)).small());
                                    if crate::controls::add_enabled(ui, !busy, egui::Button::new("Remove").small()).clicked() {
                                        remove = Some(index);
                                    }
                                });
                            }
                            if let Some(index) = remove {
                                let r = app.shared_base_remove_rule(diff.as_deref(), index);
                                self.result(r, |_| String::new());
                            }
                            ui.separator();
                            let ops = ["Mute lane", "Replace lane", "Add hit", "Remove hit", "Slider body"];
                            crate::controls::combo_label("Rule").selected_text(ops[self.rule_op.min(4)]).show_ui(ui, |ui| {
                                for (i, op) in ops.iter().enumerate() {
                                    ui.selectable_value(&mut self.rule_op, i, *op);
                                }
                            });
                            if self.rule_op != 4 {
                                lane_pick(ui, "Lane", &mut self.rule_lane, lane_names);
                            }
                            if self.rule_op == 1 {
                                lane_pick(ui, "With", &mut self.rule_to, lane_names);
                            }
                            if self.rule_op <= 1 {
                                ui.horizontal(|ui| {
                                    crate::chrome::switch_row(ui, &mut self.rule_range, "Only from", true);
                                    crate::controls::add_enabled(ui, self.rule_range, egui::TextEdit::singleline(&mut self.rule_start).desired_width(60.0));
                                    ui.label("to");
                                    crate::controls::add_enabled(ui, self.rule_range, egui::TextEdit::singleline(&mut self.rule_end).desired_width(60.0));
                                    ui.label("ms");
                                });
                            } else if self.rule_op == 4 {
                                ui.horizontal(|ui| {
                                    ui.label("At (ms)");
                                    ui.add(egui::TextEdit::singleline(&mut self.rule_time).desired_width(70.0));
                                    if self.rule_sample_set.trim().is_empty() {
                                        self.rule_sample_set = "normal".into();
                                    }
                                    crate::controls::combo_label("Sample set").selected_text(&self.rule_sample_set).show_ui(ui, |ui| {
                                        for set in ["normal", "soft", "drum"] {
                                            ui.selectable_value(&mut self.rule_sample_set, set.to_string(), set);
                                        }
                                    });
                                    crate::chrome::switch_row(ui, &mut self.rule_whistle, "Whistle", true);
                                });
                            } else {
                                ui.horizontal(|ui| {
                                    ui.label("At (ms)");
                                    ui.add(egui::TextEdit::singleline(&mut self.rule_time).desired_width(70.0));
                                    if self.rule_op == 2 {
                                        ui.label("Volume");
                                        ui.add(egui::TextEdit::singleline(&mut self.rule_volume).desired_width(40.0));
                                    }
                                });
                            }
                            let can_add_rule = !busy && (self.rule_op == 4 || !self.rule_lane.trim().is_empty());
                            if crate::chrome::primary_button(ui, "Add rule", can_add_rule).clicked() {
                                match self.rule() {
                                    Ok(rule) => {
                                        let r = app.shared_base_add_rule(diff.as_deref(), rule);
                                        self.result(r, |_| "Saved per-difficulty lane rule.".into());
                                    }
                                    Err(error) => {
                                        self.notice.clear();
                                        self.error = error;
                                        self.shown_error.clear();
                                    }
                                }
                            }
                        }
                        Tab::Volume => {
                            let envelope = app.shared_base_volume_envelope(diff.as_deref());
                            let whose = match diff.as_deref() {
                                None if projections.len() > 1 => {
                                    Some("This curve is for all difficulties. Click a difficulty above to give it its own.".to_owned())
                                }
                                Some(file) if !envelope.is_empty() && !app.shared_base_has_own_volume_envelope(file) => projections
                                    .iter()
                                    .find(|tab| tab.file == file)
                                    .map(|tab| format!("This is the curve for all difficulties. A change here is only for [{}].", tab.version)),
                                _ => None,
                            };
                            if let Some(whose) = whose {
                                ui.label(RichText::new(whose).weak());
                            }
                            let mut points = envelope.points.clone();
                            let mut changed = false;
                            // Visual volume curve canvas (0–100% over song duration; click to add a point).
                            {
                                let p = crate::theme::palette();
                                let duration = app.duration_ms().max(1000.0);
                                let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width().max(260.0), 110.0), egui::Sense::click());
                                let painter = ui.painter_at(rect);
                                painter.rect(rect, RADIUS_SMALL, p.canvas, egui::Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
                                let inner = rect.shrink2(egui::vec2(28.0, 10.0));
                                let x_of = |ms: f64| inner.left() + ((ms / duration).clamp(0.0, 1.0) as f32) * inner.width();
                                let y_of = |vol: f32| inner.bottom() - (vol.clamp(0.0, 100.0) / 100.0) * inner.height();
                                for pct in [100.0f32, 50.0, 0.0] {
                                    let y = y_of(pct);
                                    painter.hline(inner.x_range(), y, egui::Stroke::new(1.0, p.grid));
                                    painter.text(
                                        egui::pos2(rect.left() + 4.0, y),
                                        egui::Align2::LEFT_CENTER,
                                        format!("{pct:.0}"),
                                        egui::FontId::proportional(9.0),
                                        p.muted,
                                    );
                                }
                                let play_x = x_of(app.visual_position_ms());
                                painter.vline(play_x, inner.y_range(), egui::Stroke::new(1.0, p.play));
                                let mut sorted = points.clone();
                                sorted.sort_by_key(|pt| pt.time_ms);
                                let line_stroke = egui::Stroke::new(2.0, p.accent);
                                if sorted.is_empty() {
                                    painter.hline(inner.x_range(), y_of(100.0), egui::Stroke::new(1.5, p.muted));
                                } else {
                                    let first_y = y_of(sorted[0].volume as f32);
                                    painter.line_segment([egui::pos2(inner.left(), first_y), egui::pos2(x_of(sorted[0].time_ms as f64), first_y)], line_stroke);
                                    for win in sorted.windows(2) {
                                        let (a, b) = (&win[0], &win[1]);
                                        let (ax, ay) = (x_of(a.time_ms as f64), y_of(a.volume as f32));
                                        let (bx, by) = (x_of(b.time_ms as f64), y_of(b.volume as f32));
                                        if a.curve == CurveKind::Step {
                                            painter.line_segment([egui::pos2(ax, ay), egui::pos2(bx, ay)], line_stroke);
                                            painter.line_segment([egui::pos2(bx, ay), egui::pos2(bx, by)], line_stroke);
                                        } else {
                                            painter.line_segment([egui::pos2(ax, ay), egui::pos2(bx, by)], line_stroke);
                                        }
                                    }
                                    let last = sorted.last().unwrap();
                                    let last_y = y_of(last.volume as f32);
                                    painter.line_segment([egui::pos2(x_of(last.time_ms as f64), last_y), egui::pos2(inner.right(), last_y)], line_stroke);
                                    for pt in &sorted {
                                        let pos = egui::pos2(x_of(pt.time_ms as f64), y_of(pt.volume as f32));
                                        painter.circle(pos, 4.0, p.accent, egui::Stroke::new(1.5, egui::Color32::WHITE));
                                    }
                                }
                                if resp.clicked()
                                    && !busy
                                    && let Some(pos) = resp.interact_pointer_pos()
                                    && inner.contains(pos)
                                {
                                    let time_ms = (((pos.x - inner.left()) / inner.width().max(1.0)) as f64 * duration).round() as i64;
                                    let vol = (((inner.bottom() - pos.y) / inner.height().max(1.0)) * 100.0).round().clamp(5.0, 100.0) as u32;
                                    points.push(VolumePoint { time_ms, volume: vol, curve: CurveKind::default() });
                                    changed = true;
                                }
                                resp.on_hover_text("Click on the graph to add a volume curve point");
                            }
                            if points.is_empty() {
                                ui.label(RichText::new("No volume curve: 100% everywhere").weak());
                            }
                            let mut remove = None;
                            for (index, point) in points.iter_mut().enumerate() {
                                ui.horizontal(|ui| {
                                    ui.monospace(crate::problems::signed_clock(point.time_ms as f64));
                                    ui.label(format!("{}%", point.volume));
                                    let step = point.curve == CurveKind::Step;
                                    if ui
                                        .small_button(if step { "Step" } else { "Ramp" })
                                        .on_hover_text("Hold this volume until the next point, or ramp to it")
                                        .clicked()
                                    {
                                        point.curve = if step { CurveKind::Linear } else { CurveKind::Step };
                                        changed = true;
                                    }
                                    if ui.small_button("Delete").clicked() {
                                        remove = Some(index);
                                    }
                                });
                            }
                            if let Some(index) = remove {
                                points.remove(index);
                                changed = true;
                            }
                            ui.horizontal(|ui| {
                                ui.label("Volume %");
                                ui.add(egui::TextEdit::singleline(&mut self.point_volume).desired_width(48.0));
                                if crate::chrome::primary_button(ui, "Add point at the playhead", !busy).clicked() {
                                    let volume = self.point_volume.trim().parse::<u32>().unwrap_or(100).clamp(5, 100);
                                    points.push(VolumePoint { time_ms: app.position_ms().round() as i64, volume, curve: CurveKind::default() });
                                    changed = true;
                                }
                                if crate::chrome::secondary_button(ui, "Clear curve", !busy && !points.is_empty()).clicked() {
                                    points.clear();
                                    changed = true;
                                }
                            });
                            if changed {
                                let r = app.shared_base_set_volume_envelope(diff.as_deref(), VolumeEnvelope::new(points));
                                self.result(r, |_| String::new());
                            }
                        }
                    }
                    if !self.notice.is_empty() {
                        ui.label(RichText::new(&self.notice).small().color(crate::theme::palette().play));
                    }
                    if !self.error.is_empty() {
                        let label = ui.label(RichText::new(&self.error).small().color(crate::theme::palette().error));
                        // Below a long rule list the error can sit under the visible part of the body.
                        if self.shown_error != self.error {
                            label.scroll_to_me(Some(egui::Align::Max));
                        }
                    }
                    self.shown_error.clone_from(&self.error);
                    if let Some(ask) = self.asking {
                        let (title, body, confirm) = ask_text(ask, &status, others, leniency);
                        let p = crate::theme::palette();
                        ui.add_space(6.0);
                        egui::Frame::new().fill(p.canvas).stroke(egui::Stroke::new(1.0, p.border)).corner_radius(RADIUS_PANEL).inner_margin(12).show(
                            ui,
                            |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(RichText::new(title).family(crate::theme::semi_family()));
                                ui.label(RichText::new(body).small().color(p.secondary));
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    if crate::chrome::secondary_button(ui, "Cancel", true).clicked() {
                                        self.asking = None;
                                    }
                                    if crate::chrome::danger_button(ui, confirm, true, true).clicked() {
                                        self.asking = None;
                                        match ask {
                                            Ask::Capture => {
                                                let r = app.shared_base_capture_current();
                                                self.result(r, status_line);
                                            }
                                            Ask::ApplyAll => match app.spawn_shared_base_apply_all(leniency, self.overwrite) {
                                                Ok(()) => {
                                                    self.cached_key = None;
                                                    self.scan_asked = None;
                                                    self.notice = "Applying Shared Base across difficulties…".into();
                                                    self.error.clear();
                                                }
                                                Err(error) => {
                                                    self.error = error;
                                                    self.shown_error.clear();
                                                }
                                            },
                                            Ask::ResetOverrides => {
                                                let r = app.shared_base_clear_current_overrides();
                                                self.result(r, |_| String::new());
                                            }
                                            Ask::Clear => {
                                                let r = app.shared_base_clear();
                                                self.result(r, |_| String::new());
                                            }
                                        }
                                    }
                                });
                            },
                        );
                        // A new question can sit below the visible part of the body: scroll it into view once.
                        if self.shown_ask != Some(ask) {
                            ui.scroll_to_cursor(Some(egui::Align::Max));
                        }
                    }
                    self.shown_ask = self.asking;
                });
            });
            let mut close_now = false;
            m.footer(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::chrome::secondary_button(ui, "Close", true).clicked() {
                        close_now = true;
                    }
                });
            });
            if close_now {
                m.close();
            }
        });
        if !open {
            self.open = false;
            self.asking = None;
            self.cached_key = None;
            self.scan_asked = None;
            app.set_shared_base_modal_open(false);
        }
    }

    /// The rule the form describes, or what to fix in the form first.
    fn rule(&self) -> Result<BaseRule, String> {
        let ms = |s: &str, field: &str| -> Result<i64, String> {
            s.trim().parse::<f64>().ok().filter(|v| v.is_finite()).map(|v| v.round() as i64).ok_or_else(|| format!("Type {field} in ms, such as 1500."))
        };
        let range = if self.rule_range && self.rule_op <= 1 {
            Some(TimeRangeMs { start_ms: ms(&self.rule_start, "the start time")?, end_ms: ms(&self.rule_end, "the end time")? })
        } else {
            None
        };
        let lane = self.rule_lane.trim().to_string();
        Ok(match self.rule_op {
            0 => BaseRule::MuteLane { lane, range },
            1 => {
                let to = self.rule_to.trim().to_string();
                if to.is_empty() {
                    return Err("Choose the lane to replace it with.".into());
                }
                BaseRule::ReplaceLane { from: lane, to, range }
            }
            2 => {
                let volume = self.rule_volume.trim().parse::<f64>().ok().filter(|v| v.is_finite()).ok_or("Type a volume from 5 to 100.")?;
                BaseRule::AddHit { lane, time_ms: ms(&self.rule_time, "the time")?, volume: volume.round().clamp(5.0, 100.0) as u8 }
            }
            3 => BaseRule::RemoveHit { lane, time_ms: ms(&self.rule_time, "the time")? },
            _ => BaseRule::SliderBody {
                slider_time_ms: ms(&self.rule_time, "the slider time")?,
                sample_set: if self.rule_sample_set.trim().is_empty() { "normal".into() } else { self.rule_sample_set.clone() },
                whistle: self.rule_whistle,
            },
        })
    }
}

fn lane_pick(ui: &mut egui::Ui, label: &str, value: &mut String, lanes: &[String]) {
    crate::controls::combo_label(label).selected_text(if value.is_empty() { "Choose a lane" } else { value.as_str() }).show_ui(ui, |ui| {
        for lane in lanes {
            ui.selectable_value(value, lane.clone(), lane);
        }
    });
}

fn rule_text(rule: &BaseRule) -> String {
    let range = |r: &Option<TimeRangeMs>| r.as_ref().map_or(String::new(), |r| format!(" from {} to {} ms", r.start_ms, r.end_ms));
    match rule {
        BaseRule::MuteLane { lane, range: r } => format!("Mute {lane}{}", range(r)),
        BaseRule::ReplaceLane { from, to, range: r } => format!("Replace {from} with {to}{}", range(r)),
        BaseRule::AddHit { lane, time_ms, volume } => format!("Add {lane} at {time_ms} ms, {volume}%"),
        BaseRule::RemoveHit { lane, time_ms } => format!("Remove {lane} at {time_ms} ms"),
        BaseRule::SliderBody { slider_time_ms, sample_set, whistle } => {
            format!("Slider body at {slider_time_ms} ms: {sample_set}{}", if *whistle { " + whistle" } else { "" })
        }
    }
}

/// Each lane name once, in the scene's order.
pub fn unique_lane_names(names: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for name in names {
        if !name.is_empty() && !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tauri's shared-base test cases.
    #[test]
    fn the_shared_base_words_read_as_tauri_s() {
        assert_eq!((DEFAULT_LENIENCY_MS, MAX_LENIENCY_MS), (5.0, 50.0));
        for (input, want) in [("5", 5.0), ("12", 12.0), ("-4", 0.0), ("120", 50.0), ("abc", 5.0), ("", 5.0), ("8", 8.0)] {
            assert_eq!(clamp_leniency(input), want, "{input}");
        }
        assert_eq!(status_line(&SharedBaseStatus::default()), "No Shared Base captured for this mapset yet.");
        let status = |source: &str, count| SharedBaseStatus {
            has_base: true,
            source_difficulty: Some(source.into()),
            base_moment_count: count,
            ..SharedBaseStatus::default()
        };
        assert_eq!(status_line(&status("Insane", 42)), "Base from Insane · 42 moments");
        assert_eq!(status_line(&status("Hard", 1)), "Base from Hard · 1 moment");
        assert_eq!(apply_summary(12, 2, 3), "Applied to 12 moments · 2 overrides kept · 3 unmatched. Press Ctrl+Z to undo in one step.");
        assert_eq!(apply_summary(1, 0, 0), "Applied to 1 moment. Press Ctrl+Z to undo in one step.");
        assert_eq!(apply_all_summary(3, 40, 1, 1), "Updated 3 diffs (40 moments) · 1 override kept · 1 diff skipped with issues.");
        assert_eq!(unique_lane_names(["a", "b", "a", "", "c"].map(String::from)), vec!["a", "b", "c"]);
    }

    /// R-UX-SHAREDBASE-SETS M2: Apply to all names the leniency it uses and says this difficulty changes too.
    #[test]
    fn apply_to_all_says_the_typed_leniency_and_that_this_difficulty_changes() {
        let (_, body, _) = ask_text(Ask::ApplyAll, &SharedBaseStatus::default(), 2, 12.0);
        assert_eq!(
            body,
            "Applies the Shared Base to this difficulty (Ctrl+Z undoes that) and writes it into 2 other difficulty files on disk, matching hits within 12 ms. Ctrl+Z does not undo the files on disk. dawsu! keeps backups: File › Revert mapset to original…"
        );
        assert!(
            ask_text(Ask::ApplyAll, &SharedBaseStatus::default(), 1, clamp_leniency("120"))
                .1
                .contains("1 other difficulty file on disk, matching hits within 50 ms")
        );
    }

    /// R-UX-SHAREDBASE-SETS L6: Match hits within says when it does not use what was typed.
    #[test]
    fn match_within_says_when_it_uses_another_value() {
        assert_eq!(leniency_note("5"), None);
        assert_eq!(leniency_note(" 0 "), None);
        assert_eq!(leniency_note("50"), None);
        assert_eq!(leniency_note("120").as_deref(), Some("Using 50 ms (0 to 50 ms)"));
        assert_eq!(leniency_note("-4").as_deref(), Some("Using 0 ms (0 to 50 ms)"));
        assert_eq!(leniency_note("abc").as_deref(), Some("Not a number: using 5 ms"));
        assert_eq!(leniency_note("").as_deref(), Some("Not a number: using 5 ms"));
    }

    /// R-UX-SHAREDBASE-SETS L6: a time that is not a number and an empty With say what to fix
    /// instead of saving 0 ms or doing nothing.
    #[test]
    fn the_rule_form_says_what_to_fix() {
        let form = |op: usize| SharedBase { rule_op: op, rule_lane: "soft-hitclap".into(), rule_volume: "80".into(), ..SharedBase::default() };
        let mut add = form(2);
        add.rule_time = "1:20".into();
        assert_eq!(add.rule().unwrap_err(), "Type the time in ms, such as 1500.");
        add.rule_time = "1500".into();
        assert_eq!(add.rule().unwrap(), BaseRule::AddHit { lane: "soft-hitclap".into(), time_ms: 1500, volume: 80 });
        add.rule_volume = "loud".into();
        assert_eq!(add.rule().unwrap_err(), "Type a volume from 5 to 100.");
        let mut replace = form(1);
        assert_eq!(replace.rule().unwrap_err(), "Choose the lane to replace it with.");
        replace.rule_to = "soft-hitwhistle".into();
        replace.rule_range = true;
        replace.rule_start = "1000".into();
        assert_eq!(replace.rule().unwrap_err(), "Type the end time in ms, such as 1500.");
        replace.rule_end = "2000".into();
        assert!(matches!(replace.rule().unwrap(), BaseRule::ReplaceLane { range: Some(TimeRangeMs { start_ms: 1000, end_ms: 2000 }), .. }));
        let mut remove = form(3);
        remove.rule_range = true;
        remove.rule_time = "400".into();
        assert_eq!(remove.rule().unwrap(), BaseRule::RemoveHit { lane: "soft-hitclap".into(), time_ms: 400 }, "a hidden range is not read");
        let mut slider = SharedBase { rule_op: 4, rule_time: "1200".into(), rule_sample_set: "soft".into(), rule_whistle: true, ..SharedBase::default() };
        assert_eq!(slider.rule().unwrap(), BaseRule::SliderBody { slider_time_ms: 1200, sample_set: "soft".into(), whistle: true });
        slider.rule_time = "bad".into();
        assert_eq!(slider.rule().unwrap_err(), "Type the slider time in ms, such as 1500.");
    }

    #[test]
    fn kittest_slider_body_rule_form_adds_and_displays_rule_even_with_empty_lane() {
        use crate::smoke_tests::{build_harness_with_size, copy_synthetic_multi_diff, open_copied_map};
        use egui_kittest::kittest::Queryable;
        let scratch = dawsu_test_support::Scratch::new("kittest-shared-base-slider-rule");
        let (source, _) = copy_synthetic_multi_diff(&scratch);
        let mut harness = build_harness_with_size(&scratch, egui::vec2(1600.0, 620.0));
        open_copied_map(&mut harness, source);
        harness.state_mut().shared_base.show_window();
        harness.run_steps(3);
        harness.query_all_by_label("Rules").last().unwrap().click();
        harness.run_steps(2);
        {
            let sb = &mut harness.state_mut().shared_base;
            sb.rule_op = 4;
            sb.rule_lane.clear();
            sb.rule_time = "1000".into();
            sb.rule_sample_set = "drum".into();
            sb.rule_whistle = true;
        }
        harness.run_steps(2);
        assert!(harness.query_by_label("Sample set").is_some());
        assert!(harness.query_by_label("Whistle").is_some());
        harness.query_all_by_label("Add rule").last().unwrap().click();
        harness.run_steps(3);
        let rules = harness.state().app.shared_base_rules(None);
        assert_eq!(rules, vec![BaseRule::SliderBody { slider_time_ms: 1000, sample_set: "drum".into(), whistle: true }]);
        assert!(harness.query_by_label("Slider body at 1000 ms: drum + whistle").is_some());
    }

    /// R-UX-SHAREDBASE-SETS L6 and L7 in the window: an empty With says so, and in a short window
    /// the question at the bottom of the body scrolls into view instead of hiding under the footer.
    #[test]
    fn kittest_the_window_shows_rule_errors_and_keeps_the_question_in_view() {
        use crate::smoke_tests::{build_harness_with_size, copy_synthetic_multi_diff, open_copied_map};
        use egui_kittest::kittest::Queryable;
        let scratch = dawsu_test_support::Scratch::new("kittest-shared-base-feedback");
        let (source, _) = copy_synthetic_multi_diff(&scratch);
        let mut harness = build_harness_with_size(&scratch, egui::vec2(1600.0, 440.0));
        open_copied_map(&mut harness, source);
        harness.state_mut().shared_base.show_window();
        harness.run_steps(3);
        let click = |harness: &mut egui_kittest::Harness<'_, crate::Native>, label: &str| {
            harness.query_all_by_label(label).last().unwrap_or_else(|| panic!("missing {label:?}")).click();
            harness.run_steps(3);
        };
        click(&mut harness, "Capture this difficulty as the Base");
        click(&mut harness, "Apply to all difficulties");
        let confirm = harness.query_by_label("Apply to all").expect("the confirm button").rect();
        let footer = harness.query_all_by_label("Close").last().expect("the footer").rect();
        assert!(confirm.bottom() <= footer.top(), "the confirm button {confirm:?} is scrolled into view above the footer {footer:?}");
        click(&mut harness, "Cancel");

        click(&mut harness, "Rules");
        {
            let sb = &mut harness.state_mut().shared_base;
            sb.rule_op = 1;
            sb.rule_lane = "soft-hitclap".into();
        }
        harness.run_steps(2);
        click(&mut harness, "Add rule");
        assert!(harness.query_by_label("Choose the lane to replace it with.").is_some(), "an empty With says what to fix");
    }

    #[test]
    fn kittest_closing_modal_mid_apply_all_still_finalizes_and_fires_toast() {
        use crate::smoke_tests::{build_harness_with_size, copy_synthetic_multi_diff, open_copied_map, step_until};
        use egui_kittest::kittest::Queryable;
        use std::time::Duration;
        let scratch = dawsu_test_support::Scratch::new("kittest-shared-base-close-mid-apply");
        let (source, target) = copy_synthetic_multi_diff(&scratch);
        let target_before = std::fs::read(&target).unwrap();
        let mut harness = build_harness_with_size(&scratch, egui::vec2(1600.0, 620.0));
        open_copied_map(&mut harness, source);
        harness.state_mut().shared_base.show_window();
        harness.run_steps(3);
        harness.query_all_by_label("Capture this difficulty as the Base").last().unwrap().click();
        harness.run_steps(2);
        harness.query_all_by_label("Apply to all difficulties").last().unwrap().click();
        harness.run_steps(3);
        harness.query_all_by_label("Apply to all").last().unwrap().click();
        harness.run_steps(1);
        assert!(harness.state().app.is_shared_base_applying_all(), "Apply to all click must start the background worker before modal closes");
        // Close the modal immediately before the next frame polls, so fast CPUs cannot consume
        // the apply-all result inside the open modal before the closed-modal toast fallback runs.
        harness.state_mut().shared_base.open = false;
        harness.state_mut().app.set_shared_base_modal_open(false);
        assert!(!harness.state().shared_base.modal());
        step_until(&mut harness, Duration::from_secs(10), |n| !n.app.is_busy());
        harness.run_steps(2);
        assert_ne!(std::fs::read(&target).unwrap(), target_before);
        assert!(harness.query_by_label("Shared Base").is_some(), "toast fallback must appear when modal closed mid-apply");
    }

    /// Build 3 finding 86 (T10): the difficulty tab and this window give one matched count for one
    /// map and one leniency. A changed field moves the tab with no scene change, and the tab goes
    /// back to the default leniency when the window closes.
    #[test]
    fn kittest_the_tab_and_the_window_count_the_same_matches() {
        use crate::smoke_tests::{build_harness, copy_synthetic_multi_diff, open_copied_map, step_until};
        use egui_kittest::Harness;
        use egui_kittest::kittest::Queryable;
        use std::time::Duration;
        let scratch = dawsu_test_support::Scratch::new("kittest-shared-base-matched-agree");
        let (source, target) = copy_synthetic_multi_diff(&scratch);
        // Hard's first object sits 3 ms after the Base moment: matched at 5 ms, not at 1 ms.
        let moved = std::fs::read_to_string(&target).unwrap().replace("128,192,1000,", "128,192,1003,");
        std::fs::write(&target, moved).unwrap();
        let mut harness = build_harness(&scratch);
        open_copied_map(&mut harness, source);
        // Both workers can change the view token after the map opens, even on an idle frame.
        step_until(&mut harness, Duration::from_secs(30), |n| !n.app.is_song_loading() && n.app.has_original_snapshot());
        harness.state_mut().app.shared_base_capture_current().expect("capture the Base");
        harness.state_mut().app.shared_base_set_enabled(true).expect("use the Base");
        harness.state_mut().shared_base.show_window();
        let hard = |n: &crate::Native| -> (Option<usize>, Option<usize>) {
            let window = n.shared_base.cached_projections.iter().find(|t| t.version == "Hard" && !t.loading).map(|t| t.matched);
            let tab = n.strip_matched.iter().find(|(p, _)| crate::strip::label(p) == "Hard").map(|(_, &c)| c);
            (window, tab)
        };
        let settle = |harness: &mut Harness<'static, crate::Native>| {
            let deadline = std::time::Instant::now() + Duration::from_secs(60);
            while std::time::Instant::now() < deadline
                && (harness.state().app.is_shared_base_scanning() || hard(harness.state()).0.is_none() || hard(harness.state()).1.is_none())
            {
                harness.step();
                std::thread::sleep(Duration::from_millis(2));
            }
            harness.run_steps(3);
            let n = harness.state();
            let window_tabs: Vec<_> = n.shared_base.cached_projections.iter().map(|t| (t.version.clone(), t.matched, t.loading)).collect();
            assert!(hard(n).0.is_some() && hard(n).1.is_some(), "window {window_tabs:?}, tabs {:?}, enabled {}", n.strip_matched, n.app.shared_base_enabled());
        };
        settle(&mut harness);
        assert_eq!(hard(harness.state()), (Some(4), Some(4)), "window and tab agree at the default 5 ms");

        // Only the field changes: the tab follows in the same frame, before any scan of the new leniency.
        // An idle frame with the window open does not rescan the folder (no view change each frame).
        let token = harness.state().app.view_state_token();
        harness.step();
        assert_eq!(harness.state().app.view_state_token(), token, "an idle frame changes nothing");
        harness.state_mut().shared_base.leniency = "1".into();
        harness.step();
        assert_eq!(harness.state().app.view_state_token(), token, "the scene did not change");
        assert_eq!(harness.state().strip_leniency, 1.0, "the tabs count at the window's leniency");
        assert_eq!(hard(harness.state()).1, Some(3), "the Hard tab follows the window's leniency");
        settle(&mut harness);
        let (window, tab) = hard(harness.state());
        assert_eq!(window, Some(3), "the window counts Hard's matches at 1 ms");
        assert_eq!(tab, window, "the Hard tab and the Shared Base window give the same matched count");

        // Closed, the tabs count at the default again (the field resets on the next open).
        // The title bar and the footer both have a Close button; both run the window's close path.
        harness.query_all_by_role_and_label(egui::accesskit::Role::Button, "Close").last().expect("the footer's Close button").click();
        harness.run_steps(3);
        assert!(!harness.state().shared_base.open, "the window's Close button closed it");
        assert_eq!(hard(harness.state()).1, Some(4), "the tabs go back to 5 ms when the window closes");
    }
}

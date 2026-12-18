//! Cross-difficulty integrity on the Overview screen (P3-03 S6): how each difficulty's hitsounds
//! compare with the master's, as worked out off-thread by `dawsu_application`'s overview job.
//!
//! - **Badge** in each row header's top-right corner: the difference count, a check mark when
//!   clean, a blocked state (a green-line fix needed before Import can run), `?` when not compared
//!   (the reason on hover), `…` while checking. The Master row keeps its gold "Master" tag.
//! - **Markers** in the row's lanes: a red line per Missing moment, a hollow diamond per Extra or
//!   child-only moment (both for Missing and Extra). They are plain line and path shapes, never a
//!   mesh, so each row stays one mesh of hit marks (plan § 8.1 C1). Their time lists are cached per
//!   `(path, integrity_rev)` and culled to the visible time like the hit marks.
//! - **Master line** above the ruler: the master pick with a picker ("Automatic" goes back to the
//!   automatic pick), and why nothing is compared when no master is picked.
//! - **Findings list** beside the rows for the selected difficulty: each item opens that
//!   difficulty at its time. Layered moments (pile-ups) show as "layered, not compared".
//!
//! - **Import master hitsounds…** on the master line: opens Copy hitsounds in import mode, the
//!   open master as the source and the flagged difficulties ticked (OD5). The write is Copy's own
//!   reviewed one.
//!
//! Read-only: nothing here edits a map or writes a file (osu! Ranking Criteria).

use super::Ask;
use super::view::Mapping;
use crate::theme::Palette;
use dawsu_application::Application;
use dawsu_application::mapset_overview::DiffSummary;
use dawsu_application::mapset_overview::integrity::{MasterPick, OPEN_MASTER, RowIntegrity};
use dawsu_foundation::{Hitsound, SampleIdentity, SampleSet, SliderSound, Sound};
use dawsu_hitsounding::integrity::{Finding, FindingKind, IntegrityReport};
use eframe::egui::{self, Color32, Rect, Sense, Shape, Stroke, pos2, vec2};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// A hollow diamond's half size, in points.
const DIAMOND_R: f32 = 4.0;
/// The badge's size in the row header (the Master tag's slot).
pub(crate) const BADGE: egui::Vec2 = vec2(48.0, 16.0);
/// The findings list's width beside the rows.
const FINDINGS_W: f32 = 300.0;
/// The most findings the list shows.
const MAX_FINDINGS: usize = 2000;
/// How much a badge or marker fades while its result is out of date.
const STALE_FADE: f32 = 0.45;
/// Shown while the results are being made again.
pub(crate) const CHECKING: &str = "Checking…";

/// One report's marker times (ms, sorted): a red line at each Missing time, a hollow diamond at
/// each Extra or child-only time.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Markers {
    pub(crate) missing: Vec<f64>,
    pub(crate) extra: Vec<f64>,
}

pub(crate) fn markers(report: &IntegrityReport) -> Markers {
    let mut out = Markers::default();
    for finding in report.findings.iter().filter(|f| f.time.ms().is_finite()) {
        let ms = finding.time.ms();
        match finding.kind {
            FindingKind::Missing => out.missing.push(ms),
            FindingKind::Extra | FindingKind::ChildOnly => out.extra.push(ms),
            FindingKind::MissingAndExtra => {
                out.missing.push(ms);
                out.extra.push(ms);
            }
            FindingKind::VolumeOnly => {}
        }
    }
    out.missing.sort_by(f64::total_cmp);
    out.extra.sort_by(f64::total_cmp);
    out
}

/// The marker lists per row, built again only when the row's `integrity_rev` changes.
#[derive(Default)]
pub(crate) struct MarkerCache {
    lists: HashMap<PathBuf, (u64, Markers)>,
    /// How many times a row's lists were built, for the tests.
    pub(crate) builds: usize,
}

impl MarkerCache {
    pub(crate) fn get(&mut self, path: &Path, rev: u64, report: &IntegrityReport) -> &Markers {
        let entry = self.lists.entry(path.to_path_buf()).or_insert_with(|| (u64::MAX, Markers::default()));
        if entry.0 != rev {
            *entry = (rev, markers(report));
            self.builds += 1;
        }
        &entry.1
    }

    pub(crate) fn retain(&mut self, keep: impl Fn(&Path) -> bool) {
        self.lists.retain(|path, _| keep(path));
    }

    pub(crate) fn clear(&mut self) {
        self.lists.clear();
    }
}

/// The part of sorted `times` in `start..=end`.
fn visible(times: &[f64], start: f64, end: f64) -> &[f64] {
    let from = times.partition_point(|&t| t < start);
    let to = times.partition_point(|&t| t <= end).max(from);
    &times[from..to]
}

/// The marker shapes for one row, inside `inside` (the region's lane area) and only for the
/// visible time: lines and closed paths, never a mesh.
pub(crate) fn marker_shapes(markers: &Markers, inside: Rect, m: &Mapping, missing: Color32, extra: Color32) -> Vec<Shape> {
    let mut shapes = Vec::new();
    if !m.valid() || inside.width() <= 2.0 * DIAMOND_R || inside.height() <= 2.0 {
        return shapes;
    }
    let (start, end) = m.window();
    for &ms in visible(&markers.missing, start, end) {
        let x = m.x_of(ms).clamp(inside.left(), inside.right());
        shapes.push(Shape::line_segment([pos2(x, inside.top()), pos2(x, inside.bottom())], Stroke::new(1.0, missing)));
    }
    let r = DIAMOND_R.min(inside.height() / 2.0 - 1.0);
    let reach = f64::from(r) * m.ms_per_px();
    for &ms in visible(&markers.extra, start - reach, end + reach) {
        let x = m.x_of(ms).clamp(inside.left() + r, inside.right() - r);
        let c = pos2(x, inside.center().y);
        let points = vec![c + vec2(0.0, -r), c + vec2(r, 0.0), c + vec2(0.0, r), c + vec2(-r, 0.0)];
        shapes.push(Shape::closed_line(points, Stroke::new(1.5, extra)));
    }
    shapes
}

/// Paints a row's markers when it has a report. `stale`: the results are being made again.
pub(crate) fn paint_markers(
    painter: &egui::Painter,
    cache: &mut MarkerCache,
    app: &Application,
    diff: &DiffSummary,
    integrity: &RowIntegrity,
    lanes: (Rect, &Mapping),
    stale: bool,
) {
    let Some(report) = integrity.report() else { return };
    let (inside, m) = lanes;
    let p = crate::theme::palette();
    let fade = |c: Color32| if stale { c.gamma_multiply(STALE_FADE) } else { c };
    let lists = cache.get(&diff.path, app.mapset_row_integrity_rev(&diff.path), report);
    painter.extend(marker_shapes(lists, inside, m, fade(p.error), fade(p.warning)));
}

/// What a row's badge shows.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Badge {
    pub(crate) text: String,
    pub(crate) fill: Option<Color32>,
    pub(crate) ink: Color32,
    /// The hover text, also the screen-reader name.
    pub(crate) tip: String,
}

/// The badge for one row (`None`: the Master row, which keeps its tag, or no master picked).
pub(crate) fn badge(integrity: &RowIntegrity, stale: bool, p: &Palette) -> Option<Badge> {
    let outline = |text: &str, ink: Color32, tip: String| Badge { text: text.into(), fill: None, ink, tip };
    let badge = match integrity {
        RowIntegrity::Master | RowIntegrity::NoMaster => return None,
        RowIntegrity::Pending => outline("…", p.muted, CHECKING.into()),
        RowIntegrity::NotChecked(reason) => outline("?", p.muted, format!("Not compared: {reason}")),
        RowIntegrity::Report(report) => report_badge(report, p),
    };
    Some(match integrity {
        RowIntegrity::Report(_) if stale => Badge {
            fill: badge.fill.map(|c| c.gamma_multiply(STALE_FADE)),
            ink: badge.ink.gamma_multiply(STALE_FADE),
            tip: format!("{CHECKING} The master changed; these results are from before.\n{}", badge.tip),
            text: badge.text,
        },
        _ => badge,
    })
}

fn report_badge(report: &IntegrityReport, p: &Palette) -> Badge {
    let count = report.discrepancies();
    if report.blocking > 0 {
        return Badge { text: format!("{count} !"), fill: Some(p.error), ink: Color32::WHITE, tip: format!("{}\n{}", blocked_reason(report), summary(report)) };
    }
    if report.nothing_to_compare() {
        return Badge {
            text: "?".into(),
            fill: None,
            ink: p.warning,
            tip: "Nothing to compare: the master has no sounds at this difficulty's objects (check the offset)".into(),
        };
    }
    if report.is_clean() {
        return Badge { text: "✓".into(), fill: None, ink: p.play, tip: summary(report) };
    }
    Badge { text: count.to_string(), fill: Some(p.warning), ink: p.accent_ink, tip: summary(report) }
}

/// Why Import is blocked on a row: slider heads whose body cannot follow the master's sounds,
/// and other objects the master's sounds cannot be written on as they are.
fn blocked_reason(report: &IntegrityReport) -> String {
    let heads = report.blocking_slider_heads.min(report.blocking);
    let others = report.blocking - heads;
    let mut lines = vec!["Import blocked:".to_string()];
    if heads > 0 {
        let lead = if heads == 1 { "1 slider head needs".to_string() } else { format!("{heads} slider heads need") };
        lines.push(format!(
            "{lead} a fix first. A slider body shares one green line with its head, and that line cannot give the head the master's sounds there. Common causes: a different sliderslide, slidertick or sliderwhistle file at the master's custom index, layered sounds or a hit's own volume in the master there, or an index or volume set on the slider itself."
        ));
    }
    if others > 0 {
        let lead = if others == 1 { "1 object needs".to_string() } else { format!("{others} objects need") };
        lines.push(format!(
            "{lead} a green-line fix first. osu! cannot play the master's sounds there as they are: a timing point or another object is too close for the green line, or the sounds need a sample mix."
        ));
    }
    lines.join(" ")
}

/// The report in words: "3 differences from the master: 2 missing · 1 extra".
pub(crate) fn summary(report: &IntegrityReport) -> String {
    let count = report.discrepancies();
    let parts: Vec<String> = [
        (report.missing, "missing"),
        (report.extra, "extra"),
        (report.child_only, "only in this difficulty"),
        (report.unresolved_pile_ups(), "layered, not compared"),
        (report.volume_only, "volume only"),
        (report.not_checked, "not checked (need a sample mix)"),
    ]
    .into_iter()
    .filter(|(n, _)| *n > 0)
    .map(|(n, what)| format!("{n} {what}"))
    .collect();
    let head = match count {
        0 if report.is_clean() => "Matches the master".to_string(),
        0 => "No differences counted".to_string(),
        1 => "1 difference from the master".to_string(),
        n => format!("{n} differences from the master"),
    };
    if parts.is_empty() { head } else { format!("{head}: {}", parts.join(" · ")) }
}

/// Draws a row's badge in `slot` (the header's top-right corner). Returns its response, or `None`
/// when the row has no badge. A click on it selects the row (its findings show).
pub(crate) fn show_badge(ui: &egui::Ui, slot: Rect, diff: &DiffSummary, integrity: &RowIntegrity, stale: bool) -> Option<egui::Response> {
    let p = crate::theme::palette();
    let badge = badge(integrity, stale, &p)?;
    let painter = ui.painter_at(slot.expand(1.0));
    match badge.fill {
        Some(fill) => painter.rect_filled(slot, crate::theme::RADIUS_SMALL, fill),
        None => painter.rect_stroke(slot, crate::theme::RADIUS_SMALL, Stroke::new(1.0, badge.ink), egui::StrokeKind::Inside),
    };
    painter.text(slot.center(), egui::Align2::CENTER_CENTER, &badge.text, crate::theme::semibold(10.0), badge.ink);
    let response = ui.interact(slot, ui.scope_id().with(("integrity-badge", &diff.path)), Sense::CLICK);
    let label = format!("Integrity {}: {}", diff.version, badge.tip);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    Some(response.on_hover_text(badge.tip))
}

/// The master line above the ruler: the pick, a picker and why nothing is compared. Returns the
/// new pick (`Ask::Master`).
pub(crate) fn master_line(ui: &mut egui::Ui, app: &Application, rows: &[DiffSummary], stale: bool) -> Option<Ask> {
    let p = crate::theme::palette();
    let pick = app.mapset_master();
    let name = |path: &Path| {
        rows.iter()
            .find(|r| r.path == path)
            .map_or_else(|| path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(), |r| r.version.clone())
    };
    let shown = match &pick {
        MasterPick::Auto(path) => format!("{} (automatic)", name(path)),
        MasterPick::User(path) => name(path),
        MasterPick::Ambiguous(_) | MasterPick::None => PICK.to_string(),
    };
    let mut ask = None;
    let bar = egui::Frame::new()
        .fill(p.chrome)
        .inner_margin(egui::Margin::symmetric(0, 1))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.set_height(24.0);
                ui.add_space(8.0);
                ui.label(egui::RichText::new("Master:").size(11.0).color(p.secondary));
                let combo =
                    egui::ComboBox::from_id_salt("overview-master").width(180.0).selected_text(egui::RichText::new(&shown).size(11.0)).show_ui(ui, |ui| {
                        let user = matches!(pick, MasterPick::User(_));
                        if ui.selectable_label(!user, AUTOMATIC).on_hover_text("The one hitsound difficulty with hits").clicked() && user {
                            ask = Some(Ask::Master(None));
                        }
                        for row in rows {
                            let chosen = matches!(&pick, MasterPick::User(path) if *path == row.path);
                            if ui.selectable_label(chosen, &row.version).clicked() && !chosen {
                                ask = Some(Ask::Master(Some(row.path.clone())));
                            }
                        }
                    });
                // A focused picker would take Up/Down/Enter from the screen's own keys (§ 8.1 C1).
                if combo.response.has_focus() {
                    combo.response.surrender_focus();
                }
                let open_master = pick.path().is_some_and(|m| app.document().is_some_and(|d| d.path == m));
                let (text, color) = match &pick {
                    MasterPick::Ambiguous(_) => ("Two or more hitsound difficulties: pick the one to compare the others with".to_string(), p.warning),
                    MasterPick::None => ("No hitsound difficulty with hits: pick the one to compare the others with".to_string(), p.muted),
                    _ if !open_master => (format!("{OPEN_MASTER}: the other difficulties are compared while it is open"), p.muted),
                    _ if stale || app.mapset_overview_in_flight() => (CHECKING.to_string(), p.muted),
                    _ => ("Badges compare each difficulty's hitsounds with the master's".to_string(), p.muted),
                };
                let checking = text == CHECKING;
                if checking {
                    ui.spinner();
                }
                ui.label(egui::RichText::new(text).size(11.0).color(color));
                if pick.path().is_some() {
                    ask = import_button(ui, app, open_master, checking).or(ask.take());
                }
            });
        })
        .response
        .rect;
    ui.painter().hline(bar.left()..=bar.right(), bar.bottom(), egui::Stroke::new(1.0, p.border));
    ask
}

/// The master line's button label.
pub(crate) const IMPORT: &str = "Import master hitsounds…";

/// "Import master hitsounds…": asks for Copy hitsounds in import mode with the flagged
/// difficulties ticked (`Ask::Import`). Off, with the reason on hover, until the open master's
/// results are current and something is flagged.
fn import_button(ui: &mut egui::Ui, app: &Application, open_master: bool, checking: bool) -> Option<Ask> {
    let targets = app.mapset_import_targets();
    let why_not = if !open_master {
        Some("Open the master first: the other difficulties are compared while it is open".to_string())
    } else if checking {
        Some("Wait for the check to finish".to_string())
    } else if targets.is_empty() {
        Some(nothing_to_import(app))
    } else {
        None
    };
    let button = ui.add_enabled(why_not.is_none(), egui::Button::new(egui::RichText::new(IMPORT).size(11.0)));
    // A focused button would take Up/Down/Enter from the screen's own keys (§ 8.1 C1).
    if button.has_focus() {
        button.surrender_focus();
    }
    let n = targets.len();
    let tip = format!(
        "Opens Copy hitsounds from the master with {n} flagged {} ticked. Nothing is written until you review and apply.",
        if n == 1 { "difficulty" } else { "difficulties" }
    );
    let clicked = button.on_hover_text(tip).on_disabled_hover_text(why_not.unwrap_or_default()).clicked();
    clicked.then_some(Ask::Import(targets))
}

/// Why Import has no difficulty to tick, from the children's reports (the button's off hover).
pub(crate) fn nothing_to_import(app: &Application) -> String {
    let rows = &app.mapset_overview().rows;
    // Each row holds its report behind an `Arc`: no report is copied per frame.
    let rows: Vec<RowIntegrity> = rows.iter().map(|r| app.mapset_row_integrity(&r.path)).collect();
    nothing_to_import_in(rows.iter().filter_map(RowIntegrity::report))
}

fn nothing_to_import_in<'a>(reports: impl Iterator<Item = &'a IntegrityReport>) -> String {
    let (mut heads, mut objects, mut offset, mut own) = (0, 0, 0, 0);
    for r in reports {
        if r.blocking_slider_heads > 0 {
            heads += 1;
        } else if r.blocking > 0 {
            objects += 1;
        } else if r.nothing_to_compare() {
            offset += 1;
        } else if r.child_only > 0 && !r.import_would_change() {
            own += 1;
        }
    }
    let blocked = |n: usize, by: &str| match n {
        1 => format!("1 difficulty is blocked by {by} first (hover its red badge)"),
        n => format!("{n} difficulties are blocked by {by} first (hover their red badges)"),
    };
    let mut lines = Vec::new();
    if heads > 0 {
        lines.push(blocked(heads, "slider heads that need a fix"));
    }
    if objects > 0 {
        lines.push(blocked(objects, "objects that need a green-line fix"));
    }
    if offset > 0 {
        let (lead, its) = if offset == 1 { ("1 difficulty".to_string(), "its") } else { (format!("{offset} difficulties"), "their") };
        lines.push(format!("{lead}: the master's hits do not line up with any of {its} objects (check the offset)"));
    }
    if own > 0 {
        let (lead, its) = if own == 1 { ("1 difficulty only has".to_string(), "its") } else { (format!("{own} difficulties only have"), "their") };
        lines.push(format!("{lead} sounds of {its} own left: Import keeps them, remove them by hand"));
    }
    if lines.is_empty() {
        return "Nothing to import: no difficulty differs from the master in a way Import can fix".to_string();
    }
    format!("Nothing to import:\n• {}", lines.join("\n• "))
}

/// The picker's text when no master is picked.
pub(crate) const PICK: &str = "Pick a master";
/// The picker's option that goes back to the automatic pick.
pub(crate) const AUTOMATIC: &str = "Automatic";

/// One list item: a finding or a layered moment.
enum Item<'a> {
    Finding(&'a Finding),
    Layered(f64, usize),
}

impl Item<'_> {
    fn ms(&self) -> f64 {
        match self {
            Item::Finding(f) => f.time.ms(),
            Item::Layered(ms, _) => *ms,
        }
    }
}

/// The findings list beside the rows, for the selected difficulty when it has differences. A click
/// opens that difficulty at the item's time (`Ask::Open`).
pub(crate) fn findings_panel(ui: &mut egui::Ui, app: &Application, selected: Option<&DiffSummary>) -> Option<Ask> {
    let row = selected?;
    let integrity = app.mapset_row_integrity(&row.path);
    let report = integrity.report().filter(|r| !r.findings.is_empty() || !r.pile_ups.is_empty())?;
    let p = crate::theme::palette();
    let mut items: Vec<Item<'_>> =
        report.findings.iter().map(Item::Finding).chain(report.pile_ups.iter().map(|u| Item::Layered(u.time.ms(), u.layers.len()))).collect();
    items.sort_by(|a, b| a.ms().total_cmp(&b.ms()));
    items.truncate(MAX_FINDINGS);
    let mut ask = None;
    egui::Panel::right("overview-findings")
        .exact_size(FINDINGS_W)
        .resizable(false)
        .frame(egui::Frame::new().fill(p.panel).inner_margin(egui::Margin::same(8)))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(format!("Differences in [{}]", row.version)).strong().color(p.text));
            ui.label(egui::RichText::new(summary(report)).size(11.0).color(p.secondary));
            if app.document().is_none_or(|d| d.path != row.path) {
                ui.label(
                    egui::RichText::new(format!("Clicking opens [{}] and closes the master. Open the master again to see these results.", row.version))
                        .size(11.0)
                        .color(p.muted),
                );
            }
            ui.separator();
            let height = ui.text_style_height(&egui::TextStyle::Button) + ui.spacing().item_spacing.y;
            egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, height, items.len(), |ui, range| {
                for item in &items[range] {
                    let text = match item {
                        Item::Finding(f) => finding_text(f),
                        Item::Layered(ms, layers) => format!("{} – Layered, not compared ({layers} sounds)", stamp(*ms)),
                    };
                    let button = ui.add(egui::Button::new(egui::RichText::new(text).size(11.0)).frame(false));
                    if button.on_hover_text(format!("Open [{}] at this time", row.version)).clicked() {
                        ask = Some(Ask::Open { path: row.path.clone(), ms: item.ms() });
                    }
                }
            });
        });
    ask
}

/// osu!'s timestamp: `01:02:345`.
pub(crate) fn stamp(ms: f64) -> String {
    let whole = ms.max(0.0).floor() as u64;
    format!("{:02}:{:02}:{:03}", whole / 60000, whole / 1000 % 60, whole % 1000)
}

/// One finding in words: "00:01:000 – Missing soft whistle".
pub(crate) fn finding_text(f: &Finding) -> String {
    let names = |lanes: &[SampleIdentity]| lanes.iter().map(sound_name).collect::<Vec<_>>().join(", ");
    let what = match f.kind {
        FindingKind::Missing => format!("Missing {}", names(&f.add)),
        FindingKind::Extra => format!("Extra {}", names(&f.remove)),
        FindingKind::MissingAndExtra => format!("Missing {}, extra {}", names(&f.add), names(&f.remove)),
        FindingKind::VolumeOnly => match f.volume {
            Some((now, master)) => format!("Volume {now}%, master {master}%"),
            None => "Volume differs".to_string(),
        },
        FindingKind::ChildOnly => format!("Only here: {}", names(&f.remove)),
    };
    format!("{} – {what}", stamp(f.time.ms()))
}

/// A sound in a mapper's words: "soft whistle", "drum clap 3", or the file name.
pub(crate) fn sound_name(lane: &SampleIdentity) -> String {
    match lane {
        SampleIdentity::File(name) => name.clone(),
        SampleIdentity::Standard { set, sound, index } => {
            let set = match set {
                SampleSet::Normal => "normal",
                SampleSet::Soft => "soft",
                SampleSet::Drum => "drum",
            };
            let sound = match sound {
                Sound::Hit(Hitsound::Normal) => "hitnormal",
                Sound::Hit(Hitsound::Whistle) => "whistle",
                Sound::Hit(Hitsound::Finish) => "finish",
                Sound::Hit(Hitsound::Clap) => "clap",
                Sound::Slider(SliderSound::Slide) => "slider slide",
                Sound::Slider(SliderSound::Whistle) => "slider whistle",
                Sound::Slider(SliderSound::Tick) => "slider tick",
            };
            if index.get() > 1 { format!("{set} {sound} {}", index.get()) } else { format!("{set} {sound}") }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::view::View;
    use super::*;
    use dawsu_foundation::{CustomIndex, SongTime};
    use dawsu_hitsounding::integrity::PileUp;
    use dawsu_hitsounding::model::Place;

    const INSIDE: Rect = Rect { min: egui::Pos2 { x: 100.0, y: 50.0 }, max: egui::Pos2 { x: 1100.0, y: 90.0 } };
    const RED: Color32 = Color32::RED;
    const GOLD: Color32 = Color32::GOLD;

    fn whistle() -> SampleIdentity {
        SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Whistle), index: CustomIndex::new(1) }
    }

    fn finding(ms: f64, kind: FindingKind) -> Finding {
        Finding {
            time: SongTime::from_ms(ms),
            place: Place::NoObject,
            kind,
            add: vec![whistle()],
            remove: vec![whistle()],
            volume: Some((70, 80)),
            mixed_gains: false,
        }
    }

    fn report() -> IntegrityReport {
        IntegrityReport {
            findings: vec![
                finding(1000.0, FindingKind::Missing),
                finding(2000.0, FindingKind::Extra),
                finding(3000.0, FindingKind::MissingAndExtra),
                finding(4000.0, FindingKind::ChildOnly),
                finding(5000.0, FindingKind::VolumeOnly),
            ],
            missing: 2,
            extra: 2,
            child_only: 1,
            volume_only: 1,
            compared: 4,
            covered: 4,
            child_objects: 5,
            ..IntegrityReport::default()
        }
    }

    fn mapping(duration: f64) -> Mapping {
        View::default().mapping(INSIDE.left(), INSIDE.width(), duration)
    }

    #[test]
    fn child_markers_put_a_red_line_per_missing_and_a_hollow_diamond_per_extra() {
        let lists = markers(&report());
        assert_eq!(lists, Markers { missing: vec![1000.0, 3000.0], extra: vec![2000.0, 3000.0, 4000.0] });
        let m = mapping(10_000.0);
        let shapes = marker_shapes(&lists, INSIDE, &m, RED, GOLD);
        let lines: Vec<f32> = shapes
            .iter()
            .filter_map(|s| match s {
                Shape::LineSegment { points, stroke } if stroke.color == RED => Some(points[0].x),
                _ => None,
            })
            .collect();
        assert_eq!(lines, vec![m.x_of(1000.0), m.x_of(3000.0)], "a red line per Missing moment");
        let diamonds: Vec<f32> = shapes
            .iter()
            .filter_map(|s| match s {
                Shape::Path(path) if path.closed && path.fill == Color32::TRANSPARENT && path.points.len() == 4 => Some(path.points[0].x),
                _ => None,
            })
            .collect();
        assert_eq!(diamonds, vec![m.x_of(2000.0), m.x_of(3000.0), m.x_of(4000.0)], "a hollow diamond per Extra or child-only moment");
        assert_eq!(shapes.len(), 5, "nothing at the volume-only moment");
        assert!(shapes.iter().all(|s| !matches!(s, Shape::Mesh(_)) && INSIDE.contains_rect(s.visual_bounding_rect().shrink(0.75))), "{shapes:?}");
    }

    #[test]
    fn markers_cull_to_the_visible_time() {
        let lists = markers(&report());
        let mut view = View::default();
        view.set_zoom(8.0);
        let m = view.mapping(INSIDE.left(), INSIDE.width(), 10_000.0);
        let (start, end) = m.window();
        let shapes = marker_shapes(&lists, INSIDE, &m, RED, GOLD);
        let wanted = [1000.0, 3000.0, 2000.0, 3000.0, 4000.0].iter().filter(|&&t| t >= start - 100.0 && t <= end + 100.0).count();
        assert_eq!(shapes.len(), wanted, "only the visible time: {start}..{end}");
    }

    #[test]
    fn marker_lists_rebuild_only_on_integrity_rev_change() {
        let mut cache = MarkerCache::default();
        let path = Path::new("Hard.osu");
        let first = cache.get(path, 1, &report()).clone();
        for _ in 0..5 {
            assert_eq!(cache.get(path, 1, &report()), &first);
        }
        assert_eq!(cache.builds, 1, "same integrity_rev: no rebuild");
        let mut fewer = report();
        fewer.findings.truncate(1);
        assert_eq!(cache.get(path, 2, &fewer).missing, vec![1000.0]);
        assert_eq!(cache.builds, 2, "a new integrity_rev rebuilds the row");
    }

    #[test]
    fn badge_shows_count_check_blocked_and_reasons() {
        let p = crate::theme::DARK;
        let count = badge(&RowIntegrity::Report(report().into()), false, &p).unwrap();
        assert_eq!((count.text.as_str(), count.fill), ("4", Some(p.warning)));
        assert!(count.tip.starts_with("4 differences from the master: 2 missing · 2 extra · 1 only in this difficulty · 1 volume only"), "{}", count.tip);
        let clean = IntegrityReport { covered: 3, compared: 3, child_objects: 3, ..IntegrityReport::default() };
        assert_eq!(badge(&RowIntegrity::Report(clean.clone().into()), false, &p).unwrap().text, "✓");
        let blocked = IntegrityReport { blocking: 2, ..clean.clone() };
        let b = badge(&RowIntegrity::Report(blocked.into()), false, &p).unwrap();
        assert_eq!((b.text.as_str(), b.fill), ("0 !", Some(p.error)));
        assert!(b.tip.starts_with("Import blocked: 2 objects need a green-line fix first"), "{}", b.tip);
        let layered = IntegrityReport { pile_ups: vec![PileUp { time: SongTime::from_ms(1.0), place: Place::NoObject, layers: vec![] }], ..clean };
        let l = badge(&RowIntegrity::Report(layered.into()), false, &p).unwrap();
        assert_eq!(l.text, "1", "a layered moment counts, never clean");
        assert!(l.tip.contains("1 layered, not compared"), "{}", l.tip);
        let why = badge(&RowIntegrity::NotChecked(OPEN_MASTER.into()), false, &p).unwrap();
        assert_eq!((why.text.as_str(), why.tip.as_str()), ("?", "Not compared: Open the master to compare"));
        assert_eq!(badge(&RowIntegrity::Pending, false, &p).unwrap().tip, CHECKING);
        assert_eq!(badge(&RowIntegrity::Master, false, &p), None);
        assert_eq!(badge(&RowIntegrity::NoMaster, false, &p), None);
        let stale = badge(&RowIntegrity::Report(report().into()), true, &p).unwrap();
        assert!(stale.tip.starts_with(CHECKING) && stale.fill != Some(p.warning), "dimmed with Checking…");
    }

    fn clean() -> IntegrityReport {
        IntegrityReport { covered: 3, compared: 3, child_objects: 3, ..IntegrityReport::default() }
    }

    #[test]
    fn blocked_slider_heads_name_the_slider_head_not_a_sample_mix() {
        let p = crate::theme::DARK;
        let heads = IntegrityReport { blocking: 2, blocking_slider_heads: 2, ..clean() };
        let tip = badge(&RowIntegrity::Report(heads.into()), false, &p).unwrap().tip;
        assert!(tip.starts_with("Import blocked: 2 slider heads need a fix first. A slider body shares one green line with its head"), "{tip}");
        assert!(tip.contains("sliderslide, slidertick or sliderwhistle file") && !tip.contains("sample mix on a green line"), "{tip}");
        assert!(!tip.contains("objects need"), "no other blocked objects: {tip}");
        let both = IntegrityReport { blocking: 3, blocking_slider_heads: 1, ..clean() };
        let tip = badge(&RowIntegrity::Report(both.into()), false, &p).unwrap().tip;
        assert!(tip.starts_with("Import blocked: 1 slider head needs a fix first."), "{tip}");
        assert!(tip.contains("2 objects need a green-line fix first. osu! cannot play the master's sounds there"), "{tip}");
    }

    #[test]
    fn nothing_to_import_names_each_real_reason() {
        let text = |reports: &[IntegrityReport]| nothing_to_import_in(reports.iter());
        let heads = IntegrityReport { blocking: 1, blocking_slider_heads: 1, ..clean() };
        let objects = IntegrityReport { blocking: 1, ..clean() };
        let offset = IntegrityReport { child_objects: 3, uncovered_neutral: 3, ..IntegrityReport::default() };
        let own = IntegrityReport { child_only: 1, ..clean() };
        assert_eq!(
            text(&[heads.clone(), heads, objects, offset, own.clone(), own, clean()]),
            "Nothing to import:\n\
             • 2 difficulties are blocked by slider heads that need a fix first (hover their red badges)\n\
             • 1 difficulty is blocked by objects that need a green-line fix first (hover its red badge)\n\
             • 1 difficulty: the master's hits do not line up with any of its objects (check the offset)\n\
             • 2 difficulties only have sounds of their own left: Import keeps them, remove them by hand"
        );
        assert_eq!(text(&[clean()]), "Nothing to import: no difficulty differs from the master in a way Import can fix");
    }

    #[test]
    fn findings_read_as_osu_timestamps() {
        assert_eq!(finding_text(&finding(61_234.0, FindingKind::Missing)), "01:01:234 – Missing soft whistle");
        assert_eq!(finding_text(&finding(1000.0, FindingKind::MissingAndExtra)), "00:01:000 – Missing soft whistle, extra soft whistle");
        assert_eq!(finding_text(&finding(1000.0, FindingKind::VolumeOnly)), "00:01:000 – Volume 70%, master 80%");
        let clap3 = SampleIdentity::Standard { set: SampleSet::Drum, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(3) };
        assert_eq!(sound_name(&clap3), "drum clap 3");
    }
}

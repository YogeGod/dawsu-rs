//! How each difficulty's hitsounds compare with the main difficulty's (P3-03 S6), as worked out
//! off-thread by `dawsu_application`'s overview job.
//!
//! The list of differences is `differences`. Read-only: nothing here edits a map or writes a file
//! (osu! Ranking Criteria).

use super::Ask;
use crate::theme::Palette;
use dawsu_application::Application;
use dawsu_application::mapset_overview::DiffSummary;
use dawsu_application::mapset_overview::integrity::{MasterPick, RowIntegrity};
use dawsu_foundation::{Hitsound, SampleIdentity, SampleSet, SliderSound, Sound};
use dawsu_hitsounding::integrity::{Finding, FindingKind, IntegrityReport};
use eframe::egui::{self, Color32, Rect, Sense};
use std::path::Path;

/// How much a row's words and marks fade while its result is out of date.
const STALE_FADE: f32 = 0.45;
/// Said while the main difficulty is closed: what dawsu! keeps beside its `.osu` is not in there.
pub(crate) const SAVED_FILE: &str = "Compared with the saved file";
/// Shown while the results are being made again.
pub(crate) const CHECKING: &str = "Checking…";

/// How a row compares with the main difficulty, in a few words.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Verdict {
    pub(crate) text: String,
    pub(crate) ink: Color32,
    /// The hover text, also the screen-reader name.
    pub(crate) tip: String,
}

/// The color of a missing hit, readable as text on a row.
pub(crate) fn missing_ink(p: &Palette) -> Color32 {
    crate::schemes::text_on(p.error, p.control)
}

/// A mark or word color, faded while the results are being made again.
pub(crate) fn faded(color: Color32, stale: bool) -> Color32 {
    if stale { color.gamma_multiply(STALE_FADE) } else { color }
}

/// The words for one row (`None`: the main difficulty itself, or none picked).
pub(crate) fn verdict(integrity: &RowIntegrity, stale: bool, p: &Palette) -> Option<Verdict> {
    let say = |text: &str, ink: Color32, tip: String| Verdict { text: text.into(), ink, tip };
    let report = match integrity {
        RowIntegrity::Master | RowIntegrity::NoMaster => return None,
        RowIntegrity::Pending => return Some(say(CHECKING, p.muted, CHECKING.into())),
        RowIntegrity::NotChecked(reason) => return Some(say("Not compared", p.muted, format!("Not compared: {reason}"))),
        RowIntegrity::Report(report) => report,
    };
    let count = report.discrepancies();
    let mut out = if report.blocking > 0 {
        say("Copy blocked", missing_ink(p), format!("{}\n{}", blocked_reason(report), summary(report)))
    } else if report.nothing_to_compare() {
        let tip = "Nothing to compare: the main difficulty has no sounds at this difficulty's objects (check the offset)";
        say("Nothing in common", p.warning, tip.into())
    } else if report.is_clean() {
        say("✓ Matches", p.play, summary(report))
    } else if count == report.missing && report.extra == 0 {
        say(&format!("{count} missing"), missing_ink(p), summary(report))
    } else {
        say(&if count == 1 { "1 difference".to_string() } else { format!("{count} differences") }, p.warning, summary(report))
    };
    if stale {
        out.ink = faded(out.ink, true);
        out.tip = format!("{CHECKING} The main difficulty changed; these results are from before.\n{}", out.tip);
    }
    Some(out)
}

/// Why Copy is blocked on a row: slider heads whose body cannot follow the main difficulty's sounds,
/// and other objects the main difficulty's sounds cannot be written on as they are.
fn blocked_reason(report: &IntegrityReport) -> String {
    let heads = report.blocking_slider_heads.min(report.blocking);
    let others = report.blocking - heads;
    let mut lines = vec!["Copy blocked:".to_string()];
    if heads > 0 {
        let lead = if heads == 1 { "1 slider head needs".to_string() } else { format!("{heads} slider heads need") };
        lines.push(format!(
            "{lead} a fix first. A slider body shares one green line with its head, and that line cannot give the head the main difficulty's sounds there. Common causes: a different sliderslide, slidertick or sliderwhistle file at the main difficulty's custom index, layered sounds or a hit's own volume in the main difficulty there, or an index or volume set on the slider itself."
        ));
    }
    if others > 0 {
        let lead = if others == 1 { "1 object needs".to_string() } else { format!("{others} objects need") };
        lines.push(format!(
            "{lead} a green-line fix first. osu! cannot play the main difficulty's sounds there as they are: a timing point or another object is too close for the green line, or the sounds need a sample mix."
        ));
    }
    lines.join(" ")
}

/// The report in words: "3 differences from the main difficulty: 2 missing · 1 extra".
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
        0 if report.is_clean() => "Matches the main difficulty".to_string(),
        0 => "No differences counted".to_string(),
        1 => "1 difference from the main difficulty".to_string(),
        n => format!("{n} differences from the main difficulty"),
    };
    if parts.is_empty() { head } else { format!("{head}: {}", parts.join(" · ")) }
}

/// The words' hover and click, over `rect` where the row painted them. A click selects the row and
/// lists its differences.
pub(crate) fn verdict_response(ui: &egui::Ui, rect: Rect, diff: &DiffSummary, verdict: &Verdict) -> egui::Response {
    let response = ui.interact(rect.expand2(egui::vec2(4.0, 6.0)), egui::Id::unique(("overview-verdict", &diff.path)), Sense::CLICK);
    let label = format!("Integrity {}: {}", diff.version, verdict.tip);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    response.on_hover_text(&verdict.tip)
}

/// A difficulty's name in the picker and the texts.
pub(crate) fn name_of(rows: &[DiffSummary], path: &Path) -> String {
    let stem = || path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    rows.iter().find(|r| r.path == path).map_or_else(stem, |r| r.version.clone())
}

/// "Main difficulty" and its picker, right to left. Returns the new pick (`Ask::Master`).
pub(crate) fn main_picker(ui: &mut egui::Ui, app: &Application, rows: &[DiffSummary]) -> Option<Ask> {
    let p = crate::theme::palette();
    let pick = app.mapset_master();
    let shown = match &pick {
        MasterPick::Auto(path) => format!("{AUTOMATIC} ({})", name_of(rows, path)),
        MasterPick::User(path) => name_of(rows, path),
        MasterPick::Ambiguous(_) | MasterPick::None => PICK.to_string(),
    };
    let mut ask = None;
    let combo = crate::controls::combo("overview-master").width(150.0).truncate().selected_text(egui::RichText::new(&shown).size(12.0)).show_ui(ui, |ui| {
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
    if pick.path().is_none() {
        // Nothing is compared until the mapper picks: point at the picker.
        ui.painter().rect_stroke(combo.response.rect, crate::theme::CONTROL, egui::Stroke::new(1.0, p.warning), egui::StrokeKind::Inside);
    }
    combo.response.on_hover_text("The difficulty the others are compared with, and copied from");
    // A narrow names column has room for the picker only.
    let label = ui.painter().layout_no_wrap("Main difficulty".into(), egui::FontId::proportional(12.0), p.muted);
    if label.size().x <= ui.available_width() {
        ui.label(egui::RichText::new("Main difficulty").size(12.0).color(p.muted));
    }
    ask
}

/// Why the difficulties are not compared right now, or that the check still runs. `None` when
/// there is nothing to say.
pub(crate) fn notice(app: &Application, stale: bool) -> Option<(String, Color32)> {
    let p = crate::theme::palette();
    let pick = app.mapset_master();
    match &pick {
        MasterPick::Ambiguous(_) => Some(("Two or more hitsound difficulties: pick the main one to compare the others with".into(), p.warning)),
        MasterPick::None => Some(("No hitsound difficulty with hits: pick a main difficulty to compare the others with".into(), p.secondary)),
        _ if stale || app.mapset_overview_in_flight() => Some((CHECKING.into(), p.secondary)),
        _ if !app.mapset_master_is_open() => Some((SAVED_FILE.into(), p.secondary)),
        _ => None,
    }
}

/// The copy button's words before the count, also how screen readers and tests find it.
pub(crate) const COPY_TO: &str = "Copy to";

/// "Copy to 4 difficulties…": asks for Import master hitsounds with the flagged
/// difficulties ticked (`Ask::Import`). Off, with the reason on hover, until the open main
/// difficulty's results are current and something is flagged. `None` without a main difficulty.
pub(super) fn copy_button(app: &Application, stale: bool) -> Option<(String, Vec<std::path::PathBuf>, Result<String, String>)> {
    app.mapset_master().path()?;
    let targets = app.mapset_import_targets();
    let why_not = if !app.mapset_master_is_open() {
        Some("Open the main difficulty first".to_string())
    } else if stale || app.mapset_overview_in_flight() {
        Some("Wait for the check to finish".to_string())
    } else if targets.is_empty() {
        Some(nothing_to_import(app))
    } else {
        None
    };
    let text = match targets.len() {
        0 => format!("{COPY_TO} the others…"),
        1 => format!("{COPY_TO} 1 difficulty…"),
        n => format!("{COPY_TO} {n} difficulties…"),
    };
    let tip = "Opens Import master hitsounds with the difficulties that differ ticked. Nothing is written until you review and apply.".to_string();
    Some((text, targets, why_not.map_or(Ok(tip), Err)))
}

/// Why Copy has no difficulty to tick, from the children's reports (the button's hover while it is off).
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
        1 => format!("1 difficulty is blocked by {by} first (hover its \"Copy blocked\")"),
        n => format!("{n} difficulties are blocked by {by} first (hover their \"Copy blocked\")"),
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
        lines.push(format!("{lead}: the main difficulty's hits do not line up with any of {its} objects (check the offset)"));
    }
    if own > 0 {
        let (lead, its) = if own == 1 { ("1 difficulty only has".to_string(), "its") } else { (format!("{own} difficulties only have"), "their") };
        lines.push(format!("{lead} sounds of {its} own left: Copy keeps them, remove them by hand"));
    }
    if lines.is_empty() {
        return "Nothing to copy: no difficulty differs from the main one in a way Copy can fix".to_string();
    }
    format!("Nothing to copy:\n• {}", lines.join("\n• "))
}

/// The picker's text when no main difficulty is picked.
pub(crate) const PICK: &str = "Pick one";
/// The picker's option that goes back to the automatic pick.
pub(crate) const AUTOMATIC: &str = "Automatic";

/// osu!'s timestamp: `01:02:345`.
pub(crate) fn stamp(ms: f64) -> String {
    let whole = ms.max(0.0).floor() as u64;
    format!("{:02}:{:02}:{:03}", whole / 60000, whole / 1000 % 60, whole % 1000)
}

/// One finding in words: "Missing soft whistle".
pub(crate) fn finding_text(f: &Finding) -> String {
    let names = |lanes: &[SampleIdentity]| lanes.iter().map(sound_name).collect::<Vec<_>>().join(", ");
    match f.kind {
        FindingKind::Missing => format!("Missing {}", names(&f.add)),
        FindingKind::Extra => format!("Extra {}", names(&f.remove)),
        FindingKind::MissingAndExtra => format!("Missing {}, extra {}", names(&f.add), names(&f.remove)),
        FindingKind::VolumeOnly => match f.volume {
            Some((now, master)) => format!("Volume {now}%, main {master}%"),
            None => "Volume differs".to_string(),
        },
        FindingKind::ChildOnly => format!("Only here: {}", names(&f.remove)),
    }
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
#[path = "../../../../tests/apps/gui/unit/overview_screen/integrity.rs"]
mod tests;

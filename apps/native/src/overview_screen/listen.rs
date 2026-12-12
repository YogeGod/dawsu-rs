//! Listening on the Overview (P3-04 S5): the `S` button at the left of each row header plays only
//! that difficulty, and the amber "Listening to" label in the header names the difficulty heard
//! when it is not the open one; a click on the label goes back to the open difficulty. The
//! "Listening to" combo picks All or one difficulty, and the keys `S` and `A` do the same from the
//! keyboard. Listening only: nothing here places or edits a hit, and no click or key changes a file.

use super::Ask;
use super::sections_ui;
use dawsu_application::Application;
use dawsu_application::mapset_overview::{DiffSummary, RowStatus};
use eframe::egui::{self, Rect, Sense, pos2, vec2};
use std::path::Path;

/// The `S` button's size (plan § 3.4).
pub(crate) const S_SIZE: f32 = 16.0;
/// The `S` button's hover text.
pub(crate) const S_TOOLTIP: &str =
    "Listen to this difficulty only. Plays the saved file. A lane solo in the editor also silences its other lanes. Key: S on the selected row.";
/// The `S` hover text on the open row, where it is off.
pub(crate) const OPEN_TOOLTIP: &str =
    "This difficulty is open: it plays with your unsaved edits when nothing is soloed. To go back to it, press A or click the Listening to label.";
/// Solos the selected row, or goes back to the open difficulty when that row is soloed.
pub(crate) const SOLO_KEY: egui::Key = egui::Key::S;
/// Goes back to the open difficulty ("All").
pub(crate) const ALL_KEY: egui::Key = egui::Key::A;
/// The combo's first entry: every lane of the open difficulty.
pub(crate) const ALL: &str = "All";

/// The `S` button's screen-reader name.
pub(crate) fn s_label(version: &str) -> String {
    format!("S: {version}")
}

/// How the `S` button draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Look {
    /// This row is soloed.
    Lit,
    /// The open row while no solo is asked for: it is the one heard.
    Heard,
    Plain,
    /// The row is not `Ready`, or it is the open row while another row is soloed.
    Off,
}

/// The solo ask for `path`: a solo, or back to the open difficulty when `path` is soloed now.
/// The open row never asks for its own solo (that would play the saved file without the unsaved
/// edits): it only goes back to the open difficulty, and only when another row is soloed.
fn toggle(app: &Application, path: &Path, is_open: bool) -> Option<Ask> {
    let solo = app.overview_solo();
    if is_open {
        return solo.is_some().then_some(Ask::Solo(None));
    }
    Some(Ask::Solo((solo != Some(path)).then(|| path.to_path_buf())))
}

/// Draws the `S` button at the left of a row header, centred on the row, and returns a solo ask:
/// `Some(path)` solos the row, `None` (on the lit row) goes back to the open difficulty. It is off
/// on the open row, which is heard with its unsaved edits whenever nothing is soloed.
pub(crate) fn s_button(ui: &egui::Ui, app: &Application, row: Rect, diff: &DiffSummary, is_open: bool) -> Option<Ask> {
    let p = crate::theme::palette();
    let rect = Rect::from_min_size(pos2(row.left() + 8.0, row.center().y - S_SIZE / 2.0), vec2(S_SIZE, S_SIZE));
    let ready = diff.status == RowStatus::Ready;
    let solo = app.overview_solo();
    let enabled = ready && !is_open;
    let look = if ready && solo.is_none() && is_open {
        Look::Heard
    } else if !enabled {
        Look::Off
    } else if solo.is_some_and(|s| s == diff.path) {
        Look::Lit
    } else {
        Look::Plain
    };
    // `ui.interact`, never a focusable button: Up/Down/Enter stay with the screen (§ 8.1 C1).
    let response = ui.interact(rect, egui::Id::unique(("overview-solo", &diff.path)), if enabled { Sense::CLICK } else { Sense::hover() });
    let label = s_label(&diff.version);
    response.widget_info(|| {
        let mut info = egui::WidgetInfo::labeled(egui::Role::Button, enabled, label.clone());
        info.selected = Some(look == Look::Lit);
        info
    });
    let (fill, ink) = match look {
        Look::Lit => (p.warning, p.accent_ink),
        Look::Heard => (p.warning.gamma_multiply(0.25), p.text),
        Look::Plain if response.hovered() => (p.hover, p.text),
        Look::Plain => (p.canvas, p.text),
        Look::Off => (p.canvas, p.disabled),
    };
    let painter = ui.painter_at(rect);
    painter.rect(rect, crate::theme::RADIUS_SMALL, fill, egui::Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
    painter.text(rect.center(), egui::Align2::CENTER_CENTER, "S", crate::theme::semibold(10.0), ink);
    if !ready {
        response.on_hover_text(unplayable(diff));
        return None;
    }
    if is_open {
        response.on_hover_text(OPEN_TOOLTIP);
        return None;
    }
    let clicked = response.on_hover_text(S_TOOLTIP).clicked();
    clicked.then(|| toggle(app, &diff.path, false)).flatten()
}

/// Why a row can't be played (the `S` tooltip on a row that is not `Ready`).
pub(crate) fn unplayable(diff: &DiffSummary) -> String {
    let why = super::rows::status_note(&diff.status);
    if why.is_empty() { format!("{} can't be played", diff.version) } else { format!("{} can't be played: {why}", diff.version) }
}

/// The listening keys on the Overview: `S` solos or un-solos the selected row, `A` goes back to the
/// open difficulty and `L` sets the cycle to the section under the playhead. They are taken before
/// the keymap sees the press, so no editing command runs.
pub(crate) fn keys(ctx: &egui::Context, app: &Application, selected: Option<&Path>, sections: &mut sections_ui::Cache) -> Option<Ask> {
    let (solo_key, all_key, cycle_key) = ctx.input_mut(|i| {
        (
            i.consume_key(egui::Modifiers::NONE, SOLO_KEY),
            i.consume_key(egui::Modifiers::NONE, ALL_KEY),
            i.consume_key(egui::Modifiers::NONE, sections_ui::CYCLE_KEY),
        )
    });
    let open = app.document().map(|d| d.path.as_path());
    let mut ask = None;
    if solo_key && let Some(path) = selected {
        ask = toggle(app, path, open == Some(path));
    }
    if all_key && app.overview_solo().is_some() {
        ask = ask.or(Some(Ask::Solo(None)));
    }
    if cycle_key {
        let cycle = sections_ui::cycle_ask(app, sections);
        if cycle.is_none() {
            // Else the key looks broken: say why nothing happened.
            crate::toasts::show(crate::toasts::Input {
                tone: "info",
                title: "No section here".into(),
                body: "Move the playhead into a section (add bookmarks to make sections), then press L.".into(),
                ..Default::default()
            });
        }
        ask = ask.or(cycle);
    }
    ask
}

/// The label text, or `None` while the open difficulty is both heard and asked for. While a solo
/// loads it names the difficulty asked for ("Loading Insane…").
pub(crate) fn label_text(app: &Application) -> Option<String> {
    let to = app.listening_to()?;
    if !to.loading {
        return Some(format!("Listening to: {}", to.version));
    }
    let requested = app.overview_solo();
    let name = requested.and_then(|r| app.mapset_overview().rows.iter().find(|row| row.path == r)).map_or(to.version, |row| row.version.clone());
    Some(format!("Loading {name}…"))
}

/// The amber label in the header (named by its text); a click asks to go back to the open
/// difficulty.
pub(crate) fn label(ui: &mut egui::Ui, text: &str) -> Option<Ask> {
    let amber = crate::theme::palette().warning;
    let galley = ui.painter().layout_no_wrap(text.to_owned(), egui::FontId::proportional(12.0), amber);
    let (rect, response) = ui.allocate_exact_size(galley.size() + vec2(8.0, 4.0), Sense::CLICK);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
    if response.hovered() {
        ui.painter().rect_filled(rect, crate::theme::RADIUS_SMALL, crate::theme::palette().hover);
    }
    ui.painter().galley(rect.min + vec2(4.0, 2.0), galley, amber);
    response.on_hover_text("Go back to the open difficulty (A)").clicked().then_some(Ask::Solo(None))
}

/// The header's "Listening to": the amber label while another difficulty is heard (a click goes
/// back), else a plain caption; then the combo of All and each row. Picking All or the open row
/// goes back to the open difficulty; picking another row solos it.
pub(crate) fn header(ui: &mut egui::Ui, app: &Application, rows: &[DiffSummary], anchor: Option<&Path>, anchor_name: &str) -> Option<Ask> {
    let p = crate::theme::palette();
    let mut ask = match label_text(app) {
        Some(text) => label(ui, &text),
        None => {
            ui.label(egui::RichText::new("Listening to").size(12.0).color(p.text));
            None
        }
    };
    let solo = app.overview_solo();
    let all = format!("{ALL}: {anchor_name}");
    let current = solo.and_then(|s| rows.iter().find(|r| r.path == s)).map_or_else(|| all.clone(), |r| r.version.clone());
    let combo = egui::ComboBox::from_id_salt("overview-listening").selected_text(current).show_ui(ui, |ui| {
        let mut pick = None;
        if ui.selectable_label(solo.is_none(), all.as_str()).on_hover_text("The open difficulty, with your unsaved edits (A)").clicked() {
            pick = Some(Ask::Solo(None));
        }
        for row in rows {
            let is_open = anchor == Some(row.path.as_path());
            let ready = row.status == RowStatus::Ready;
            let item = ui.add_enabled(ready, egui::Button::selectable(solo == Some(row.path.as_path()), row.version.as_str()));
            let hover = if is_open { "The open difficulty, with your unsaved edits" } else { "Plays the saved file (S on the selected row)" };
            let item = if ready { item.on_hover_text(hover) } else { item.on_disabled_hover_text(unplayable(row)) };
            if item.clicked() {
                pick = Some(Ask::Solo((!is_open).then(|| row.path.clone())));
            }
        }
        pick
    });
    // A focused combo would take Up/Down/Enter from the screen's own keys (§ 8.1 C1).
    let button = combo.response.on_hover_text("Pick the difficulty to listen to");
    if button.has_focus() {
        button.surrender_focus();
    }
    if let Some(pick) = combo.inner.flatten() {
        ask = Some(pick);
    }
    ask
}

//! Listening on the Overview (P3-04 S5): the `S` button at the left of each row header plays only
//! that difficulty, and the amber "Listening to" label in the header names the difficulty heard
//! when it is not the open one; a click on the label goes back to the open difficulty.
//! Listening only: nothing here places or edits a hit, and no click changes a file.

use super::Ask;
use dawsu_application::Application;
use dawsu_application::mapset_overview::{DiffSummary, RowStatus};
use eframe::egui::{self, Rect, Sense, pos2, vec2};

/// The `S` button's size (plan § 3.4).
pub(crate) const S_SIZE: f32 = 16.0;
/// The Cycle amber (`#ffd60a`, vault `design/ui-spec.md`).
pub(crate) const AMBER: egui::Color32 = egui::Color32::from_rgb(0xff, 0xd6, 0x0a);
/// The `S` button's hover text.
pub(crate) const S_TOOLTIP: &str = "Listen to this difficulty only. Plays the saved file. A lane solo in the editor also silences its other lanes.";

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
    /// The row is not `Ready`: it can't be played.
    Off,
}

/// Draws the `S` button at the left of a row header, centred on the row, and returns a solo ask:
/// `Some(path)` solos the row, `None` (on the lit row) goes back to the open difficulty.
pub(crate) fn s_button(ui: &egui::Ui, app: &Application, row: Rect, diff: &DiffSummary, is_open: bool) -> Option<Ask> {
    let p = crate::theme::palette();
    let rect = Rect::from_min_size(pos2(row.left() + 8.0, row.center().y - S_SIZE / 2.0), vec2(S_SIZE, S_SIZE));
    let ready = diff.status == RowStatus::Ready;
    let solo = app.overview_solo();
    let look = if !ready {
        Look::Off
    } else if solo.is_some_and(|s| s == diff.path) {
        Look::Lit
    } else if solo.is_none() && is_open {
        Look::Heard
    } else {
        Look::Plain
    };
    // `ui.interact`, never a focusable button: Up/Down/Enter stay with the screen (§ 8.1 C1).
    let response = ui.interact(rect, egui::Id::unique(("overview-solo", &diff.path)), if ready { Sense::CLICK } else { Sense::hover() });
    let label = s_label(&diff.version);
    response.widget_info(|| {
        let mut info = egui::WidgetInfo::labeled(egui::Role::Button, ready, label.clone());
        info.selected = Some(look == Look::Lit);
        info
    });
    let (fill, ink) = match look {
        Look::Lit => (AMBER, egui::Color32::BLACK),
        Look::Heard => (AMBER.gamma_multiply(0.25), p.text),
        Look::Plain if response.hovered() => (p.hover, p.text),
        Look::Plain => (p.canvas, p.text),
        Look::Off => (p.canvas, p.disabled),
    };
    let painter = ui.painter_at(rect);
    painter.rect(rect, 3.0, fill, egui::Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
    painter.text(rect.center(), egui::Align2::CENTER_CENTER, "S", crate::theme::semibold(10.0), ink);
    if !ready {
        response.on_hover_text(unplayable(diff));
        return None;
    }
    let clicked = response.on_hover_text(S_TOOLTIP).clicked();
    clicked.then(|| Ask::Solo((look != Look::Lit).then(|| diff.path.clone())))
}

/// Why a row can't be played (the `S` tooltip on a row that is not `Ready`).
pub(crate) fn unplayable(diff: &DiffSummary) -> String {
    let why = super::rows::status_note(&diff.status);
    if why.is_empty() { format!("{} can't be played", diff.version) } else { format!("{} can't be played: {why}", diff.version) }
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
    let galley = ui.painter().layout_no_wrap(text.to_owned(), egui::FontId::proportional(12.0), AMBER);
    let (rect, response) = ui.allocate_exact_size(galley.size() + vec2(8.0, 4.0), Sense::CLICK);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
    if response.hovered() {
        ui.painter().rect_filled(rect, 3.0, crate::theme::palette().hover);
    }
    ui.painter().galley(rect.min + vec2(4.0, 2.0), galley, AMBER);
    response.on_hover_text("Go back to the open difficulty").clicked().then_some(Ask::Solo(None))
}

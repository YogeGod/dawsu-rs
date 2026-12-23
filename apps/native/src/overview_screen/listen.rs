//! Listening on the Overview (P3-04 S5): the speaker beside each row's name plays only that
//! difficulty, and the amber "Listening to" label in the header names the difficulty heard
//! when it is not the open one; a click on the label goes back to the open difficulty. The
//! "Listening to" combo picks All or one difficulty, and the keys `S` and `A` do the same from the
//! keyboard. Listening only: nothing here places or edits a hit, and no click or key changes a file.

use super::Ask;
use super::sections_ui;
use dawsu_application::Application;
use dawsu_application::mapset_overview::{DiffSummary, RowStatus};
use eframe::egui::{self, Pos2, Rect, Sense, vec2};
use std::path::Path;

/// The speaker button's size.
const SIZE: f32 = 26.0;
/// The speaker's hover text.
pub(crate) const S_TOOLTIP: &str =
    "Listen to this difficulty only. Plays the saved file. A lane solo in the editor also silences its other lanes. Key: S on the selected row.";
/// The speaker's hover text on the open row, where it is off.
pub(crate) const OPEN_TOOLTIP: &str =
    "This difficulty is open: it plays with your unsaved edits when nothing is soloed. To go back to it, press A or click the Listening to label.";
/// Solos the selected row, or goes back to the open difficulty when that row is soloed.
pub(crate) const SOLO_KEY: egui::Key = egui::Key::S;
/// Goes back to the open difficulty ("All").
pub(crate) const ALL_KEY: egui::Key = egui::Key::A;
/// The combo's first entry: every lane of the open difficulty.
pub(crate) const ALL: &str = "All";

/// The speaker button's screen-reader name.
pub(crate) fn s_label(version: &str) -> String {
    format!("S: {version}")
}

/// How the speaker button draws.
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

/// Draws the speaker button around `centre` and returns a solo ask:
/// `Some(path)` solos the row, `None` (on the lit row) goes back to the open difficulty. It is off
/// on the open row, which is heard with its unsaved edits whenever nothing is soloed.
pub(crate) fn button(ui: &egui::Ui, app: &Application, centre: Pos2, diff: &DiffSummary, is_open: bool) -> Option<Ask> {
    let p = crate::theme::palette();
    let rect = Rect::from_center_size(centre, vec2(SIZE, SIZE));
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
    let (lit_fill, lit_edge, lit_ink) = crate::ribbon::active_face(&p);
    // The one you hear has a lit box (owner, 2026-12-23): blue for the open one, yellow for S.
    match look {
        Look::Heard => crate::chrome::squircle(ui.painter(), rect, crate::theme::CONTROL, lit_fill, lit_edge),
        Look::Lit => {
            let edge = egui::Stroke::new(1.0, p.warning);
            crate::chrome::squircle(ui.painter(), rect, crate::theme::CONTROL, p.canvas.lerp_to_gamma(p.warning, 0.2), edge);
        }
        _ => {}
    }
    let ink = match look {
        Look::Lit => p.warning,
        Look::Heard => lit_ink,
        Look::Plain if response.hovered() => p.text,
        Look::Plain => p.muted,
        Look::Off => p.disabled,
    };
    if look == Look::Plain && response.hovered() {
        crate::chrome::squircle_filled(ui.painter(), rect, crate::theme::CONTROL, p.hover);
    }
    crate::chrome::draw(ui, "Volume2", centre, 15.0, ink);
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
                tone: "warning",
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

/// The bar's "Listening to", right to left: the combo of All and each row, then the amber label
/// while another difficulty is heard (a click goes back), else a plain caption. Picking All or the
/// open row goes back to the open difficulty; picking another row solos it.
pub(crate) fn header(ui: &mut egui::Ui, app: &Application, rows: &[DiffSummary], anchor: Option<&Path>, anchor_name: &str) -> Option<Ask> {
    let p = crate::theme::palette();
    let solo = app.overview_solo();
    let all = format!("{ALL}: {anchor_name}");
    let current = solo.and_then(|s| rows.iter().find(|r| r.path == s)).map_or_else(|| all.clone(), |r| r.version.clone());
    let combo = crate::controls::combo("overview-listening").width(130.0).truncate().selected_text(current).show_ui(ui, |ui| {
        let mut pick = None;
        if ui.selectable_label(solo.is_none(), all.as_str()).on_hover_text("The open difficulty, with your unsaved edits (A)").clicked() {
            pick = Some(Ask::Solo(None));
        }
        for row in rows {
            let is_open = anchor == Some(row.path.as_path());
            let ready = row.status == RowStatus::Ready;
            let item = crate::controls::add_enabled(ui, ready, egui::Button::selectable(solo == Some(row.path.as_path()), row.version.as_str()));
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
    let back = match label_text(app) {
        Some(text) => label(ui, &text),
        None => {
            ui.label(egui::RichText::new("Listening to").size(12.0).color(p.muted));
            None
        }
    };
    combo.inner.flatten().or(back)
}

//! P3-05 S7: the volume curve controls in the Overview header (plan
//! `docs/plans/2026-12-04-p3-05-volume-automation.md` § 3.7 "Header", § 8.1 M4, § 8.2 m6).
//!
//! `Group` (a button; `G` stays Zoom out, OD4-A), the `Absolute | Relative` switch while Group is
//! on, and "Write volume curves…", which opens the change review. Group editing changes only the
//! curves; nothing reaches a `.osu` file before the reviewed Write. The application words every
//! refusal and "Nothing to write"; this module only draws and asks.

use dawsu_application::Application;
use dawsu_hitsounding::volume_group::GroupMode;
use eframe::egui;

/// Group turns on in this mode (the toggle command does the same): Relative never replaces
/// another row's curve.
pub(crate) const GROUP_START: GroupMode = GroupMode::Relative;

pub(crate) const GROUP_TIP: &str = "Group editing: an edit on one row also changes the other rows' curves.";
pub(crate) const ABSOLUTE_TIP: &str = "Absolute: an edit copies this row's whole curve to every row. Undo brings the old curves back.";
pub(crate) const RELATIVE_TIP: &str =
    "Relative: other rows change by the same dB at the edited time. Rows without points there, or outside their curve, stay as they are.";
pub(crate) const WRITE: &str = "Write volume curves…";
pub(crate) const WRITE_TIP: &str = "Writes the curves into the difficulties after a review, with backups. A Write is one-way: clearing a curve does not restore earlier volumes; restore from the backup or use Revert.";

/// What the header asks of the application.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Ask {
    Group(Option<GroupMode>),
    Write,
}

/// Runs one header ask.
pub(crate) fn apply(app: &mut Application, ask: Ask) {
    match ask {
        Ask::Group(group) => app.set_group_editing(group),
        Ask::Write => app.write_volume_curves(),
    }
}

/// The Write button is enabled when any curve has a point and nothing is busy.
pub(crate) fn can_write(app: &Application) -> bool {
    !app.is_busy() && app.volume_curves().curves().values().any(|c| !c.is_empty())
}

/// Draws the controls right to left (Write, then the switch, then Group). Group and the switch
/// show while any `Vol` lane is open; the Write button always shows.
pub(crate) fn show(ui: &mut egui::Ui, app: &Application, lanes_open: bool) -> Option<Ask> {
    let mut ask = None;
    let write = unfocused(ui.add_enabled(can_write(app), egui::Button::new(WRITE)));
    if write.on_hover_text(WRITE_TIP).on_disabled_hover_text(WRITE_TIP).clicked() {
        ask = Some(Ask::Write);
    }
    if !lanes_open {
        return ask;
    }
    let group = app.volume_curves().group();
    if let Some(mode) = group {
        for (text, tip, value) in [("Relative", RELATIVE_TIP, GroupMode::Relative), ("Absolute", ABSOLUTE_TIP, GroupMode::Absolute)] {
            if unfocused(ui.add(egui::Button::selectable(mode == value, text))).on_hover_text(tip).clicked() && mode != value {
                ask = Some(Ask::Group(Some(value)));
            }
        }
    }
    if unfocused(ui.add(egui::Button::selectable(group.is_some(), "Group"))).on_hover_text(GROUP_TIP).clicked() {
        ask = Some(Ask::Group(group.xor(Some(GROUP_START))));
    }
    ask
}

/// A focused button would take Space and Enter from the screen's own keys (§ 8.1 C1 of P3-02b).
fn unfocused(response: egui::Response) -> egui::Response {
    if response.has_focus() {
        response.surrender_focus();
    }
    response
}

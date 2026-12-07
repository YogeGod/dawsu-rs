//! P3-05 S7: the volume curve controls in the Overview header (plan
//! `docs/plans/2026-12-04-p3-05-volume-automation.md` § 3.7 "Header", § 8.1 M4, § 8.2 m6).
//!
//! `Group` (a button; `G` stays Zoom out, OD4-A), the `Absolute | Relative` switch while Group is
//! on, and "Write volume curves…", which opens the change review. Group editing changes only the
//! curves; nothing reaches a `.osu` file before the reviewed Write. The application words every
//! refusal and "Nothing to write"; this module only draws and asks.

use dawsu_application::Application;
use dawsu_application::mapset_overview::volume_curves::CurveLoad;
use dawsu_hitsounding::volume_group::GroupMode;
use eframe::egui;

/// Group turns on in this mode, the same one the toggle command uses (one place to change it).
pub(crate) const GROUP_START: GroupMode = dawsu_application::Application::GROUP_EDITING_START;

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

pub(crate) const BUSY_FIRST: &str = "Wait until the current task finishes.";
pub(crate) const LOADING_FIRST: &str = "Wait until the volume curves finish loading.";
pub(crate) const POINT_FIRST: &str = "Add a volume point first.";

/// Why the Write button is disabled, or `None` when it is enabled (any curve has a point and
/// nothing is busy).
pub(crate) fn write_blocked(app: &Application) -> Option<&'static str> {
    let curves = app.volume_curves();
    if app.is_busy() {
        Some(BUSY_FIRST)
    } else if curves.load_state() == CurveLoad::Loading || app.document().is_some_and(|d| d.path.parent() != Some(curves.folder())) {
        // The same check as the write itself: curves of another folder count as still loading.
        Some(LOADING_FIRST)
    } else if curves.curves().values().all(|c| c.is_empty()) {
        Some(POINT_FIRST)
    } else {
        None
    }
}

/// Draws the controls right to left: Write, Group, then the switch on the far side. Group and
/// the switch show while any `Vol` lane is open; the Write button always shows. The switch keeps
/// its space while Group is off, so Group never moves away from the pointer when it is clicked.
pub(crate) fn show(ui: &mut egui::Ui, app: &Application, lanes_open: bool) -> Option<Ask> {
    let mut ask = None;
    let blocked = write_blocked(app);
    let write = unfocused(ui.add_enabled(blocked.is_none(), egui::Button::new(WRITE)));
    let disabled_tip = format!("{}\n{WRITE_TIP}", blocked.unwrap_or_default());
    if write.on_hover_text(WRITE_TIP).on_disabled_hover_text(disabled_tip).clicked() {
        ask = Some(Ask::Write);
    }
    if !lanes_open {
        return ask;
    }
    let group = app.volume_curves().group();
    if unfocused(ui.add(egui::Button::selectable(group.is_some(), "Group"))).on_hover_text(GROUP_TIP).clicked() {
        ask = Some(Ask::Group(group.xor(Some(GROUP_START))));
    }
    for (text, tip, value) in [("Relative", RELATIVE_TIP, GroupMode::Relative), ("Absolute", ABSOLUTE_TIP, GroupMode::Absolute)] {
        let button = egui::Button::selectable(group == Some(value), text);
        if unfocused(ui.add_visible(group.is_some(), button)).on_hover_text(tip).clicked() && group.is_some_and(|m| m != value) {
            ask = Some(Ask::Group(Some(value)));
        }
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

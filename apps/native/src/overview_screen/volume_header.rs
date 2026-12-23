//! P3-05 S7: the volume curve controls (plan `docs/plans/2026-12-04-p3-05-volume-automation.md`
//! § 3.7 "Header", § 8.1 M4, § 8.2 m6): Group in the volume lane, Write over the picture.
//!
//! `Group` (a button; `G` stays Zoom out, OD4-A), the `Absolute | Relative` switch while Group is
//! on, and "Write volume curves…", which opens the change review. Group editing changes only the
//! curves; nothing reaches a `.osu` file before the reviewed Write. The application words every
//! refusal and "Nothing to write"; this module only draws and asks.

use super::button::{Button, Style};
use dawsu_application::Application;
use dawsu_application::mapset_overview::volume_curves::CurveLoad;
use dawsu_hitsounding::volume_group::GroupMode;
use eframe::egui::{self, Pos2, pos2};

/// Group turns on in this mode, the same one the toggle command uses (one place to change it).
pub(crate) const GROUP_START: GroupMode = dawsu_application::Application::GROUP_EDITING_START;

pub(crate) const GROUP_TIP: &str = "Group editing: an edit on one row also changes the other rows' curves.";
pub(crate) const ABSOLUTE_TIP: &str = "Absolute: an edit copies this row's whole curve to every row. Undo brings the old curves back.";
pub(crate) const RELATIVE_TIP: &str =
    "Relative: other rows change by the same dB at the edited time. Rows without points there, or outside their curve, stay as they are.";
pub(crate) const WRITE: &str = "Write volume curves…";
pub(crate) const WRITE_TIP: &str = "Writes the curves into the difficulties after a review, with backups. A Write is one-way: clearing a curve does not restore earlier volumes; restore from the backup or use Revert.";

/// What the controls ask of the application.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Ask {
    Group(Option<GroupMode>),
    Write,
}

/// Runs one ask.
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

/// The Group switch in the volume lane's names column, and its two modes beside it while it is on
/// (so Group never moves away from the pointer when it is clicked).
pub(super) fn group_controls(ui: &egui::Ui, at: Pos2, app: &Application) -> Option<Ask> {
    let p = crate::theme::palette();
    let group = app.volume_curves().group();
    let mut ask = None;
    let mut x = at.x;
    let mut button = |text: &'static str, tip: &str, on: bool| {
        let style = if on { Style::On } else { Style::Plain };
        let button = Button { style, height: 22.0, ..Button::new(text) };
        let response = button.show(ui, egui::Id::unique(("overview-vol-group", text)), pos2(x, at.y), &p);
        x = response.rect.right() + 6.0;
        response.on_hover_text(tip).clicked()
    };
    if button("Group", GROUP_TIP, group.is_some()) {
        ask = Some(Ask::Group(group.xor(Some(GROUP_START))));
    }
    if group.is_some() {
        for (text, tip, value) in [("Relative", RELATIVE_TIP, GroupMode::Relative), ("Absolute", ABSOLUTE_TIP, GroupMode::Absolute)] {
            if button(text, tip, group == Some(value)) && group != Some(value) {
                ask = Some(Ask::Group(Some(value)));
            }
        }
    }
    ask
}

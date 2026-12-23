//! Double-clicks on rows that move. The first click unfolds a row and folds another, so the second
//! one can land on a button or on another row. It belongs to the row the first one was on.

use eframe::egui::{Event, PointerButton, Pos2, Ui};
use std::path::PathBuf;

/// The last click that moved the rows.
#[derive(Clone, Debug)]
pub(crate) struct FirstClick {
    /// The row it was on.
    pub(crate) path: PathBuf,
    pub(crate) at: Pos2,
    /// The time in the song it was on: the lanes can be narrower at the second one.
    pub(crate) ms: Option<f64>,
    time: f64,
}

impl FirstClick {
    /// An empty `path` belongs to no row: its double-click does nothing more.
    pub(crate) fn new(ui: &Ui, path: PathBuf, at: Pos2, ms: Option<f64>) -> Self {
        Self { path, at, ms, time: ui.input(|i| i.time) }
    }

    /// Takes the first click in the frame its double-click ends. Nothing else may use that click.
    pub(crate) fn second(ui: &Ui, first: &mut Option<Self>) -> Option<Self> {
        let (delay, reach) = ui.ctx().options(|o| (o.input_options.max_double_click_delay, o.input_options.max_click_dist));
        let (double, time, at) = ui.input(|i| (i.pointer.button_double_clicked(PointerButton::Primary), i.time, i.pointer.interact_pos()));
        let first = first.take_if(|first| double || time - first.time > delay)?;
        (double && time - first.time <= delay && at.is_some_and(|at| at.distance(first.at) < reach)).then_some(first)
    }
}

/// Both clicks of a double-click ended in this frame, so nothing moved in between.
pub(crate) fn both_now(ui: &Ui) -> bool {
    let release = |event: &&Event| matches!(event, Event::PointerButton { button: PointerButton::Primary, pressed: false, .. });
    ui.input(|i| i.events.iter().filter(release).count() >= 2)
}

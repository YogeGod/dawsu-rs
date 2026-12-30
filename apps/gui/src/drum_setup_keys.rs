//! Drum Map Setup's keyboard and its Undo, Redo, Delete and "Fix double sounds".

use super::SetupState;
use super::drum_setup_slots::{lane_slot_stem, stem_slot, update_row_selection};
use crate::drums::{act, report};
use dawsu_application::{
    Application,
    drum_view::{DrumMapAction, DrumSetupRow, DrumView, DrumViewSnapshot},
};
use eframe::egui::{self, Key, Modifiers};

/// The window's keys. An open list, a text field and a row being dragged keep theirs.
pub(crate) fn handle(ctx: &egui::Context, app: &mut Application, drums: &mut DrumView, view: &DrumViewSnapshot, setup: &mut SetupState) {
    if egui::Popup::is_any_open(ctx) || ctx.text_edit_focused() || setup.rename_row.is_some() || setup.drag_from.is_some() {
        return;
    }
    let pressed = |mods: Modifiers, key: Key| ctx.input_mut(|i| i.consume_key(mods, key));
    // Shift first: a plain Ctrl+Z also matches Ctrl+Shift+Z.
    if pressed(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) || pressed(Modifiers::COMMAND, Key::Y) {
        step(app, drums, setup, true);
    } else if pressed(Modifiers::COMMAND, Key::Z) {
        step(app, drums, setup, false);
    } else if pressed(Modifiers::NONE, Key::Delete) {
        delete_rows(app, drums, setup, setup.selected_rows.iter().copied().collect(), view.rows.len());
    }
    // A control reached with Tab uses the arrows and Enter itself.
    if ctx.memory(|m| m.focused().is_some()) || view.rows.is_empty() {
        return;
    }
    for (key, down) in [(Key::ArrowDown, true), (Key::ArrowUp, false)] {
        let shift = pressed(Modifiers::SHIFT, key);
        if shift || pressed(Modifiers::NONE, key) {
            let last = view.rows.len() - 1;
            let row = match setup.cursor.or(setup.selection_anchor) {
                Some(at) if down => (at + 1).min(last),
                Some(at) => at.saturating_sub(1),
                None if down => 0,
                None => last,
            };
            update_row_selection(&mut setup.selected_rows, &mut setup.selection_anchor, row, view.rows.len(), false, shift);
            // A Shift range with nothing selected before it starts here.
            setup.selection_anchor.get_or_insert(row);
            setup.cursor = Some(row);
            setup.scroll_to = Some(row);
            drums.audition_row(app, row);
        }
    }
    if let Some(row) = setup.cursor.filter(|c| setup.selected_rows.contains(c))
        && pressed(Modifiers::NONE, Key::Enter)
    {
        setup.open_lane_picker = Some(row);
        setup.scroll_to = Some(row);
    }
}

fn step(app: &mut Application, drums: &mut DrumView, setup: &mut SetupState, redo: bool) {
    let Some(map) = app.document().map(|d| d.path.clone()) else { return };
    let result = drums.step_window_edits(app, &map, redo);
    if matches!(result, Ok(Some(true))) {
        // The rows moved, so the numbers of the selected ones no longer fit.
        setup.selected_rows.clear();
        setup.selection_anchor = None;
    }
    report(app, result.map(|_| ()));
}

/// Removes `rows` from the drum map and selects the row that takes their place.
pub(crate) fn delete_rows(app: &mut Application, drums: &mut DrumView, setup: &mut SetupState, rows: Vec<usize>, row_count: usize) {
    let Some(&first) = rows.first() else { return };
    let next = first.min(row_count.saturating_sub(rows.len() + 1));
    let before = drums.revision();
    act(app, drums, DrumMapAction::RemoveRows { row_indexes: rows });
    if drums.revision() != before {
        setup.selected_rows = [next].into();
        setup.selection_anchor = Some(next);
        setup.cursor = Some(next);
    }
}

/// How many rows are on an osu! hitsound that a row above them plays.
fn double_count(rows: &[DrumSetupRow]) -> usize {
    let mut seen = std::collections::HashSet::new();
    let stems = rows.iter().filter(|r| r.assigned).filter_map(|r| lane_slot_stem(r.lane_key.as_deref()?));
    stems.filter(|stem| stem_slot(stem).is_some()).filter(|stem| !seen.insert(stem.clone())).count()
}

/// Undo, Redo and "Fix double sounds" under the table.
pub(crate) fn edit_buttons(ui: &mut egui::Ui, app: &mut Application, drums: &mut DrumView, view: &DrumViewSnapshot, setup: &mut SetupState) {
    let (can_undo, can_redo) = drums.window_steps();
    let undo = crate::controls::add_enabled(ui, can_undo, egui::Button::new("Undo")).on_hover_text("Take back the last change to the drum rows (Ctrl+Z)");
    let redo = crate::controls::add_enabled(ui, can_redo, egui::Button::new("Redo")).on_hover_text("Make it again (Ctrl+Y or Ctrl+Shift+Z)");
    if undo.clicked() || redo.clicked() {
        step(app, drums, setup, redo.clicked());
    }
    let doubles = double_count(&view.rows);
    let fix = crate::controls::add_enabled(ui, doubles > 0, egui::Button::new("Fix double sounds"))
        .on_hover_text("Rows that share an osu! hitsound with a row above them go to the next free index of that sound")
        .on_disabled_hover_text("No two rows share an osu! hitsound");
    if fix.clicked()
        && let Some(map) = app.document().map(|d| d.path.clone())
    {
        match drums.fix_double_sounds(app, &map) {
            Ok((_, 0)) => {}
            Ok((_, left)) => crate::toasts::show(crate::toasts::Input {
                tone: "warning",
                title: "Some rows still share a sound".into(),
                body: format!("Rows with no free index up to 99: {left}. Pick another sound for them."),
                ..Default::default()
            }),
            Err(error) => app.set_error(Some(error)),
        }
    }
}

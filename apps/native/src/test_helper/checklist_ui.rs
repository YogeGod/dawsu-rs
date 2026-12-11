//! The "What to test" tab (plan 3.6, S5): the list `dawsu-helper checklist build` wrote when
//! this test build was made, with the owner's marks. Each step has a ✓ box (it works) and a ✗ box
//! (it is broken); a ✗ opens a small box under the step for what is broken. Plain test steps show
//! grouped by area in the order of the steps file; developer notes (CHANGELOG, commits, run logs,
//! developer-only steps) stay hidden behind a small "Show developer notes (N)" toggle. The worker
//! reads the files and saves marks; this only draws and reports a changed mark or note.

use crate::theme;
use dawsu_test_helper::checklist::{Checklist, Item, Mark, Source, Ticks};
use eframe::egui::{self, Color32, RichText, pos2};

pub(crate) const CHAT_TAB: &str = "Chat";
pub(crate) const CHECKLIST_TAB: &str = "What to test";
pub(crate) const NO_LIST: &str = "No list yet. Make a test build with tools/make-test-build.ps1.";
pub(crate) const EARLIER: &str = "from an earlier build";
/// A step that failed in an earlier build, before its note.
pub(crate) const FAILED_EARLIER: &str = "failed in an earlier build";
/// Shown when the list has no plain steps (only developer notes, or nothing).
pub(crate) const NO_STEPS: &str = "No test steps for this build.";
pub(crate) const SHOW_NOTES: &str = "Show developer notes";
pub(crate) const HIDE_NOTES: &str = "Hide developer notes";
/// The hint and screen-reader label of the "what is broken" box.
pub(crate) const BROKEN_HINT: &str = "What is broken?";
/// The screen-reader label of the box's Save button (the app has other Save buttons).
pub(crate) const SAVE_NOTE_LABEL: &str = "Save what is broken";
/// Screen-reader label of a step's ✓ box, before the step text.
pub(crate) const PASSED_PREFIX: &str = "Passed: ";
/// Screen-reader label of a step's ✗ box, before the step text.
pub(crate) const FAILED_PREFIX: &str = "Failed: ";

/// Which page the panel shows above the message box.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Tab {
    #[default]
    Chat,
    Checklist,
    /// "UI ideas" (S6, `ideas_ui.rs`).
    Ideas,
}

/// The open "what is broken" box: the item's key and the text so far.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Draft {
    build: String,
    hash: String,
    pub(crate) text: String,
    /// Give the box the keyboard on its first frame.
    focus: bool,
}

impl Draft {
    fn open(item: &Item, text: &str) -> Draft {
        Draft { build: item.build.clone(), hash: item.hash.clone(), text: text.to_owned(), focus: true }
    }

    fn is_for(&self, item: &Item) -> bool {
        self.build == item.build && self.hash == item.hash
    }
}

/// The list and ticks as the worker last read them.
#[derive(Default)]
pub(crate) struct ChecklistView {
    pub(crate) list: Option<Checklist>,
    /// Why `checklist.json` could not be read.
    pub(crate) error: Option<String>,
    pub(crate) ticks: Ticks,
    /// The owner opened the developer notes (off at start, kept across reloads).
    pub(crate) show_notes: bool,
    /// The one open "what is broken" box (kept across reloads).
    pub(crate) draft: Option<Draft>,
}

impl ChecklistView {
    pub(crate) fn set(&mut self, list: Result<Option<Checklist>, String>, ticks: Ticks) {
        (self.list, self.error) = match list {
            Ok(list) => (list, None),
            Err(e) => (None, Some(e)),
        };
        self.ticks = ticks;
    }
}

/// A mark or note the owner changed; the worker saves it with [`Ticks::set_mark`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Change {
    pub(crate) item: Item,
    pub(crate) mark: Option<Mark>,
    pub(crate) note: String,
    /// The key of the list the mark is set in.
    pub(crate) now: String,
    /// The mark itself changed (false: only the note of a fail).
    pub(crate) new_mark: bool,
}

/// The tab row. Always one line, so nothing under it moves.
pub(crate) fn tabs(ui: &mut egui::Ui, tab: &mut Tab) {
    ui.horizontal(|ui| {
        for (this, label) in [(Tab::Chat, CHAT_TAB), (Tab::Checklist, CHECKLIST_TAB), (Tab::Ideas, super::ideas_ui::IDEAS_TAB)] {
            if ui.selectable_label(*tab == this, label).clicked() {
                *tab = this;
            }
        }
        super::floral::sprig(ui);
    });
}

/// The line over the list. No "0 failed" when nothing failed.
pub(crate) fn header(build: &str, passed: usize, failed: usize, steps: usize) -> String {
    if failed == 0 { format!("Build {build}: {passed} of {steps} passed") } else { format!("Build {build}: {passed} passed, {failed} failed, of {steps}") }
}

/// The mark under a carried item: its earlier fail and note, else "from an earlier build".
fn earlier_note(list: &Checklist, ticks: &Ticks, item: &Item) -> Option<String> {
    match ticks.failed_earlier(item, &list.build) {
        Some("") => Some(FAILED_EARLIER.to_owned()),
        Some(note) => Some(format!("{FAILED_EARLIER}: {note}")),
        None => list.is_earlier(item).then(|| EARLIER.to_owned()),
    }
}

/// A ✓ or ✗ box of a fixed size, painted (no font glyph needed). `label` is for screen readers.
fn mark_box(ui: &mut egui::Ui, on: bool, cross: bool, label: String, palette: &theme::Palette) -> egui::Response {
    let size = ui.spacing().icon_width;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| egui::WidgetInfo::selected(egui::accesskit::Role::CheckBox, enabled, on, &label));
    if ui.is_rect_visible(rect) {
        let visuals = ui.style().interact(&response);
        let frame = rect.expand(visuals.expansion);
        let stroke = if on && cross { egui::Stroke::new(visuals.bg_stroke.width.max(1.0), palette.error) } else { visuals.bg_stroke };
        // A small radius: the theme's 6 px would make a 14 px box look like a radio button.
        ui.painter().rect(frame, egui::CornerRadius::same(3), visuals.bg_fill, stroke, egui::StrokeKind::Inside);
        if on {
            let inner = rect.shrink(size * 0.25);
            let color: Color32 = if cross { palette.error } else { visuals.fg_stroke.color };
            let pen = egui::Stroke::new(2.0, color);
            let painter = ui.painter();
            if cross {
                painter.line_segment([inner.left_top(), inner.right_bottom()], pen);
                painter.line_segment([inner.right_top(), inner.left_bottom()], pen);
            } else {
                painter.add(egui::Shape::line(vec![pos2(inner.left(), inner.center().y), pos2(inner.center().x, inner.bottom()), inner.right_top()], pen));
            }
        }
    }
    response
}

/// Takes a plain Enter (no Shift or other modifier) out of this frame's input. Shift+Enter stays
/// and makes a new line in the box.
fn take_plain_enter(ui: &egui::Ui) -> bool {
    ui.input_mut(|i| {
        let before = i.events.len();
        i.events.retain(|e| !matches!(e, egui::Event::Key { key: egui::Key::Enter, pressed: true, modifiers, .. } if modifiers.is_none()));
        i.events.len() != before
    })
}

/// One item: its ✓ and ✗ boxes and text (detail on hover); under it `note` in small text, the
/// saved "what is broken" note, or the open box. Returns what the owner changed.
fn row(
    ui: &mut egui::Ui,
    item: &Item,
    list: &Checklist,
    ticks: &Ticks,
    draft: &mut Option<Draft>,
    note: Option<String>,
    palette: &theme::Palette,
) -> Option<Change> {
    let mark = ticks.mark(item, &list.build);
    let failed = mark == Some(Mark::Failed);
    let mut clicked = None;
    ui.horizontal_top(|ui| {
        let mut pass = mark_box(ui, mark == Some(Mark::Passed), false, format!("{PASSED_PREFIX}{}", item.text), palette);
        let mut fail = mark_box(ui, failed, true, format!("{FAILED_PREFIX}{}", item.text), palette);
        // Only the colour changes on a fail, so the row keeps its size.
        let text = if failed { RichText::new(&item.text).color(palette.error) } else { RichText::new(&item.text) };
        let mut label = ui.add(egui::Label::new(text).wrap().sense(egui::Sense::click()));
        if !item.detail.is_empty() {
            label = label.on_hover_text(&item.detail);
            pass = pass.on_hover_text(&item.detail);
            fail = fail.on_hover_text(&item.detail);
        }
        if pass.clicked() || label.clicked() {
            clicked = Some(if mark == Some(Mark::Passed) { None } else { Some(Mark::Passed) });
        }
        if fail.clicked() {
            clicked = Some(if failed { None } else { Some(Mark::Failed) });
        }
    });
    let saved = ticks.get(item).filter(|_| failed).map(|t| t.note.as_str()).unwrap_or("");
    let open = failed && draft.as_ref().is_some_and(|d| d.is_for(item));
    let mut change = None;
    if note.is_some() || open || !saved.is_empty() {
        ui.indent(("dawsu-test-helper-check", &item.build, &item.hash), |ui| {
            if let Some(note) = note {
                let color = if note.contains(FAILED_EARLIER) { palette.error } else { palette.muted };
                ui.add(egui::Label::new(RichText::new(note).small().color(color)).wrap());
            }
            if open && let Some(d) = draft.as_mut() {
                let id = egui::Id::unique(("dawsu-test-helper-broken", &item.build, &item.hash));
                let enter = ui.memory(|m| m.has_focus(id)) && take_plain_enter(ui);
                let edit = ui.add(egui::TextEdit::multiline(&mut d.text).id(id).desired_rows(2).desired_width(f32::INFINITY).hint_text(BROKEN_HINT));
                ui.ctx().accesskit_node_builder(edit.id, |b| b.set_label(BROKEN_HINT));
                if std::mem::take(&mut d.focus) {
                    edit.request_focus();
                }
                let save = ui.button("Save");
                ui.ctx().accesskit_node_builder(save.id, |b| b.set_label(SAVE_NOTE_LABEL));
                if enter || save.clicked() {
                    let note = d.text.trim().to_owned();
                    *draft = None;
                    change = Some(Change { item: item.clone(), mark: Some(Mark::Failed), note, now: list.build.clone(), new_mark: false });
                }
            } else if !saved.is_empty() {
                // Click the note to change it.
                let response = ui.add(egui::Label::new(RichText::new(saved).small().color(palette.error)).wrap().sense(egui::Sense::click()));
                if response.on_hover_text("Click to change").clicked() {
                    *draft = Some(Draft::open(item, saved));
                }
            }
        });
    }
    if let Some(new) = clicked {
        // Failing again a step that failed in an earlier build keeps its note to edit.
        let mut note = String::new();
        if new == Some(Mark::Failed) {
            note = ticks.failed_earlier(item, &list.build).unwrap_or("").to_owned();
            // One box at a time: a new ✗ moves it here.
            *draft = Some(Draft::open(item, &note));
        } else if draft.as_ref().is_some_and(|d| d.is_for(item)) {
            *draft = None;
        }
        change = Some(Change { item: item.clone(), mark: new, note, now: list.build.clone(), new_mark: true });
    }
    change
}

/// [`row`], or only its space when the whole row lies outside the visible part of the list
/// (build-3 finding 97). A row's widgets give AccessKit nodes with unclipped bounds, so a
/// row scrolled out of view kept a box over the "More" button and a screen-reader click
/// there toggled the step. The height comes from the row's last drawn frame; a row never
/// drawn yet, or with its "what is broken" box open, is always drawn.
fn visible_row(
    ui: &mut egui::Ui,
    item: &Item,
    list: &Checklist,
    ticks: &Ticks,
    draft: &mut Option<Draft>,
    note: Option<String>,
    palette: &theme::Palette,
) -> Option<Change> {
    let id = egui::Id::unique(("dawsu-test-helper-row", &item.build, &item.hash));
    let top = ui.next_widget_position().y;
    let open = draft.as_ref().is_some_and(|d| d.is_for(item));
    if let Some(height) = ui.data(|d| d.get_temp::<f32>(id))
        && !open
        && !ui.clip_rect().y_range().intersects(egui::Rangef::new(top, top + height))
    {
        ui.allocate_space(egui::vec2(ui.available_width(), height));
        return None;
    }
    let drawn = ui.scope(|ui| row(ui, item, list, ticks, draft, note, palette));
    ui.data_mut(|d| d.insert_temp(id, drawn.response.rect.height()));
    drawn.inner
}

/// Draws the list inside the panel's fixed-height scroll area. Returns a mark or note the owner changed.
pub(crate) fn show(ui: &mut egui::Ui, view: &mut ChecklistView, palette: &theme::Palette) -> Option<Change> {
    let ChecklistView { list, error, ticks, show_notes, draft } = view;
    let Some(list) = list.as_ref() else {
        let (text, color) = match error {
            Some(e) => (e.as_str(), palette.warning),
            None => (NO_LIST, palette.muted),
        };
        ui.add(egui::Label::new(RichText::new(text).color(color)).wrap());
        return None;
    };
    let groups = list.plain_groups();
    let notes = list.developer_notes();
    let steps = groups.iter().map(|(_, items)| items.len()).sum::<usize>();
    let count = |mark| groups.iter().flat_map(|(_, items)| items).filter(|i| ticks.mark(i, &list.build) == Some(mark)).count();
    ui.label(RichText::new(header(&list.build, count(Mark::Passed), count(Mark::Failed), steps)).small().color(palette.muted));
    if steps == 0 {
        ui.label(RichText::new(NO_STEPS).color(palette.muted));
    }
    let mut changed = None;
    for (area, items) in &groups {
        ui.add_space(4.0);
        if !area.is_empty() {
            ui.label(RichText::new(*area).strong());
        }
        for item in items {
            // A plain step shows no label, only the "from an earlier build" mark.
            let note = earlier_note(list, ticks, item);
            changed = visible_row(ui, item, list, ticks, draft, note, palette).or(changed);
        }
    }
    if !notes.is_empty() || !list.unmatched.is_empty() {
        ui.add_space(8.0);
        let label = format!("{} ({})", if *show_notes { HIDE_NOTES } else { SHOW_NOTES }, notes.len());
        ui.toggle_value(show_notes, RichText::new(label).small().color(palette.muted));
    }
    if *show_notes {
        if !list.unmatched.is_empty() {
            let n = list.unmatched.len();
            let text = format!("{n} run-log heading{} named \"manual\" but gave no steps", if n == 1 { "" } else { "s" });
            ui.label(RichText::new(text).small().color(palette.warning)).on_hover_text(list.unmatched.join("\n"));
        }
        for source in Source::ALL {
            let mut items = notes.iter().filter(|i| i.source == source).peekable();
            if items.peek().is_none() {
                continue;
            }
            ui.add_space(4.0);
            ui.label(RichText::new(source.title()).small().strong());
            for item in items {
                let note = match earlier_note(list, ticks, item) {
                    Some(earlier) => format!("{} · {earlier}", item.label),
                    None => item.label.clone(),
                };
                changed = visible_row(ui, item, list, ticks, draft, Some(note), palette).or(changed);
            }
        }
    }
    // The panel shows the mark at once; the worker saves it.
    if let Some(c) = &changed {
        ticks.set_mark(&c.item, c.mark, &c.note, &c.now);
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checklist_header_names_fails_only_when_there_are_some() {
        assert_eq!(header("b2", 0, 0, 2), "Build b2: 0 of 2 passed");
        assert_eq!(header("b2", 1, 0, 2), "Build b2: 1 of 2 passed");
        assert_eq!(header("b2", 1, 1, 3), "Build b2: 1 passed, 1 failed, of 3");
        assert_eq!(header("b2", 0, 2, 2), "Build b2: 0 passed, 2 failed, of 2");
    }
}

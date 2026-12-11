//! The "What to test" tab (plan 3.6, S5): the list `dawsu-helper checklist build` wrote when
//! this test build was made, with the owner's ticks. Plain test steps show grouped by area in
//! the order of the steps file; developer notes (CHANGELOG, commits, run logs, developer-only
//! steps) stay hidden behind a small "Show developer notes (N)" toggle. The worker reads the
//! files and saves ticks; this only draws and reports a changed tick.

use crate::theme;
use dawsu_test_helper::checklist::{Checklist, Item, Source, Ticks};
use eframe::egui::{self, RichText};

pub(crate) const CHAT_TAB: &str = "Chat";
pub(crate) const CHECKLIST_TAB: &str = "What to test";
pub(crate) const NO_LIST: &str = "No list yet. Make a test build with tools/make-test-build.ps1.";
pub(crate) const EARLIER: &str = "from an earlier build";
/// Shown when the list has no plain steps (only developer notes, or nothing).
pub(crate) const NO_STEPS: &str = "No test steps for this build.";
pub(crate) const SHOW_NOTES: &str = "Show developer notes";
pub(crate) const HIDE_NOTES: &str = "Hide developer notes";

/// Which page the panel shows above the message box.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Tab {
    #[default]
    Chat,
    Checklist,
    /// "UI ideas" (S6, `ideas_ui.rs`).
    Ideas,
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

/// The tab row. Always one line, so nothing under it moves.
pub(crate) fn tabs(ui: &mut egui::Ui, tab: &mut Tab) {
    ui.horizontal(|ui| {
        for (this, label) in [(Tab::Chat, CHAT_TAB), (Tab::Checklist, CHECKLIST_TAB), (Tab::Ideas, super::ideas_ui::IDEAS_TAB)] {
            if ui.selectable_label(*tab == this, label).clicked() {
                *tab = this;
            }
        }
    });
}

/// One item: its checkbox (detail on hover) and, under it, `note` in small muted text.
/// Returns the item and its new tick when the owner changed it.
fn row(ui: &mut egui::Ui, item: &Item, ticked: bool, note: Option<String>, palette: &theme::Palette) -> Option<(Item, bool)> {
    let mut on = ticked;
    let mut response = ui.checkbox(&mut on, &item.text);
    if !item.detail.is_empty() {
        response = response.on_hover_text(&item.detail);
    }
    if let Some(note) = note {
        ui.indent(("dawsu-test-helper-check", &item.build, &item.hash), |ui| ui.label(RichText::new(note).small().color(palette.muted)));
    }
    response.changed().then(|| (item.clone(), on))
}

/// Draws the list inside the panel's fixed-height scroll area. Returns a tick the owner changed.
pub(crate) fn show(ui: &mut egui::Ui, view: &mut ChecklistView, palette: &theme::Palette) -> Option<(Item, bool)> {
    let Some(list) = view.list.as_ref() else {
        let (text, color) = match &view.error {
            Some(e) => (e.as_str(), palette.warning),
            None => (NO_LIST, palette.muted),
        };
        ui.add(egui::Label::new(RichText::new(text).color(color)).wrap());
        return None;
    };
    let groups = list.plain_groups();
    let notes = list.developer_notes();
    let steps = groups.iter().map(|(_, items)| items.len()).sum::<usize>();
    let ticked = groups.iter().flat_map(|(_, items)| items).filter(|i| view.ticks.is_ticked(i)).count();
    ui.label(RichText::new(format!("Build {}: {ticked} of {steps} ticked", list.build)).small().color(palette.muted));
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
            let note = list.is_earlier(item).then(|| EARLIER.to_owned());
            changed = row(ui, item, view.ticks.is_ticked(item), note, palette).or(changed);
        }
    }
    if !notes.is_empty() || !list.unmatched.is_empty() {
        ui.add_space(8.0);
        let label = format!("{} ({})", if view.show_notes { HIDE_NOTES } else { SHOW_NOTES }, notes.len());
        ui.toggle_value(&mut view.show_notes, RichText::new(label).small().color(palette.muted));
    }
    if view.show_notes {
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
                let mut note = item.label.clone();
                if list.is_earlier(item) {
                    note.push_str(" · ");
                    note.push_str(EARLIER);
                }
                changed = row(ui, item, view.ticks.is_ticked(item), Some(note), palette).or(changed);
            }
        }
    }
    // The panel shows the tick at once; the worker saves it.
    if let Some((item, on)) = &changed {
        view.ticks.set(item, *on);
    }
    changed
}

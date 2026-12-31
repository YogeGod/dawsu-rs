//! The "Default sound copies" section of the Export window and the Copy hitsounds review (R-EXPORT-DEFAULT-COPIES): each file that
//! holds only osu!'s default sounds, with Write the copy or Leave it out. Leave it out is
//! the default; the rule for what players then hear is in `dawsu_application::default_copies`.

use dawsu_application::DefaultCopy;
use eframe::egui::{self, RichText};
use std::collections::BTreeSet;

/// What the section asks for: a choice for one file (`Some(name)`) or for all (`None`), and a
/// time to seek to.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Asked {
    pub(crate) choice: Option<(Option<String>, bool)>,
    pub(crate) seek: Option<f64>,
}

pub(super) const TITLE: &str = "Default sound copies";
pub(crate) const WRITE: &str = "Write the copy";
pub(super) const LEAVE: &str = "Leave it out";
pub(super) const WRITE_ALL: &str = "Write all copies";
pub(super) const LEAVE_ALL: &str = "Leave all out";

/// An osu! editor timestamp, `mm:ss:mmm`.
pub(super) fn osu_time(ms: f64) -> String {
    let ms = ms.max(0.0).round() as u64;
    format!("{:02}:{:02}:{:03}", ms / 60_000, ms / 1000 % 60, ms % 1000)
}

/// The moment line: how many hits use the file, and the first one.
pub(super) fn moments_text(copy: &DefaultCopy) -> String {
    let count = copy.moments.len();
    let noun = if count == 1 { "hit" } else { "hits" };
    match copy.moments.first() {
        Some((difficulty, ms)) => format!("{count} {noun}, first at {} in {difficulty}", osu_time(*ms)),
        None => format!("{count} {noun}"),
    }
}

/// Write the copy / Leave it out. With a `file`, screen readers hear the file name with each
/// button ("Write the copy: soft-hitclap3.wav"); without one, the buttons are for all files
/// ("Write all copies" / "Leave all out").
fn choice_buttons(ui: &mut egui::Ui, write: Option<bool>, file: Option<&str>) -> Option<bool> {
    let mut chosen = None;
    let texts = if file.is_some() { [WRITE, LEAVE] } else { [WRITE_ALL, LEAVE_ALL] };
    for (text, value) in [(texts[0], true), (texts[1], false)] {
        let selected = write == Some(value);
        let response = ui.selectable_label(selected, text);
        if let Some(file) = file {
            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, format!("{text}: {file}")));
        }
        if response.clicked() {
            chosen = Some(value);
        }
    }
    chosen
}

/// Draws the section for `copies`; `write` holds the file names chosen to be written.
pub(super) fn section(ui: &mut egui::Ui, copies: &[DefaultCopy], write: &BTreeSet<String>) -> Asked {
    section_with(ui, copies, write, "These files would hold only osu!'s default sounds. Export leaves them out unless you choose Write the copy.")
}

/// The section with its own first line (`intro`), for the Copy hitsounds and Generate review.
pub(crate) fn section_with(ui: &mut egui::Ui, copies: &[DefaultCopy], write: &BTreeSet<String>, intro: &str) -> Asked {
    let mut asked = Asked::default();
    if copies.is_empty() {
        return asked;
    }
    let p = crate::theme::palette();
    ui.label(RichText::new(TITLE).strong().size(13.0));
    ui.label(RichText::new(intro).size(12.0).color(p.secondary));
    ui.horizontal(|ui| {
        let all = if copies.iter().all(|c| write.contains(&c.file_name)) {
            Some(true)
        } else {
            copies.iter().all(|c| !write.contains(&c.file_name)).then_some(false)
        };
        if let Some(chosen) = choice_buttons(ui, all, None) {
            asked.choice = Some((None, chosen));
        }
    });
    for copy in copies {
        let written = write.contains(&copy.file_name);
        ui.separator();
        ui.label(RichText::new(&copy.file_name).strong().size(12.0)).on_hover_text(format!("Holds the default {}", copy.sound));
        ui.label(RichText::new(format!("Default {}. {}", copy.sound, copy.reason)).size(12.0));
        let moments = moments_text(copy);
        if ui.link(RichText::new(&moments).size(12.0)).on_hover_text("Go to the first hit").clicked() {
            asked.seek = copy.moments.first().map(|(_, ms)| *ms);
        }
        ui.horizontal(|ui| {
            if let Some(chosen) = choice_buttons(ui, Some(written), Some(&copy.file_name)) {
                asked.choice = Some((Some(copy.file_name.clone()), chosen));
            }
        });
        if !written {
            ui.label(RichText::new(&copy.left_out).size(12.0).color(p.secondary));
        }
    }
    asked
}

#[cfg(test)]
#[path = "../../../../tests/apps/gui/unit/export/default_copies.rs"]
mod tests;

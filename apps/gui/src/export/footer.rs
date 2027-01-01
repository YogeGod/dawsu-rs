//! The buttons of the Export window, and why its main button waits.

use super::words::{self, Block};
use super::{Asked, Check, Export, Key, Place, places, rows, valid};
use dawsu_application::Application;
use eframe::egui::{self, RichText};

/// Answers whether to close the window.
pub(super) fn draw(ui: &mut egui::Ui, app: &Application, export: &mut Export, key: &Key, check: Check, asked: &mut Asked) -> bool {
    let p = crate::theme::palette();
    let status = app.export_status();
    let plan = status.preview.map(|preview| &preview.plan).filter(|_| check == Check::Done);
    let skipped = plan.map_or(0, |plan| plan.skipped.len());
    let writing = export.writing.is_some();
    let busy = !writing && (app.is_busy() || app.exports_after_save());
    let blocked = words::blocked(if export.midi {
        // It is made from what is on screen, so there is nothing to check.
        Block { writing, busy, ..Block::default() }
    } else {
        Block {
            invalid: !valid(&export.choices),
            no_range: key.no_range(),
            // An `.osz` of the mapset as it is saved is no export of a range.
            none_on: key.count() == 0 && (key.choices.cycle || !export.osz()),
            writing,
            busy,
            checking: check == Check::Busy,
            failed: plan.is_some_and(|plan| !plan.verification.passed),
            none_written: key.count() > 0 && skipped == key.count(),
        }
    });
    if !export.midi && rows::icon_button(ui, Some("Settings"), "Settings", export.settings, 0.0).clicked() {
        export.settings = !export.settings;
    }
    let failed = !export.midi && (export.error.is_some() || check == Check::Failed);
    let mut close = false;
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if failed {
            asked.again = crate::chrome::primary_button(ui, "Try again", !busy && !key.no_range()).clicked();
        } else {
            let label = match export.place() {
                Place::Midi => places::EXPORT_MIDI.into(),
                Place::Osz => words::EXPORT_OSZ.into(),
                _ => words::export_label(key.count() - skipped),
            };
            if crate::chrome::primary_button(ui, &label, blocked.is_none()).clicked() {
                asked.midi = export.midi;
                // The preview still there just after the last difficulty was switched off is an old one.
                asked.pack = export.osz() && key.count() == 0;
                asked.export = status.preview.map(|preview| preview.id).filter(|_| !asked.pack && !asked.midi);
            }
        }
        close = crate::chrome::secondary_button(ui, "Close", true).clicked();
        if let Some(reason) = blocked.filter(|_| !failed) {
            ui.add_space(4.0);
            ui.add(egui::Label::new(RichText::new(reason).size(12.0).color(p.muted)).truncate());
        }
    });
    close
}

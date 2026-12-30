//! The card about a write to a map folder that was cut off. No key answers it: files change, or stay
//! half written, only after a click.

use crate::chrome::{ModalSpec, modal_frame, primary_button, secondary_button};
use dawsu_application::{Application, CutOff, CutOffKind};
use eframe::egui;

const PUT_BACK: &str = "Put the old files back";
const KEEP: &str = "Keep the files as they are";
const CANCEL: &str = "Cancel";
const KEEP_TIP: &str = "The older copies stay in dawsu!'s data folder.";

/// The first names, and how many more there are.
fn list(names: &[String]) -> String {
    const SHOWN: usize = 6;
    let first = names.iter().take(SHOWN).cloned().collect::<Vec<_>>().join(", ");
    if names.len() > SHOWN { format!("{first} and {} more", names.len() - SHOWN) } else { first }
}

fn text(card: &CutOff) -> String {
    let name = &card.name;
    match card.kind {
        CutOffKind::Half => format!("Writing to {name} was cut off. New: {}. Still old: {}.", list(&card.new), list(&card.old)),
        CutOffKind::OnlySounds => format!("Writing to {name} was cut off after {}. Your saved hits need the old sound.", list(&card.new)),
        CutOffKind::Changed => {
            let copies = card.copies.as_ref().map(|path| format!(" The older copies are in {}.", dawsu_foundation::display_path(path)));
            format!("Writing to {name} was cut off, and {} changed after that. dawsu! left all files alone.{}", list(&card.changed), copies.unwrap_or_default())
        }
        CutOffKind::Unreadable => format!("Writing to {name} was cut off, and dawsu! cannot read what it was doing."),
    }
}

/// The buttons from left to right. The last one is the main one.
fn buttons(kind: CutOffKind) -> [&'static str; 2] {
    match kind {
        CutOffKind::Half => [KEEP, PUT_BACK],
        CutOffKind::OnlySounds => [CANCEL, PUT_BACK],
        CutOffKind::Changed | CutOffKind::Unreadable => [CANCEL, KEEP],
    }
}

pub(super) fn show(ctx: &egui::Context, app: &mut Application) -> bool {
    let Some(card) = app.cut_off() else { return false };
    let (text, [left, main], ready) = (text(card), buttons(card.kind), app.can_answer_cut_off());
    let (mut open, mut picked) = (true, None);
    let mut spec = ModalSpec::new("prompt:cut-off", "Some files are only half written", 520.0);
    spec.close_on_backdrop = false;
    spec.close_on_escape = left == CANCEL && ready;
    spec.show_close = left == CANCEL && ready;
    modal_frame(ctx, spec, &mut open, |m| {
        m.body(|ui| {
            ui.add(egui::Label::new(&text).wrap());
        });
        m.footer(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                for (label, button) in [(main, primary_button(ui, main, ready)), (left, secondary_button(ui, left, ready))] {
                    let button = if label == KEEP { button.on_hover_text(KEEP_TIP) } else { button };
                    if button.clicked() {
                        picked = Some(label);
                    }
                }
            });
        });
    });
    match picked {
        Some(PUT_BACK) => app.put_back_cut_off(),
        Some(KEEP) => app.keep_cut_off(),
        Some(_) => app.dismiss_cut_off(),
        None if !open => app.dismiss_cut_off(),
        None => {}
    }
    true
}

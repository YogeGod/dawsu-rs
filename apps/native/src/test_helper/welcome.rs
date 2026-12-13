//! The first-start question (public beta plan, task 2): "Use the test helper?" with Yes and No.
//! Shown once, on the app's first start with the helper in the build; the answer goes to
//! `Preferences.helper` and the question never comes back. It sits in the bottom-right corner,
//! where the mascot lives, so it never covers the Quick start tour in the middle of the window.

use super::floral;
use super::mascot;
use eframe::egui::{self, Align2, Order, RichText, vec2};

pub(crate) const WELCOME_TITLE: &str = "Use the test helper?";
pub(crate) const WELCOME_YES: &str = "Yes";
pub(crate) const WELCOME_NO: &str = "No";
/// The one line that says the choice is not final.
pub(crate) const WELCOME_LATER: &str = "You can change this later in Preferences or in the Help menu.";
const WIDTH: f32 = 300.0;
const MARGIN: f32 = 12.0;

pub(crate) fn area_id() -> egui::Id {
    egui::Id::unique("dawsu-test-helper-welcome")
}

/// Draws the question. Returns the answer on the frame it is clicked.
pub(crate) fn show(ctx: &egui::Context) -> Option<bool> {
    let palette = floral::palette();
    let corner = ctx.content_rect().right_bottom() - vec2(MARGIN, MARGIN);
    let mut answer = None;
    egui::Area::new(area_id()).order(Order::Tooltip).pivot(Align2::RIGHT_BOTTOM).fixed_pos(corner).show(ctx, |ui| {
        floral::paper(ui).show(ui, |ui| {
            ui.set_width(WIDTH);
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(44.0, 44.0), egui::Sense::hover());
                mascot::paint(ui.painter(), rect, &palette, mascot::pose_in(ui.input(|i| i.time), None, mascot::Mood::Idle));
                ui.vertical(|ui| {
                    ui.label(RichText::new(WELCOME_TITLE).strong().size(15.0));
                    ui.add(egui::Label::new("A small helper in the corner. Report a bug or share an idea in about 30 seconds.").wrap());
                });
            });
            ui.add(egui::Label::new(RichText::new("Nothing is sent by itself: you see every report first.").color(palette.muted)).wrap());
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.add(floral::primary(WELCOME_YES)).on_hover_text("Show the helper. It stays in the corner until you need it.").clicked() {
                    answer = Some(true);
                }
                if ui.button(WELCOME_NO).on_hover_text("No helper. dawsu! works the same without it.").clicked() {
                    answer = Some(false);
                }
            });
            ui.add(egui::Label::new(RichText::new(WELCOME_LATER).small().color(palette.muted)).wrap());
        });
    });
    answer
}

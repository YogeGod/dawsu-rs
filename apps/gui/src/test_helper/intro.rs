//! Three short cards that explain the helper on its first use (public beta plan, task 3). Shown in
//! the panel until "Got it" or "Skip"; `Preferences.helper.intro_seen` keeps them from coming back.

use eframe::egui::{self, RichText};

pub(crate) const NEXT_LABEL: &str = "Next";
pub(crate) const BACK_LABEL: &str = "Back";
pub(crate) const DONE_LABEL: &str = "Got it";
pub(crate) const SKIP_LABEL: &str = "Skip";

/// Each card: a title and two or three short lines.
pub(crate) const CARDS: [(&str, &str); 3] = [
    ("Hi! I am the test helper.", "I sit in the corner of the window. Click me to open or close this panel. Drag me to move me out of the way."),
    ("Found a bug? Have an idea?", "Pick \"Report a bug\" or \"Share an idea\", write a few words, and save. It takes about 30 seconds."),
    (
        "You decide what goes out.",
        "Tick what goes in and read the exact text first. Then send it to GitHub, with or without a GitHub account, or keep it as a zip file. Nothing leaves your PC before you click. To turn me off, use Preferences or the Help menu.",
    ),
];

#[derive(Default)]
pub(crate) struct Intro {
    pub(crate) card: usize,
}

/// Draws the current card. Returns true when the tester is done with the cards.
pub(crate) fn show(ui: &mut egui::Ui, intro: &mut Intro, palette: &crate::theme::Palette) -> bool {
    let card = intro.card.min(CARDS.len() - 1);
    let (title, text) = CARDS[card];
    let mut done = false;
    ui.add_space(6.0);
    ui.label(RichText::new(title).strong().size(15.0));
    ui.add_space(4.0);
    ui.add(egui::Label::new(text).wrap());
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("{} / {}", card + 1, CARDS.len())).small().color(palette.muted));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if card + 1 == CARDS.len() {
                if ui.add(super::floral::primary(DONE_LABEL)).on_hover_text("Close the tour and start a report.").clicked() {
                    done = true;
                }
            } else if ui.add(super::floral::primary(NEXT_LABEL)).on_hover_text("The next card.").clicked() {
                intro.card = card + 1;
            }
            if card > 0 && ui.button(BACK_LABEL).on_hover_text("The card before.").clicked() {
                intro.card = card - 1;
            }
            if card + 1 < CARDS.len() && ui.button(SKIP_LABEL).on_hover_text("Skip the tour. It does not come back.").clicked() {
                done = true;
            }
        });
    });
    done
}

//! Whole song or only the cycle range: the choice under the difficulties in the Export window.

use dawsu_application::{Application, presentation::MIN_CYCLE_MS};
use eframe::egui::{self, RichText};

/// From the left marker up to the right one, in song ms. A hit at the right marker is not in it.
pub(super) type Range = (f64, f64);

pub(super) const REVERSED: &str = "The markers are reversed. Drag left to right on the ruler's top strip.";
pub(super) const SHORT: &str = "The markers are too close. Drag left to right on the ruler's top strip.";
pub(super) const NOTE: &str =
    "The hit at the left marker is included, the one at the right marker is not. Volume curves, slider ticks and moving files out wait for Whole song.";

/// The range between the markers, also while the loop is off, or why there is none.
pub(super) fn markers(app: &Application) -> Result<Range, &'static str> {
    let (left, right) = (app.locator_left(), app.locator_right());
    if right < left {
        return Err(REVERSED);
    }
    // Also false for a marker that is not a number.
    if left >= 0.0 && right.is_finite() && right - left >= MIN_CYCLE_MS { Ok((left, right)) } else { Err(SHORT) }
}

/// Answers with the other choice when it was clicked. A range that stopped being one stays chosen:
/// it never turns into the whole song by itself.
pub(super) fn draw(ui: &mut egui::Ui, cycle: bool, markers: Result<Range, &'static str>) -> Option<bool> {
    let p = crate::theme::palette();
    let mut now = cycle;
    let changed = ui
        .horizontal(|ui| {
            ui.set_min_height(32.0);
            ui.label(RichText::new("Hits from").size(13.0));
            ui.add_space(8.0);
            let changed = crate::chrome::segmented_tabs(ui, &mut now, &[(false, "Whole song", true), (true, "Cycle range only", cycle || markers.is_ok())]);
            let (text, ink) = match markers {
                Ok((left, right)) => {
                    (format!("{} to {}", crate::cycle_ruler::kiai::clock(left), crate::cycle_ruler::kiai::clock(right)), if cycle { p.text } else { p.muted })
                }
                Err(why) => (why.to_owned(), if cycle { p.warning } else { p.muted }),
            };
            ui.add(egui::Label::new(RichText::new(text).size(12.0).color(ink)).truncate());
            changed
        })
        .inner;
    if cycle && markers.is_ok() {
        ui.add(egui::Label::new(RichText::new(NOTE).size(12.0).color(p.secondary)).wrap_mode(egui::TextWrapMode::Wrap));
    }
    changed.then_some(now)
}

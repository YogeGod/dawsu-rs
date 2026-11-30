//! The first-run Quick start tour (MAP.md W4-4, Tauri `QuickStartTour.svelte` and
//! `lib/quickStart.js`): five cards with Back, Next and Skip tour. It opens by itself once, the
//! first time a map is open; Help › Quick start tour opens it again. "Done" is kept on this
//! computer (a marker file in the data folder, where Tauri uses its localStorage).

use eframe::egui::{self, RichText};

/// `stepsFor`: the cards' titles and bodies, with the Draw key of the current shortcuts.
pub fn steps_for(draw_key: Option<&str>) -> [(&'static str, String); 5] {
    let draw = draw_key.map_or_else(|| "Draw".to_string(), |k| format!("Draw ({k})"));
    [
        ("Pick a sound for each row", "The Browser on the left holds your samples. Click one to hear it, then Use in active lane to give that row its sound.".into()),
        ("Draw a hit on a circle", format!("Each row plays one sound. With {draw}, click a row under a circle and the hit snaps onto it. Press Space to hear it with the song.")),
        ("Set how loud each hit is", "Open Volume and Mixer under the timeline. Drag a bar up or down to change a hit's volume; hits at one moment move together.".into()),
        ("Check the difficulty", "The Difficulty card in the Inspector marks problems in this difficulty. Generate…, New… and Copy… fill other difficulties from it.".into()),
        ("Save and export", "Save writes the hitsounds into the .osu file. Export… copies your hitsounds into the other difficulties.".into()),
    ]
}

pub const STEP_COUNT: usize = 5;

/// `clampStep`: steps are 1-based, as the header shows them.
pub fn clamp_step(step: f64) -> usize {
    let s = if step.is_finite() { step.trunc() } else { 0.0 };
    if s < 1.0 { 1 } else { (s as usize).min(STEP_COUNT) }
}

/// `shouldAutoOpen`: with a map open, not over the start screen or the first-launch preset choice,
/// and not done before.
pub fn should_auto_open(has_document: bool, show_home: bool, first_launch: bool, done: bool) -> bool {
    has_document && !show_home && !first_launch && !done
}

fn done_marker() -> std::path::PathBuf {
    dawsu_application::data_folder().join("quick-start-done")
}

#[derive(Default)]
pub struct QuickStart {
    /// The card showing (1 to 5), or 0 when closed.
    pub step: usize,
    /// The one automatic check has happened.
    checked: bool,
}

impl QuickStart {
    pub fn open(&mut self) {
        self.step = 1;
    }

    fn finish(&mut self) {
        let _ = std::fs::write(done_marker(), "1");
        self.step = 0;
    }
}

/// Opens the tour by itself the first time a map is open, then draws it while it is open.
pub fn show(ctx: &egui::Context, app: &dawsu_application::Application, home: bool, draw_key: Option<&str>, tour: &mut QuickStart) {
    if !tour.checked && tour.step == 0 && app.document().is_some() {
        tour.checked = true;
        if should_auto_open(true, home, app.first_launch(), done_marker().is_file()) {
            tour.open();
        }
    }
    if tour.step == 0 {
        return;
    }
    let p = &crate::theme::palette();
    let step = clamp_step(tour.step as f64);
    let steps = steps_for(draw_key);
    let (title, body) = &steps[step - 1];
    let last = step == STEP_COUNT;
    egui::Window::new("Quick start").id(egui::Id::unique("quick-start")).title_bar(false).resizable(false).fixed_size([380.0, 0.0]).anchor(egui::Align2::CENTER_TOP, [0.0, 112.0]).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("QUICK START · {step} OF {STEP_COUNT}")).small().strong().color(p.secondary));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                for i in (0..STEP_COUNT).rev() {
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 4.0), egui::Sense::hover());
                    ui.painter().rect_filled(rect, 2.0, if i < step { p.accent } else { p.control });
                }
            });
        });
        ui.label(RichText::new(*title).strong().size(15.0));
        ui.label(body);
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            // A clicked button lets go of focus, so Space plays the song instead of pressing it again.
            let back = ui.add_enabled(step > 1, egui::Button::new("Back"));
            if back.clicked() {
                back.surrender_focus();
                tour.step = clamp_step(step as f64 - 1.0);
            }
            let next = ui.button(RichText::new(if last { "Done" } else { "Next" }).strong());
            if next.clicked() {
                next.surrender_focus();
                if last {
                    tour.finish();
                } else {
                    tour.step = clamp_step(step as f64 + 1.0);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let skip = ui.button("Skip tour");
                if skip.clicked() {
                    skip.surrender_focus();
                    tour.finish();
                }
            });
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn the_quick_start_helpers_equal_the_recorded_js() {
        let c: Value = serde_json::from_str(include_str!("cases/quick-start.json")).unwrap();
        for x in c["steps"].as_array().unwrap() {
            let steps = steps_for(x[0].as_str());
            for (got, want) in steps.iter().zip(x[1].as_array().unwrap()) {
                assert_eq!((got.0, got.1.as_str()), (want["title"].as_str().unwrap(), want["body"].as_str().unwrap()), "{x}");
            }
        }
        for x in c["clamp"].as_array().unwrap() {
            // JS `Number("3")` is 3; null and NaN are 1.
            let input = x[0].as_f64().or_else(|| x[0].as_str().and_then(|s| s.parse().ok())).unwrap_or(f64::NAN);
            let step = clamp_step(input);
            assert_eq!(step as u64, x[1].as_u64().unwrap(), "{x}");
            assert_eq!(clamp_step(step as f64 + 1.0) as u64, x[2].as_u64().unwrap(), "{x}");
            assert_eq!(clamp_step(step as f64 - 1.0) as u64, x[3].as_u64().unwrap(), "{x}");
            assert_eq!(step == STEP_COUNT, x[4].as_bool().unwrap(), "{x}");
        }
        for x in c["auto"].as_array().unwrap() {
            let b = |i: usize| x[i].as_bool().unwrap();
            assert_eq!(should_auto_open(b(0), b(1), b(2), b(3)), b(4), "{x}");
        }
    }
}

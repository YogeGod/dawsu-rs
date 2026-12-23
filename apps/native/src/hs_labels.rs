//! Option words shared by Export, Copy hitsounds and Shared Base (P3-01 S4, owner decision Q1).
//! Options that work the same share one label; options that differ keep their own honest name.

use eframe::egui;

/// Tolerance in Export, Copy hitsounds and Shared Base. The field shows the unit.
pub const MATCH_WITHIN: &str = "Match hits within";
/// Export and Copy hitsounds: what happens when two hits land on one object ([`two_hits`]).
pub const TWO_HITS: &str = "Two hits on one object";
pub const COMBINE: &str = "Combine";
pub const LATER_WINS: &str = "Later one wins";
/// Export and Copy hitsounds.
pub const COPY_VOLUMES: &str = "Copy volumes";
/// Copy hitsounds' legacy mute: slider and spinner ends on the chosen beat divisors.
pub const COPY_MUTE_BY_DIVISOR: &str = "Mute slider ends by beat divisor";
/// Export's structured mute: ends no hit lands on.
pub const EXPORT_MUTE_UNMATCHED: &str = "Mute slider ends (5%)";
/// Copy hitsounds: timed storyboard samples on slider ticks.
pub const COPY_TICK_SAMPLES: &str = "Timed samples at slider ticks";
/// Copy hitsounds: timed storyboard samples along slides.
pub const COPY_SLIDE_SAMPLES: &str = "Timed samples during slides";
/// Export's switch for the new hitsound difficulty.
pub const EXPORT_SLIDER_AUDIO: &str = "Also add slider slide, whistle and tick sounds";

/// The choice for [`TWO_HITS`].
pub fn two_hits(ui: &mut egui::Ui, salt: &str, later_wins: &mut bool) -> egui::Response {
    egui::ComboBox::from_id_salt(salt)
        .selected_text(if *later_wins { LATER_WINS } else { COMBINE })
        .show_ui(ui, |ui| {
            ui.selectable_value(later_wins, false, COMBINE);
            ui.selectable_value(later_wins, true, LATER_WINS);
        })
        .response
}

/// Labels that were replaced; no window may show them.
#[cfg(test)]
pub const RETIRED: [&str; 12] = [
    "Timing tolerance (ms)",
    "Match within",
    "Match within (ms)",
    "Leniency (ms)",
    "Later moment wins",
    "Later moment wins on nearby hits",
    "Mute unmatched slider ends",
    "Mute unmatched slider and spinner ends",
    "Mute un-hit slider ends",
    "Add timed samples at slider ticks",
    "Add timed samples during slides",
    "Slider slide, whistle and tick audio",
];

//! Option labels shared by Export, Copy hitsounds and Shared Base (P3-01 S4, owner decision Q1).
//! Options that work the same share one label; options that differ keep their own honest name.

/// Tolerance in Export, Copy hitsounds and Shared Base.
pub const MATCH_WITHIN: &str = "Match within (ms)";
/// Export and Copy hitsounds: the later source moment replaces earlier ones in the match window.
pub const LATER_WINS: &str = "Later moment wins";
/// Export and Copy hitsounds.
pub const COPY_VOLUMES: &str = "Copy volumes";
/// Copy hitsounds' legacy mute: slider and spinner ends on the chosen beat divisors.
pub const COPY_MUTE_BY_DIVISOR: &str = "Mute slider ends by beat divisor";
/// Export's structured mute: ends no matched hitsound lands on.
pub const EXPORT_MUTE_UNMATCHED: &str = "Mute unmatched slider ends";
/// Copy hitsounds: timed storyboard samples on slider ticks.
pub const COPY_TICK_SAMPLES: &str = "Timed samples at slider ticks";
/// Copy hitsounds: timed storyboard samples along slides.
pub const COPY_SLIDE_SAMPLES: &str = "Timed samples during slides";
/// Export's base generation switch (unchanged name).
pub const EXPORT_SLIDER_AUDIO: &str = "Slider slide, whistle and tick audio";

/// Labels S4 replaced; no window may show them.
#[cfg(test)]
pub const RETIRED: [&str; 8] = [
    "Timing tolerance (ms)",
    "Match within",
    "Leniency (ms)",
    "Later moment wins on nearby hits",
    "Mute unmatched slider and spinner ends",
    "Mute un-hit slider ends",
    "Add timed samples at slider ticks",
    "Add timed samples during slides",
];

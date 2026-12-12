//! The instrument kind of a drum row (Kick, Snare, High Tom, Closed Hat, …): what the row's
//! standard color follows ([`crate::colors::drum_kind_color`]) and what a row's color is matched
//! on when the drum map changes. A row's kind defaults from its name, with the same word rules
//! as [`crate::drums::drum_family`], one step finer.

use crate::drums::{DrumMap, DrumRow};

/// The instrument a drum row plays. Stored in a `.dawsudrum` file as [`DrumKind::as_str`] only
/// when it differs from the kind its name gives ([`DrumKind::from_name`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DrumKind {
    Kick,
    Snare,
    Clap,
    Rim,
    HighTom,
    MidTom,
    FloorTom,
    ClosedHat,
    OpenHat,
    PedalHat,
    Ride,
    Crash,
    China,
    Splash,
    Perc,
    Fx,
    #[default]
    Other,
}

impl DrumKind {
    /// Every kind, in the order the palette table lists them.
    pub const ALL: [DrumKind; 17] = [
        DrumKind::Kick,
        DrumKind::Snare,
        DrumKind::Clap,
        DrumKind::Rim,
        DrumKind::HighTom,
        DrumKind::MidTom,
        DrumKind::FloorTom,
        DrumKind::ClosedHat,
        DrumKind::OpenHat,
        DrumKind::PedalHat,
        DrumKind::Ride,
        DrumKind::Crash,
        DrumKind::China,
        DrumKind::Splash,
        DrumKind::Perc,
        DrumKind::Fx,
        DrumKind::Other,
    ];

    /// The kind's name in a `.dawsudrum` file (`"HighTom"`, `"FX"`).
    pub fn as_str(self) -> &'static str {
        match self {
            DrumKind::Kick => "Kick",
            DrumKind::Snare => "Snare",
            DrumKind::Clap => "Clap",
            DrumKind::Rim => "Rim",
            DrumKind::HighTom => "HighTom",
            DrumKind::MidTom => "MidTom",
            DrumKind::FloorTom => "FloorTom",
            DrumKind::ClosedHat => "ClosedHat",
            DrumKind::OpenHat => "OpenHat",
            DrumKind::PedalHat => "PedalHat",
            DrumKind::Ride => "Ride",
            DrumKind::Crash => "Crash",
            DrumKind::China => "China",
            DrumKind::Splash => "Splash",
            DrumKind::Perc => "Perc",
            DrumKind::Fx => "FX",
            DrumKind::Other => "Other",
        }
    }

    /// Reads [`DrumKind::as_str`] back, ignoring case; `None` for a name this version does not know.
    pub fn parse(text: &str) -> Option<DrumKind> {
        DrumKind::ALL.into_iter().find(|k| k.as_str().eq_ignore_ascii_case(text.trim()))
    }

    /// The kind a row's name gives ("Kick", "Floor Tom", "HH Pedal", "Snare Sidestick", …);
    /// [`DrumKind::Other`] when no word fits.
    pub fn from_name(name: &str) -> DrumKind {
        let lower = name.to_ascii_lowercase();
        let has = |words: &[&str]| words.iter().any(|w| lower.contains(w));
        let word = |w: &str| lower.split(|c: char| !c.is_ascii_alphanumeric()).any(|x| x == w);
        let words = |ws: &[&str]| ws.iter().any(|w| word(w));
        if has(&["kick", "bass drum"]) || word("bd") {
            DrumKind::Kick
        } else if has(&["china"]) {
            DrumKind::China
        } else if has(&["splash"]) {
            DrumKind::Splash
        } else if has(&["ride"]) || word("bell") {
            DrumKind::Ride
        } else if has(&["crash", "stack", "cymbal"]) {
            if words(&["fx", "sfx", "reverse"]) { DrumKind::Fx } else { DrumKind::Crash }
        } else if has(&["hat", "pedal", "tip tight", "edge tight", "tip closed", "edge closed", "tight tip", "tight edge", "closed tip", "closed edge"])
            || lower.starts_with("open")
            || words(&["hh", "cc"])
        {
            if has(&["pedal", "foot"]) {
                DrumKind::PedalHat
            } else if has(&["open", "loose"]) {
                DrumKind::OpenHat
            } else {
                DrumKind::ClosedHat
            }
        } else if words(&["tom", "toms"]) {
            if has(&["floor"]) {
                DrumKind::FloorTom
            } else if has(&["mid"]) {
                DrumKind::MidTom
            } else if has(&["high", "rack"]) || words(&["hi", "1"]) {
                DrumKind::HighTom
            } else {
                DrumKind::MidTom
            }
        } else if has(&["sidestick", "side stick", "cross stick", "crossstick", "stick click"]) || words(&["rim", "rimclick"]) {
            DrumKind::Rim
        } else if has(&["snare", "flam", "ruff", "wires", "rimshot"]) {
            DrumKind::Snare
        } else if has(&["clap"]) {
            DrumKind::Clap
        } else if words(&["fx", "sfx", "effect", "riser", "sweep", "impact", "noise"]) {
            DrumKind::Fx
        } else if has(&["perc", "cowbell", "tamb", "shaker", "conga", "bongo", "clave", "block", "cabasa", "guiro", "triangle", "agogo", "timbale", "maraca"]) {
            DrumKind::Perc
        } else {
            DrumKind::Other
        }
    }
}

/// The drum map changed (another preset, a rebuild): each row of `new` without its own color
/// takes the color of the `old` row that plays the same instrument, the same kind and the same
/// name (case and outer spaces ignored). A row that has its own color keeps it.
///
/// The row with the same row id comes first (two rows with one name keep their own colors); it
/// counts only for the same instrument, as row ids can repeat by position between drum maps.
pub fn carry_row_colors(old: &DrumMap, new: &mut DrumMap) {
    let by_id = |row: &DrumRow| old.rows.iter().position(|o| o.id == row.id && instrument_key(o) == instrument_key(row));
    let claimed: Vec<usize> = new.rows.iter().filter_map(by_id).collect();
    let colors: Vec<Option<String>> = new
        .rows
        .iter()
        .map(|row| match by_id(row) {
            Some(same) => old.rows[same].color.clone(),
            None => old
                .rows
                .iter()
                .enumerate()
                .find(|(i, o)| o.color.is_some() && !claimed.contains(i) && instrument_key(o) == instrument_key(row))
                .and_then(|(_, o)| o.color.clone()),
        })
        .collect();
    for (row, color) in new.rows.iter_mut().zip(colors) {
        if row.color.is_none() {
            row.color = color;
        }
    }
}

/// What a row's color follows between drum maps: its kind and its name (case and outer spaces
/// ignored).
pub fn instrument_key(row: &DrumRow) -> (DrumKind, String) {
    (row.kind, row.name.trim().to_lowercase())
}

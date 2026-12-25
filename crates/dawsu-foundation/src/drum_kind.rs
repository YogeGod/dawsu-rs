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
        Self::recognize(name, false)
    }

    /// Sound files also use short codes and take numbers. Keep the interpretation of saved row names stable.
    pub fn from_sample_name(name: &str) -> DrumKind {
        Self::recognize(name, true)
    }

    fn recognize(name: &str, sample: bool) -> DrumKind {
        let lower = name.to_ascii_lowercase();
        let has = |words: &[&str]| words.iter().any(|w| lower.contains(w));
        let word =
            |w: &str| lower.split(|c: char| !c.is_ascii_alphanumeric()).any(|x| x == w || (sample && x.trim_end_matches(|c: char| c.is_ascii_digit()) == w));
        let words = |ws: &[&str]| ws.iter().any(|w| word(w));
        if has(&["kick", "bass drum"]) || word("bd") || (sample && has(&["bassdrum"])) {
            DrumKind::Kick
        } else if sample && has(&["cowbell"]) {
            DrumKind::Perc
        } else if has(&["china"]) {
            DrumKind::China
        } else if has(&["splash"]) {
            DrumKind::Splash
        } else if has(&["ride"]) || word("bell") {
            DrumKind::Ride
        } else if has(&["crash", "stack", "cymbal"]) {
            if words(&["fx", "sfx", "reverse"]) { DrumKind::Fx } else { DrumKind::Crash }
        } else if (!sample && (has(&["hat"]) || lower.starts_with("open")))
            || has(&["pedal", "tip tight", "edge tight", "tip closed", "edge closed", "tight tip", "tight edge", "closed tip", "closed edge"])
            || words(&["hh", "cc"])
            || (sample
                && (words(&["hat", "hats", "chh", "oh", "ohh", "hhc", "hho"])
                    || has(&["hihat", "openhat", "closedhat", "pedalhat", "hhopen", "hhclose", "hhpedal"])))
        {
            if has(&["pedal", "foot"]) {
                DrumKind::PedalHat
            } else if has(&["open", "loose"]) || (sample && words(&["oh", "ohh", "hho"])) {
                DrumKind::OpenHat
            } else {
                DrumKind::ClosedHat
            }
        } else if words(&["tom", "toms"])
            || (sample && (has(&["floortom", "hightom", "hitom", "racktom", "midtom", "lowtom"]) || words(&["mtom", "ftom", "htom", "t1", "t2", "t3", "t4"])))
        {
            if has(&["floor"]) || (sample && (word("low") || words(&["ftom", "t3", "t4"]) || has(&["lowtom"]))) {
                DrumKind::FloorTom
            } else if has(&["mid"]) || (sample && (word("t2") || has(&["rack tom 2", "racktom2"]))) {
                DrumKind::MidTom
            } else if has(&["high", "rack"]) || words(&["hi", "1"]) || (sample && (words(&["htom", "t1"]) || has(&["hitom"]))) {
                DrumKind::HighTom
            } else {
                DrumKind::MidTom
            }
        } else if has(&["sidestick", "side stick", "cross stick", "crossstick", "stick click"])
            || words(&["rim", "rimclick"])
            || (sample && has(&["side-stick", "cross-stick", "side_stick", "cross_stick"]))
        {
            DrumKind::Rim
        } else if has(&["snare", "flam", "ruff", "wires", "rimshot"]) || (sample && words(&["snr", "sd", "sn"])) {
            DrumKind::Snare
        } else if sample && word("cym") {
            DrumKind::Crash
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

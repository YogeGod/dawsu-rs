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

    /// Filenames share the library with keysounds. Only accept drum-specific words and codes.
    pub fn from_sample_name(name: &str) -> Self {
        let lower = name.to_ascii_lowercase();
        let has = |words: &[&str]| words.iter().any(|w| lower.contains(w));
        let tokens: Vec<_> = lower.split(|c: char| !c.is_ascii_alphanumeric()).filter(|s| !s.is_empty()).collect();
        let word = |words: &[&str]| tokens.iter().any(|s| words.contains(&s.trim_end_matches(|c: char| c.is_ascii_digit())));
        let mut codes = tokens.iter().filter(|s| !s.bytes().all(|c| c.is_ascii_digit()));
        let tom_code = match (codes.next(), codes.next()) {
            (Some(code), None) => *code,
            _ => "",
        };
        if has(&["kick", "bassdrum"]) || word(&["bd"]) {
            Self::Kick
        } else if has(&["clap"]) {
            Self::Clap
        } else if has(&["cowbell"]) {
            Self::Perc
        } else if has(&["rimshot", "rim_shot", "rim-shot", "rim shot"]) {
            Self::Snare
        } else if has(&["sidestick", "side stick", "side-stick", "side_stick", "crossstick", "cross stick", "cross-stick", "cross_stick"])
            || word(&["rim", "rimclick"])
        {
            Self::Rim
        } else if has(&["snare"]) || word(&["snr", "sd", "sn"]) {
            Self::Snare
        } else if word(&["pedal"]) || has(&["hhpedal"]) || (word(&["foot"]) && word(&["hh", "hat", "hihat"])) {
            Self::PedalHat
        } else if (has(&["open"]) && has(&["hat"]))
            || (word(&["hh", "hat", "hihat"]) && word(&["open", "loose"]))
            || has(&["hhopen"])
            || word(&["oh", "ohh", "hho"])
        {
            Self::OpenHat
        } else if has(&["hihat", "hi-hat", "hi_hat", "closedhat", "hhclose"]) || word(&["hat", "hh", "chh", "hhc"]) {
            Self::ClosedHat
        } else if word(&["ftom"]) || matches!(tom_code, "t3" | "t4") || (has(&["floor"]) && has(&["tom"])) {
            Self::FloorTom
        } else if word(&["mtom"]) || tom_code == "t2" || (has(&["mid"]) && has(&["tom"])) {
            Self::MidTom
        } else if tom_code == "t1"
            || word(&["htom", "tomhi"])
            || (word(&["hi"]) && word(&["tom"]))
            || has(&["hitom", "racktom"])
            || (has(&["high", "rack"]) && has(&["tom"]))
        {
            Self::HighTom
        } else if word(&["tom", "toms"]) {
            Self::MidTom
        } else if has(&["china"]) {
            Self::China
        } else if has(&["splash"]) {
            Self::Splash
        } else if has(&["crash", "cym"]) {
            Self::Crash
        } else if has(&["ride", "bell"]) {
            Self::Ride
        } else if has(&["perc", "shaker", "tamb", "woodblock", "clave", "bongo", "conga"]) {
            Self::Perc
        } else {
            Self::Other
        }
    }
}

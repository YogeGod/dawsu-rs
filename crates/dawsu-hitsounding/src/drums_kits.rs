//! Bundled drum instrument kit articulation tables (GGD P5, Matt Garstka, Invasion, GM)
//! and `.nka` export parser for [`crate::drums`].

use crate::drums::{Articulation, DrumFileRefusal, DrumKind};
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};

fn invalid(why: impl Into<String>) -> DrumFileRefusal {
    DrumFileRefusal::Invalid(why.into())
}

/// The header line of a GGD map export (`.nka`, saved by EXPORT MAP on a GGD library's Mappings page).
pub const GGD_HEADER: &str = "%ART__articulation_map";
const GGD_MAX_BYTES: usize = 65536;

/// Which line of a GGD export is which articulation, in the order the Mappings page shows them
/// (old `GgdMapFile.Lines`, worked out from a P4 Kit "Invasion" export).
const GGD_LINES: [(usize, &str, &str); 36] = [
    (1, "KICK", "Hit"),
    (4, "SNARE", "Hit"),
    (3, "SNARE", "Flam"),
    (6, "SNARE", "Wires Off"),
    (5, "SNARE", "Ruff"),
    (2, "SNARE", "Sidestick"),
    (7, "TOMS", "Rack Tom 1: Hit"),
    (8, "TOMS", "Rack Tom 2: Hit"),
    (9, "TOMS", "Floor Tom 1: Hit"),
    (10, "TOMS", "Floor Tom 2: Hit"),
    (37, "AUX", "Stick Click"),
    (19, "HATS", "Tip Tight"),
    (13, "HATS", "Edge Tight"),
    (18, "HATS", "Tip Closed"),
    (12, "HATS", "Edge Closed"),
    (14, "HATS", "Open 1"),
    (15, "HATS", "Open 2"),
    (16, "HATS", "Open 3"),
    (17, "HATS", "Pedal"),
    (20, "HATS", "CC"),
    (21, "RIDE", "Bell"),
    (22, "RIDE", "Ride"),
    (30, "CHINA", "Hit"),
    (29, "CHINA", "Choke"),
    (24, "CRASHES", "Main Crash L: Hit"),
    (23, "CRASHES", "Main Crash L: Choke"),
    (26, "CRASHES", "Wide Crash L: Hit"),
    (25, "CRASHES", "Wide Crash L: Choke"),
    (28, "CRASHES", "Main Crash R: Hit"),
    (27, "CRASHES", "Main Crash R: Choke"),
    (32, "SPLASHES", "Splash L: Hit"),
    (31, "SPLASHES", "Splash L: Choke"),
    (34, "SPLASHES", "Splash C: Hit"),
    (33, "SPLASHES", "Splash C: Choke"),
    (35, "MINI HATS", "Hit"),
    (36, "STACK", "Hit"),
];

/// A GGD library's own mapping from its exported map's text: the header, then one note per line
/// (-1 is unmapped), blank lines skipped, at least one line for every articulation.
pub fn ggd_kit(text: &str) -> Result<Vec<Articulation>, DrumFileRefusal> {
    if text.len() > GGD_MAX_BYTES {
        return Err(DrumFileRefusal::TooLarge { limit_bytes: GGD_MAX_BYTES });
    }
    let lines: Vec<&str> = text.split(['\r', '\n']).map(str::trim).filter(|l| !l.is_empty()).collect();
    let last = GGD_LINES.iter().map(|l| l.0).max().unwrap_or(0);
    if lines.len() < last + 2 || lines[0].trim_start_matches('\u{feff}') != GGD_HEADER {
        return Err(DrumFileRefusal::NotThisFormat("this isn't a GGD map export (EXPORT MAP on the library's Mappings page)".into()));
    }
    let notes = lines[1..]
        .iter()
        .enumerate()
        .map(|(i, l)| match l.parse::<i32>() {
            Ok(-1) => Ok(None),
            Ok(n @ 0..=127) => Ok(Some(n as u8)),
            _ => Err(invalid(format!("line {} of the GGD map isn't a MIDI note", i + 2))),
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(GGD_LINES.iter().map(|(line, group, item)| Articulation { group: (*group).into(), item: (*item).into(), note: notes[*line] }).collect())
}

/// GGD Matt Garstka Signature Drums factory mapping (17 kit pieces, 28 main hits + chokes/misc/flex).
pub fn ggd_matt_garstka() -> Vec<Articulation> {
    let a = |group: &str, item: &str, note: Option<u8>| Articulation { group: group.into(), item: item.into(), note };
    vec![
        a("Kicks", "Kick R", Some(36)),
        a("Kicks", "Kick L", Some(35)),
        a("Snare", "Snare Cross Stick", Some(37)),
        a("Snare", "Snare", Some(38)),
        a("Snare", "Snare Flex 2", Some(41)),
        a("Rack Tom 1", "Rack Tom 1", Some(42)),
        a("Rack Tom 2", "Rack Tom 2", Some(43)),
        a("Floor Tom 1", "Floor Tom 1", Some(45)),
        a("Floor Tom 2", "Floor Tom 2", Some(47)),
        a("Hats", "Hats Tight Tip", Some(49)),
        a("Hats", "Hats Tight Edge", Some(50)),
        a("Hats", "Hats Closed Tip", Some(51)),
        a("Hats", "Hats Closed Edge", Some(52)),
        a("Hats", "Hats Open 1", Some(53)),
        a("Hats", "Hats Open 2", Some(54)),
        a("Hats", "Hats Open 3", Some(55)),
        a("Hats", "Hats Pedal Chick", Some(56)),
        a("Hats", "Hats Pedal Ching", Some(57)),
        a("Hats", "Hats Flex 1", Some(113)),
        a("Ride", "Ride Bow", Some(68)),
        a("Ride", "Ride Bell", Some(69)),
        a("Ride", "Ride Crash", Some(70)),
        a("Ride", "Ride Choke", Some(71)),
        a("Ride", "Ride Flex 1", Some(121)),
        a("Crash Left", "Crash Left", Some(60)),
        a("Crash Left", "Crash Left Choke", Some(61)),
        a("Crash Center", "Crash Center", Some(62)),
        a("Crash Center", "Crash Center Choke", Some(63)),
        a("Crash Right", "Crash Right", Some(64)),
        a("Crash Right", "Crash Right Choke", Some(65)),
        a("China", "China", Some(74)),
        a("China", "China Choke", Some(75)),
        a("Splash", "Splash", Some(76)),
        a("Splash", "Splash Choke", Some(77)),
        a("Stack", "Stack", Some(83)),
        a("Mini FX Left", "Mini FX Left", Some(85)),
        a("Mini FX Right", "Mini FX Right", Some(87)),
        a("Stick Click", "Stick Click", Some(33)),
    ]
}

/// GGD P5 (Periphery V: Matt Halpern Signature Pack) default GGD mapping layout.
pub fn ggd_p5() -> Vec<Articulation> {
    let a = |group: &str, item: &str, note: Option<u8>| Articulation { group: group.into(), item: item.into(), note };
    vec![
        a("KICK", "Hit", Some(24)),
        a("SNARE", "Hit", Some(26)),
        a("SNARE", "Flam", Some(27)),
        a("SNARE", "Ruff", Some(28)),
        a("SNARE", "Wires Off", Some(29)),
        a("SNARE", "Sidestick", Some(30)),
        a("TOMS", "Tom 1: Hit", Some(33)),
        a("TOMS", "Tom 2: Hit", Some(34)),
        a("TOMS", "Tom 3: Hit", Some(35)),
        a("TOMS", "Tom 4: Hit", Some(36)),
        a("HATS", "Tip Tight", Some(41)),
        a("HATS", "Edge Tight", Some(42)),
        a("HATS", "Tip Closed", Some(43)),
        a("HATS", "Edge Closed", Some(44)),
        a("HATS", "Open 1", Some(45)),
        a("HATS", "Open 2", Some(46)),
        a("HATS", "Open 3", Some(47)),
        a("HATS", "Pedal", Some(48)),
        a("CRASHES", "Main Crash L: Hit", Some(52)),
        a("CRASHES", "Main Crash L: Choke", Some(53)),
        a("CRASHES", "Main Crash R: Hit", Some(54)),
        a("CRASHES", "Main Crash R: Choke", Some(55)),
        a("CRASHES", "Wide Crash L: Hit", Some(58)),
        a("CRASHES", "Wide Crash L: Choke", Some(59)),
        a("RIDE", "Bell", Some(61)),
        a("RIDE", "Ride", Some(62)),
        a("CHINA", "Hit", Some(64)),
        a("CHINA", "Choke", Some(65)),
        a("SPLASHES", "Splash L: Hit", Some(67)),
        a("SPLASHES", "Splash L: Choke", Some(68)),
        a("STACK", "Hit", Some(70)),
    ]
}

/// GGD Invasion / P4 default mapping layout.
pub fn ggd_invasion() -> Vec<Articulation> {
    let a = |group: &str, item: &str, note: Option<u8>| Articulation { group: group.into(), item: item.into(), note };
    vec![
        a("KICK", "Hit", Some(24)),
        a("SNARE", "Hit", Some(26)),
        a("SNARE", "Flam", Some(27)),
        a("SNARE", "Ruff", Some(28)),
        a("SNARE", "Wires Off", Some(29)),
        a("SNARE", "Sidestick", Some(30)),
        a("TOMS", "Tom 1: Hit", Some(33)),
        a("TOMS", "Tom 2: Hit", Some(34)),
        a("TOMS", "Tom 3: Hit", Some(35)),
        a("TOMS", "Tom 4: Hit", Some(36)),
        a("HATS", "Tip Tight", Some(41)),
        a("HATS", "Edge Tight", Some(42)),
        a("HATS", "Tip Closed", Some(43)),
        a("HATS", "Edge Closed", Some(44)),
        a("HATS", "Open 1", Some(45)),
        a("HATS", "Open 2", Some(46)),
        a("HATS", "Open 3", Some(47)),
        a("HATS", "Pedal", Some(48)),
        a("CRASHES", "Main Crash L: Hit", Some(52)),
        a("CRASHES", "Main Crash L: Choke", Some(53)),
        a("CRASHES", "Main Crash R: Hit", Some(54)),
        a("CRASHES", "Main Crash R: Choke", Some(55)),
        a("RIDE", "Bell", Some(61)),
        a("RIDE", "Ride", Some(62)),
        a("CHINA", "Hit", Some(64)),
        a("CHINA", "Choke", Some(65)),
        a("SPLASHES", "Splash L: Hit", Some(67)),
        a("SPLASHES", "Splash L: Choke", Some(68)),
        a("STACK", "Hit", Some(70)),
    ]
}

/// Standard General MIDI (GM) drum kit mapping (EZdrummer, Superior Drummer, SSD5, MT Power DrumKit).
pub fn general_midi_kit() -> Vec<Articulation> {
    let a = |group: &str, item: &str, note: Option<u8>| Articulation { group: group.into(), item: item.into(), note };
    vec![
        a("KICK", "Hit", Some(36)),
        a("SNARE", "Sidestick", Some(37)),
        a("SNARE", "Hit", Some(38)),
        a("AUX", "Clap", Some(39)),
        a("TOMS", "Tom 1: Hit", Some(50)),
        a("TOMS", "Tom 2: Hit", Some(47)),
        a("TOMS", "Tom 3: Hit", Some(45)),
        a("TOMS", "Tom 4: Hit", Some(41)),
        a("HATS", "Closed Hat", Some(42)),
        a("HATS", "Pedal Hat", Some(44)),
        a("HATS", "Open Hat", Some(46)),
        a("CRASHES", "Crash 1: Hit", Some(49)),
        a("CRASHES", "Crash 2: Hit", Some(57)),
        a("RIDE", "Ride", Some(51)),
        a("RIDE", "Ride Bell", Some(53)),
        a("CHINA", "Hit", Some(52)),
        a("SPLASHES", "Splash: Hit", Some(55)),
    ]
}

/// The General MIDI names of the percussion notes 35 to 81.
const GM_DRUM_NAMES: [&str; 47] = [
    "Kick 2",
    "Kick",
    "Side Stick",
    "Snare",
    "Hand Clap",
    "Snare 2",
    "Floor Tom Low",
    "Closed Hi-Hat",
    "Floor Tom High",
    "Pedal Hi-Hat",
    "Tom Low",
    "Open Hi-Hat",
    "Tom Low-Mid",
    "Tom High-Mid",
    "Crash",
    "Tom High",
    "Ride",
    "China",
    "Ride Bell",
    "Tambourine",
    "Splash",
    "Cowbell",
    "Crash 2",
    "Vibraslap",
    "Ride 2",
    "Bongo High",
    "Bongo Low",
    "Conga High Mute",
    "Conga High",
    "Conga Low",
    "Timbale High",
    "Timbale Low",
    "Agogo High",
    "Agogo Low",
    "Cabasa",
    "Maracas",
    "Whistle Short",
    "Whistle Long",
    "Guiro Short",
    "Guiro Long",
    "Claves",
    "Wood Block High",
    "Wood Block Low",
    "Cuica Mute",
    "Cuica Open",
    "Triangle Mute",
    "Triangle Open",
];

/// The General MIDI name of drum `note`, or `None` outside 35 to 81.
pub fn general_midi_drum_name(note: u8) -> Option<&'static str> {
    GM_DRUM_NAMES.get(usize::from(note).checked_sub(35)?).copied()
}

/// Bundled VST3 instrument kit presets selectable directly in the Drum Map Editor.
pub const INSTRUMENT_KIT_PRESETS: &[&str] = &["GGD P5", "GGD Matt Garstka", "GGD Invasion", "General MIDI"];

/// Looks up one of [`INSTRUMENT_KIT_PRESETS`] by name.
pub fn instrument_kit_by_name(name: &str) -> Option<Vec<Articulation>> {
    match name {
        "GGD P5" => Some(ggd_p5()),
        "GGD Matt Garstka" => Some(ggd_matt_garstka()),
        "GGD Invasion" => Some(ggd_invasion()),
        "General MIDI" => Some(general_midi_kit()),
        _ => None,
    }
}

/// A drum family for the default osu! hitsound of a Drum VST3 kit row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrumFamily {
    Kick,
    Snare,
    Tom,
    HiHat,
    Cymbal,
    Other,
}

/// The owner's default osu! hitsounds per drum family (2026-12-08), the first row of a family
/// on custom index 0 of its slot; extra rows go round the slots on custom index 2, 3, ….
/// Tom: the first tom on drum-hitclap, the floor tom (the last tom) on drum-hitfinish. Hi-hat:
/// open or generic on soft-hitnormal, closed on drum-hitwhistle. Cymbal: crash on
/// soft-hitfinish, Crash 2 on normal-hitfinish; ride, china and splash take the next free ones.
pub const DRUM_FAMILY_SOUNDS: [(DrumFamily, &[(SampleSet, Hitsound)]); 6] = [
    (DrumFamily::Kick, &[(SampleSet::Drum, Hitsound::Normal)]),
    (DrumFamily::Snare, &[(SampleSet::Soft, Hitsound::Clap)]),
    (DrumFamily::Tom, &[(SampleSet::Drum, Hitsound::Clap), (SampleSet::Drum, Hitsound::Finish)]),
    (DrumFamily::HiHat, &[(SampleSet::Soft, Hitsound::Normal), (SampleSet::Drum, Hitsound::Whistle)]),
    (DrumFamily::Cymbal, &[(SampleSet::Soft, Hitsound::Finish), (SampleSet::Normal, Hitsound::Finish)]),
    (
        DrumFamily::Other,
        &[
            (SampleSet::Normal, Hitsound::Whistle),
            (SampleSet::Normal, Hitsound::Clap),
            (SampleSet::Soft, Hitsound::Whistle),
            (SampleSet::Normal, Hitsound::Normal),
        ],
    ),
];

/// The drum family of a kit row's name ("Kick", "Tip Tight", "Tom 3", "Main Crash L", …).
pub fn drum_family(name: &str) -> DrumFamily {
    match DrumKind::from_name(name) {
        DrumKind::Kick => DrumFamily::Kick,
        DrumKind::Snare | DrumKind::Rim => DrumFamily::Snare,
        DrumKind::HighTom | DrumKind::MidTom | DrumKind::FloorTom => DrumFamily::Tom,
        DrumKind::ClosedHat | DrumKind::OpenHat | DrumKind::PedalHat => DrumFamily::HiHat,
        DrumKind::Ride | DrumKind::Crash | DrumKind::China | DrumKind::Splash => DrumFamily::Cymbal,
        DrumKind::Clap | DrumKind::Perc | DrumKind::Fx | DrumKind::Other => {
            let lower = name.to_ascii_lowercase();
            // "Reverse Crash" is an effect as a kind and still sounds like a cymbal.
            if ["crash", "stack", "cymbal"].iter().any(|word| lower.contains(word)) {
                DrumFamily::Cymbal
            } else if lower.contains("rim") {
                // "Rims" and "Rim2" are no kind of their own.
                DrumFamily::Snare
            } else {
                DrumFamily::Other
            }
        }
    }
}

/// One drum sound of the "Drum sound defaults" window: a family slot (always a sound) or a named
/// piece that has no sound of its own until the user pins one (`default` is `None`, "Automatic").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DrumSoundDefault {
    /// The key the user's choice is stored under in preferences.
    pub id: &'static str,
    pub label: &'static str,
    pub family: DrumFamily,
    /// The slot of [`DRUM_FAMILY_SOUNDS`] it stands for; `None` for a piece that can be pinned.
    pub slot: Option<usize>,
    pub default: Option<(SampleSet, Hitsound)>,
}

const fn sound(id: &'static str, label: &'static str, family: DrumFamily, slot: usize) -> DrumSoundDefault {
    let mut i = 0;
    while DRUM_FAMILY_SOUNDS[i].0 as u8 != family as u8 {
        i += 1;
    }
    DrumSoundDefault { id, label, family, slot: Some(slot), default: Some(DRUM_FAMILY_SOUNDS[i].1[slot]) }
}

const fn pinnable(id: &'static str, label: &'static str, family: DrumFamily) -> DrumSoundDefault {
    DrumSoundDefault { id, label, family, slot: None, default: None }
}

/// Every drum sound the user can set a default osu! hitsound for, in window order. The slots
/// take their sound from [`DRUM_FAMILY_SOUNDS`], so the owner's table stays in one place.
pub const DRUM_SOUND_DEFAULTS: [DrumSoundDefault; 18] = [
    sound("kick", "Kick", DrumFamily::Kick, 0),
    sound("snare", "Snare", DrumFamily::Snare, 0),
    sound("tom", "Tom", DrumFamily::Tom, 0),
    sound("floor-tom", "Floor Tom", DrumFamily::Tom, 1),
    sound("hi-hat", "Hi-Hat (open)", DrumFamily::HiHat, 0),
    sound("closed-hi-hat", "Closed Hi-Hat", DrumFamily::HiHat, 1),
    pinnable("pedal-hi-hat", "Pedal Hi-Hat", DrumFamily::HiHat),
    sound("crash", "Crash", DrumFamily::Cymbal, 0),
    sound("crash-2", "Crash 2", DrumFamily::Cymbal, 1),
    pinnable("ride", "Ride", DrumFamily::Cymbal),
    pinnable("ride-bell", "Ride Bell", DrumFamily::Cymbal),
    pinnable("china", "China", DrumFamily::Cymbal),
    pinnable("splash", "Splash", DrumFamily::Cymbal),
    pinnable("cowbell", "Cowbell", DrumFamily::Other),
    sound("percussion", "Percussion", DrumFamily::Other, 0),
    sound("percussion-2", "Percussion 2", DrumFamily::Other, 1),
    sound("percussion-3", "Percussion 3", DrumFamily::Other, 2),
    sound("percussion-4", "Percussion 4", DrumFamily::Other, 3),
];

/// The value stored for a pinnable sound that follows the family rule.
pub const AUTOMATIC: &str = "auto";

/// The twelve osu! hitsounds a default can be: each sampleset's hitnormal, hitwhistle, hitfinish
/// and hitclap.
pub const OSU_DRUM_SOUNDS: [(SampleSet, Hitsound); 12] = {
    let sets = [SampleSet::Normal, SampleSet::Soft, SampleSet::Drum];
    let sounds = [Hitsound::Normal, Hitsound::Whistle, Hitsound::Finish, Hitsound::Clap];
    let mut out = [(SampleSet::Normal, Hitsound::Normal); 12];
    let mut i = 0;
    while i < 12 {
        out[i] = (sets[i / 4], sounds[i % 4]);
        i += 1;
    }
    out
};

/// `drum-hitnormal`, the name of an osu! hitsound on custom index 0.
pub fn osu_sound_name((set, sound): (SampleSet, Hitsound)) -> String {
    format!("{}-{}", crate::rules::set_word(set), crate::rules::sound_word(Sound::Hit(sound)))
}

/// Reads [`osu_sound_name`] back; `None` for any other text.
pub fn parse_osu_sound(name: &str) -> Option<(SampleSet, Hitsound)> {
    OSU_DRUM_SOUNDS.into_iter().find(|&s| osu_sound_name(s) == name)
}

/// The user's drum sound defaults: the built-in table with the user's choices (sound id to
/// [`osu_sound_name`], or [`AUTOMATIC`] for a pinnable sound) laid over it. An unknown id or
/// value is ignored, so an old or edited preferences file never breaks a drum map.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrumSoundTable {
    sounds: [Option<(SampleSet, Hitsound)>; DRUM_SOUND_DEFAULTS.len()],
    /// The mapper's own defaults for single rows.
    pub(crate) rows: crate::drums::DrumRowChoices,
}

impl Default for DrumSoundTable {
    fn default() -> Self {
        Self { sounds: DRUM_SOUND_DEFAULTS.map(|d| d.default), rows: Default::default() }
    }
}

impl DrumSoundTable {
    pub fn with_choices(choices: &std::collections::BTreeMap<String, String>) -> Self {
        let mut table = Self::default();
        for (i, entry) in DRUM_SOUND_DEFAULTS.iter().enumerate() {
            match choices.get(entry.id).map(String::as_str) {
                Some(AUTOMATIC) if entry.slot.is_none() => table.sounds[i] = None,
                Some(name) => table.sounds[i] = parse_osu_sound(name).or(table.sounds[i]),
                None => {}
            }
        }
        table
    }

    /// The sound `id` gets, `None` for an automatic pinnable sound (or an unknown id).
    pub fn sound(&self, id: &str) -> Option<(SampleSet, Hitsound)> {
        DRUM_SOUND_DEFAULTS.iter().position(|d| d.id == id).and_then(|i| self.sounds[i])
    }

    /// The family's slots in order, with the user's sounds.
    fn slots(&self, family: DrumFamily) -> Vec<(SampleSet, Hitsound)> {
        let mut slots: Vec<(usize, (SampleSet, Hitsound))> =
            DRUM_SOUND_DEFAULTS.iter().zip(self.sounds).filter(|(d, _)| d.family == family).filter_map(|(d, s)| Some((d.slot?, s?))).collect();
        slots.sort_by_key(|(slot, _)| *slot);
        slots.into_iter().map(|(_, s)| s).collect()
    }
}

/// Is `id` one of [`DRUM_SOUND_DEFAULTS`], and may it take `value`?
pub fn is_valid_drum_sound_choice(id: &str, value: &str) -> bool {
    DRUM_SOUND_DEFAULTS.iter().any(|d| d.id == id && (parse_osu_sound(value).is_some() || (value == AUTOMATIC && d.slot.is_none())))
}

/// The pinnable sound a row's name names ("Pedal", "Ride Bell", "China", …), if any.
fn pinnable_sound(family: DrumFamily, name: &str) -> Option<usize> {
    let lower = name.to_ascii_lowercase();
    let id = match family {
        DrumFamily::HiHat if lower.contains("pedal") => "pedal-hi-hat",
        DrumFamily::Cymbal if lower.contains("bell") => "ride-bell",
        DrumFamily::Cymbal if lower.contains("ride") => "ride",
        DrumFamily::Cymbal if lower.contains("china") => "china",
        DrumFamily::Cymbal if lower.contains("splash") => "splash",
        DrumFamily::Other if lower.contains("cowbell") => "cowbell",
        _ => return None,
    };
    DRUM_SOUND_DEFAULTS.iter().position(|d| d.id == id)
}

/// The slot (into the family's [`DRUM_FAMILY_SOUNDS`]) a row asks for on custom index 0, if any.
/// `first_tom`/`last_tom` say where the row stands among the kit's toms.
fn preferred_slot(family: DrumFamily, name: &str, first_tom: bool, last_tom: bool) -> Option<usize> {
    let lower = name.to_ascii_lowercase();
    match family {
        DrumFamily::Kick => Some(0),
        // A sidestick, cross stick, flex, or flam before the snare itself never takes soft-hitclap from it.
        DrumFamily::Snare => {
            (lower.contains("snare") && !["cross", "side", "flex", "flam", "ruff", "buzz", "wires", "rim"].iter().any(|w| lower.contains(w))).then_some(0)
        }
        DrumFamily::Tom if lower.contains("floor") || (last_tom && !first_tom) => Some(1),
        DrumFamily::Tom => first_tom.then_some(0),
        DrumFamily::HiHat if lower.contains("closed") || lower.contains("tight") => Some(1),
        DrumFamily::HiHat if lower.contains("open") || ["hi-hat", "hihat", "hi hat", "hats", "hat"].contains(&lower.trim()) => Some(0),
        DrumFamily::Cymbal if lower.contains("crash") && lower.contains('2') => Some(1),
        DrumFamily::Cymbal if lower.contains("crash") => Some(0),
        _ => None,
    }
}

/// The default osu! hitsound for each kit row named in `names` ([`DRUM_FAMILY_SOUNDS`]): first the
/// rows that ask for a slot take it on custom index 0, then the others take a family slot still
/// free on index 0, else go round the family's slots on custom index 2, 3, …. A hitsound in
/// `taken` (another row's) is never given out. `table` holds the user's drum sound defaults: the
/// family slots take its sounds, and a pinned piece (Ride, China, …) asks for its own sound on
/// custom index 0 after the slots have been given out, and goes round it first when that is taken.
pub fn default_osu_lanes_with(names: &[&str], taken: &std::collections::HashSet<SampleIdentity>, table: &DrumSoundTable) -> Vec<SampleIdentity> {
    let target = |(set, sound): (SampleSet, Hitsound), index: u32| SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: CustomIndex::new(index) };
    let families: Vec<DrumFamily> = names.iter().map(|n| drum_family(n)).collect();
    let toms: Vec<usize> = (0..names.len()).filter(|&i| families[i] == DrumFamily::Tom).collect();
    let pins: Vec<Option<(SampleSet, Hitsound)>> = names.iter().zip(&families).map(|(n, &f)| pinnable_sound(f, n).and_then(|p| table.sounds[p])).collect();
    let mut used = taken.clone();
    let mut out: Vec<Option<SampleIdentity>> = vec![None; names.len()];
    for (i, name) in names.iter().enumerate() {
        if pins[i].is_some() {
            continue;
        }
        let slots = table.slots(families[i]);
        let wanted = preferred_slot(families[i], name, toms.first() == Some(&i), toms.last() == Some(&i));
        if let Some(lane) = wanted.and_then(|slot| slots.get(slot)).map(|&s| target(s, 0)).filter(|lane| !used.contains(lane)) {
            used.insert(lane.clone());
            out[i] = Some(lane);
        }
    }
    // A pin selects a sound family for every articulation, even when its
    // unnumbered slot is busy. Automatic pieces can use the remaining slots.
    for (i, pin) in pins.iter().enumerate() {
        if let Some(sound) = pin {
            let lane = std::iter::once(0).chain(2..).map(|index| target(*sound, index)).find(|id| !used.contains(id)).expect("custom indexes never run out");
            used.insert(lane.clone());
            out[i] = Some(lane);
        }
    }
    for i in 0..names.len() {
        if out[i].is_some() {
            continue;
        }
        let slots = table.slots(families[i]);
        let lane = std::iter::once(0)
            .chain(2..)
            .flat_map(|index| slots.iter().map(move |&s| target(s, index)))
            .find(|lane| !used.contains(lane))
            .expect("custom indexes never run out");
        used.insert(lane.clone());
        out[i] = Some(lane);
    }
    out.into_iter().map(|lane| lane.expect("every row got a lane")).collect()
}

/// The osu! hitsound each row asks for because the mapper changed its drum sound default; `None`
/// for a row on a dawsu! default or one that takes what is free.
pub(crate) fn changed_family_lanes(names: &[&str], table: &DrumSoundTable) -> Vec<Option<SampleIdentity>> {
    let families: Vec<DrumFamily> = names.iter().map(|n| drum_family(n)).collect();
    let toms: Vec<usize> = (0..names.len()).filter(|&i| families[i] == DrumFamily::Tom).collect();
    let asked = |(i, name): (usize, &&str)| {
        let family = families[i];
        let pin = pinnable_sound(family, name).filter(|&at| table.sounds[at].is_some());
        let at = pin.or_else(|| {
            let slot = preferred_slot(family, name, toms.first() == Some(&i), toms.last() == Some(&i))?;
            DRUM_SOUND_DEFAULTS.iter().position(|d| d.family == family && d.slot == Some(slot))
        })?;
        let (set, sound) = table.sounds[at].filter(|_| table.sounds[at] != DRUM_SOUND_DEFAULTS[at].default)?;
        Some(SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: CustomIndex::new(0) })
    };
    names.iter().enumerate().map(asked).collect()
}

/// The osu! hitsound a drum-map row's lane key names (`Skin|drum-hitnormal`, `Skin|soft-hitclap2`,
/// `BeatmapFile|normal-hitfinish3.wav`), if it names one.
pub fn osu_lane_of_key(key: &str) -> Option<SampleIdentity> {
    if let Some(file) = key.strip_prefix("BeatmapFile|") {
        return crate::rules::read_sample_file_name(file).filter(|id| matches!(id, SampleIdentity::Standard { sound: Sound::Hit(_), .. }));
    }
    let name = key.strip_prefix("Skin|")?;
    let digits = name.trim_start_matches(|c: char| !c.is_ascii_digit());
    let (set, sound) = parse_osu_sound(&name[..name.len() - digits.len()])?;
    let index = if digits.is_empty() { 0 } else { digits.parse().ok()? };
    Some(SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: CustomIndex::new(index) })
}

/// The lane key a saved drum map row gets for `lane` (`Skin|drum-hitnormal`, `Skin|soft-hitclap2`),
/// the same key a fresh difficulty gives its osu! hitsound lane.
pub(crate) fn osu_lane_key(lane: &SampleIdentity) -> Option<String> {
    let SampleIdentity::Standard { set, sound: Sound::Hit(sound), index } = lane else { return None };
    let suffix = if index.get() == 0 { String::new() } else { index.get().to_string() };
    Some(format!("Skin|{}{suffix}", osu_sound_name((*set, *sound))))
}

/// Puts the rows of a saved drum map (no difficulty, no notes) on the user's default osu!
/// hitsounds: with `replace` every row, else only the rows with no lane or a `vst-drum-*` lane.
/// The number of rows whose lane changed.
pub fn apply_drum_sound_defaults(map: &mut crate::drums::DrumMap, replace: bool, table: &DrumSoundTable) -> usize {
    reassign_rows(map, table, |lane| replace || lane.is_none_or(is_vst_drum_key))
}

/// [`apply_drum_sound_defaults`] on the drum map of a difficulty that is not open: its notes can't
/// move, so a row on a `vst-drum-*` lane is left for that difficulty's next open (which puts it
/// and its notes on the default). With `replace` every other row, else only the rows without a lane.
pub fn apply_drum_sound_defaults_to_closed_difficulty(map: &mut crate::drums::DrumMap, replace: bool, table: &DrumSoundTable) -> usize {
    reassign_rows(map, table, |lane| match lane {
        None => true,
        Some(key) => replace && !is_vst_drum_key(key),
    })
}

fn is_vst_drum_key(key: &str) -> bool {
    key.strip_prefix("BeatmapFile|").is_some_and(|file| file.starts_with("vst-drum-"))
}

/// Puts the rows whose lane `pick` names on their default osu! hitsounds; the other rows keep
/// theirs, and their hitsounds are never given out. The number of rows whose lane changed.
fn reassign_rows(map: &mut crate::drums::DrumMap, table: &DrumSoundTable, pick: impl Fn(Option<&str>) -> bool) -> usize {
    let moving: Vec<usize> = (0..map.rows.len()).filter(|&i| pick(map.rows[i].lane.as_deref())).collect();
    let taken: std::collections::HashSet<SampleIdentity> =
        map.rows.iter().enumerate().filter(|(i, _)| !moving.contains(i)).filter_map(|(_, row)| row.lane.as_deref().and_then(osu_lane_of_key)).collect();
    let lanes = crate::drums::default_lanes_for_rows(map, &moving, &taken, table);
    let mut changed = 0;
    for (&i, lane) in moving.iter().zip(&lanes) {
        let key = osu_lane_key(lane);
        if key.is_some() && map.rows[i].lane != key {
            map.rows[i].lane = key;
            changed += 1;
        }
    }
    changed
}

/// The drum sound defaults API, reached through the re-exported [`DrumFamily`] (`drums.rs`
/// re-exports a fixed list).
impl DrumFamily {
    /// [`DRUM_SOUND_DEFAULTS`].
    pub const SOUND_DEFAULTS: &'static [DrumSoundDefault] = &DRUM_SOUND_DEFAULTS;
    /// [`OSU_DRUM_SOUNDS`].
    pub const OSU_SOUNDS: &'static [(SampleSet, Hitsound)] = &OSU_DRUM_SOUNDS;
    /// [`AUTOMATIC`].
    pub const AUTOMATIC: &'static str = AUTOMATIC;

    /// [`DrumSoundTable::with_choices`].
    pub fn sound_table(choices: &std::collections::BTreeMap<String, String>) -> DrumSoundTable {
        DrumSoundTable::with_choices(choices)
    }
    /// [`osu_sound_name`].
    pub fn osu_sound_name(sound: (SampleSet, Hitsound)) -> String {
        osu_sound_name(sound)
    }
    /// [`is_valid_drum_sound_choice`].
    pub fn is_valid_sound_choice(id: &str, value: &str) -> bool {
        is_valid_drum_sound_choice(id, value)
    }
    /// [`default_osu_lanes_with`].
    pub fn osu_lanes_with(names: &[&str], taken: &std::collections::HashSet<SampleIdentity>, table: &DrumSoundTable) -> Vec<SampleIdentity> {
        default_osu_lanes_with(names, taken, table)
    }
    /// [`apply_drum_sound_defaults`].
    pub fn apply_sound_defaults(map: &mut crate::drums::DrumMap, replace: bool, table: &DrumSoundTable) -> usize {
        apply_drum_sound_defaults(map, replace, table)
    }
    /// [`osu_lane_of_key`].
    pub fn osu_lane_of_key(key: &str) -> Option<SampleIdentity> {
        osu_lane_of_key(key)
    }
    /// [`apply_drum_sound_defaults_to_closed_difficulty`].
    pub fn apply_sound_defaults_to_closed_difficulty(map: &mut crate::drums::DrumMap, replace: bool, table: &DrumSoundTable) -> usize {
        apply_drum_sound_defaults_to_closed_difficulty(map, replace, table)
    }
}

/// Selects the closest bundled drum kit articulation table for a VST3 plugin name.
pub fn match_instrument_kit(plugin_name: &str) -> (&'static str, Vec<Articulation>) {
    let lower = plugin_name.to_ascii_lowercase();
    if lower.contains("p5") || lower.contains("periphery v") || lower.contains("periphery 5") || lower.contains("halpern") {
        ("GGD P5", ggd_p5())
    } else if lower.contains("garstka") {
        ("GGD Matt Garstka", ggd_matt_garstka())
    } else if lower.contains("invasion") || lower.contains("p4") || lower.contains("ggd") || lower.contains("getgood") || lower.contains("okw") {
        ("GGD Invasion", ggd_invasion())
    } else {
        ("General MIDI", general_midi_kit())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drums::drum_map_from_kit;
    use crate::test_hits::std as lane;
    use std::collections::HashSet;

    #[test]
    fn the_owners_table_on_a_small_kit() {
        let names = ["Kick", "Snare", "Tom 1", "Tom 2", "Tom 3", "Tom 4", "Hi-Hat", "Closed Hi-Hat", "Crash", "Crash 2", "Ride", "China", "Cowbell"];
        let got = default_osu_lanes_with(&names, &HashSet::new(), &DrumSoundTable::default());
        use Hitsound::{Clap, Finish, Whistle};
        use SampleSet::{Drum, Soft};
        let (n, normal) = (Hitsound::Normal, SampleSet::Normal);
        let want = [
            lane(Drum, n, 0),
            lane(Soft, Clap, 0),
            lane(Drum, Clap, 0),
            lane(Drum, Clap, 2),
            lane(Drum, Finish, 2),
            lane(Drum, Finish, 0),
            lane(Soft, n, 0),
            lane(Drum, Whistle, 0),
            lane(Soft, Finish, 0),
            lane(normal, Finish, 0),
            lane(Soft, Finish, 2),
            lane(normal, Finish, 2),
            lane(normal, Whistle, 0),
        ];
        assert_eq!(got, want);
        // A hitsound another row plays is never given out.
        let taken = HashSet::from([lane(Drum, n, 0)]);
        assert_eq!(default_osu_lanes_with(&["Kick"], &taken, &DrumSoundTable::default()), [lane(Drum, n, 2)]);
    }

    fn choices(pairs: &[(&str, &str)]) -> std::collections::BTreeMap<String, String> {
        pairs.iter().map(|(k, v)| ((*k).to_string(), (*v).to_string())).collect()
    }

    #[test]
    fn pinned_articulations_keep_the_family_even_when_the_first_slot_is_taken() {
        let table = DrumSoundTable::with_choices(&choices(&[("ride", "soft-hitwhistle"), ("ride-bell", "soft-hitwhistle"), ("china", "soft-hitfinish")]));
        let got = default_osu_lanes_with(&["Ride Bow", "Ride Bell", "Ride Crash", "Crash Left", "China"], &HashSet::new(), &table);
        for (i, index) in [0, 2, 3].into_iter().enumerate() {
            assert_eq!(got[i], lane(SampleSet::Soft, Hitsound::Whistle, index));
        }
        assert_eq!(got[4], lane(SampleSet::Soft, Hitsound::Finish, 2));
    }

    #[test]
    fn the_users_defaults_change_what_rows_get() {
        let names = ["Kick", "Snare", "Ride", "China"];
        let table = DrumSoundTable::with_choices(&choices(&[("kick", "normal-hitnormal"), ("ride", "drum-hitwhistle")]));
        let got = default_osu_lanes_with(&names, &HashSet::new(), &table);
        assert_eq!(got[0], lane(SampleSet::Normal, Hitsound::Normal, 0), "the Kick takes the user's sound");
        assert_eq!(got[1], lane(SampleSet::Soft, Hitsound::Clap, 0), "the Snare keeps the owner's sound");
        assert_eq!(got[2], lane(SampleSet::Drum, Hitsound::Whistle, 0), "a pinned Ride takes its own sound");
        assert_eq!(got[3], lane(SampleSet::Soft, Hitsound::Finish, 0), "an automatic China follows the cymbal slots");
        // Unknown ids and values change nothing; a family slot cannot be automatic.
        let junk = DrumSoundTable::with_choices(&choices(&[("kick", AUTOMATIC), ("nope", "drum-hitclap"), ("snare", "drum-sliderslide")]));
        assert_eq!(junk, DrumSoundTable::default());
        assert!(is_valid_drum_sound_choice("ride", AUTOMATIC) && !is_valid_drum_sound_choice("kick", AUTOMATIC));
        assert_eq!(junk.sound("kick"), Some((SampleSet::Drum, Hitsound::Normal)));
    }

    fn row(name: &str, lane: Option<&str>) -> crate::drums::DrumRow {
        crate::drums::DrumRow {
            id: format!("id-{name}"),
            name: name.into(),
            lane: lane.map(str::to_string),
            slot: None,
            midi_note: Some(36),
            choke_group: None,
            input_note: None,
            midi_channel: None,
            strength: None,
            input_velocity: None,
            snap_divisor: None,
            muted: false,
            piece: None,
            kind: crate::drums::DrumKind::from_name(name),
            color: None,
        }
    }

    /// The user's own kick sound, and a saved map: a chosen Kick, a Snare without a lane and a Tom
    /// on a `vst-drum-*` file.
    fn kick_choice_and_saved_map() -> (DrumSoundTable, crate::drums::DrumMap) {
        let table = DrumSoundTable::with_choices(&choices(&[("kick", "normal-hitnormal")]));
        let map = crate::drums::DrumMap {
            id: "m".into(),
            name: "Saved".into(),
            rows: vec![row("Kick", Some("Skin|soft-hitwhistle")), row("Snare", None), row("Tom 1", Some("BeatmapFile|vst-drum-033-tom.wav"))],
            audio: Vec::new(),
        };
        (table, map)
    }

    #[test]
    fn apply_keeps_chosen_rows_unless_replace_is_on() {
        let (table, map) = kick_choice_and_saved_map();
        let mut off = map.clone();
        assert_eq!(apply_drum_sound_defaults(&mut off, false, &table), 2);
        let lanes = |m: &crate::drums::DrumMap| m.rows.iter().map(|r| r.lane.clone().unwrap_or_default()).collect::<Vec<_>>();
        assert_eq!(lanes(&off), ["Skin|soft-hitwhistle", "Skin|soft-hitclap", "Skin|drum-hitclap"], "the user's Kick row is kept");
        let mut on = map;
        assert_eq!(apply_drum_sound_defaults(&mut on, true, &table), 3);
        assert_eq!(lanes(&on), ["Skin|normal-hitnormal", "Skin|soft-hitclap", "Skin|drum-hitclap"], "Replace overwrites it");
        // A kept row's hitsound is never given out again.
        let mut kept = crate::drums::DrumMap { rows: vec![row("Snare", Some("Skin|normal-hitnormal")), row("Kick", None)], ..on };
        apply_drum_sound_defaults(&mut kept, false, &table);
        assert_eq!(kept.rows[1].lane.as_deref(), Some("Skin|normal-hitnormal2"));
        assert_eq!(osu_lane_of_key("BeatmapFile|soft-hitclap3.wav"), Some(lane(SampleSet::Soft, Hitsound::Clap, 3)));
        assert_eq!(osu_lane_of_key("BeatmapFile|kick.wav"), None);
    }

    /// R-DRUM-DEFAULTS-FOLLOWUP: a closed difficulty's `vst-drum-*` row waits for its next open
    /// (its notes move then); Replace off fills only rows without a lane.
    #[test]
    fn a_closed_difficulty_keeps_its_vst_drum_rows() {
        let (table, map) = kick_choice_and_saved_map();
        let lanes = |m: &crate::drums::DrumMap| m.rows.iter().map(|r| r.lane.clone().unwrap_or_default()).collect::<Vec<_>>();
        let mut off = map.clone();
        assert_eq!(apply_drum_sound_defaults_to_closed_difficulty(&mut off, false, &table), 1);
        assert_eq!(lanes(&off), ["Skin|soft-hitwhistle", "Skin|soft-hitclap", "BeatmapFile|vst-drum-033-tom.wav"]);
        let mut on = map;
        assert_eq!(apply_drum_sound_defaults_to_closed_difficulty(&mut on, true, &table), 2);
        assert_eq!(lanes(&on), ["Skin|normal-hitnormal", "Skin|soft-hitclap", "BeatmapFile|vst-drum-033-tom.wav"]);
    }

    #[test]
    fn every_built_in_instrument_kit_gets_the_owners_sounds() {
        for &name in INSTRUMENT_KIT_PRESETS {
            for chokes in [false, true] {
                let mut n = 0;
                let map = drum_map_from_kit(name, &instrument_kit_by_name(name).unwrap(), chokes, &mut || {
                    n += 1;
                    format!("id-{n}")
                });
                let names: Vec<&str> = map.rows.iter().map(|r| r.name.as_str()).collect();
                let lanes = default_osu_lanes_with(&names, &HashSet::new(), &DrumSoundTable::default());
                assert_eq!(lanes.iter().collect::<HashSet<_>>().len(), lanes.len(), "{name}: every row has its own hitsound");
                let first = |family: DrumFamily| names.iter().position(|n| drum_family(n) == family).map(|i| lanes[i].clone());
                assert_eq!(first(DrumFamily::Kick), Some(lane(SampleSet::Drum, Hitsound::Normal, 0)), "{name}: kick");
                let snare = names.iter().position(|n| n.eq_ignore_ascii_case("snare")).unwrap();
                assert_eq!(lanes[snare], lane(SampleSet::Soft, Hitsound::Clap, 0), "{name}: snare");
                assert_eq!(first(DrumFamily::Tom), Some(lane(SampleSet::Drum, Hitsound::Clap, 0)), "{name}: first tom");
                let last_tom = names.iter().rposition(|n| drum_family(n) == DrumFamily::Tom).unwrap();
                assert_eq!(lanes[last_tom], lane(SampleSet::Drum, Hitsound::Finish, 0), "{name}: floor tom");
                let crash = names.iter().position(|n| n.to_ascii_lowercase().contains("crash")).unwrap();
                assert_eq!(lanes[crash], lane(SampleSet::Soft, Hitsound::Finish, 0), "{name}: crash");
                for (row, lane_got) in names.iter().zip(&lanes) {
                    let family = drum_family(row);
                    let sounds = DRUM_FAMILY_SOUNDS.iter().find(|(f, _)| *f == family).unwrap().1;
                    let SampleIdentity::Standard { set, sound: Sound::Hit(sound), .. } = lane_got else { panic!("{row}: not an osu! hitsound") };
                    assert!(sounds.contains(&(*set, *sound)), "{name}: {row} left its family");
                }
            }
        }
    }

    #[test]
    fn hi_hats_and_cross_sticks_get_the_sounds_of_their_family() {
        let alone = |name: &str| default_osu_lanes_with(&[name], &HashSet::new(), &DrumSoundTable::default()).remove(0);
        let got = ["Tight Tip", "Closed Edge", "Cross Stick", "Reverse Crash"].map(|name| (name, drum_family(name), alone(name)));
        let want = [
            ("Tight Tip", DrumFamily::HiHat, lane(SampleSet::Drum, Hitsound::Whistle, 0)),
            ("Closed Edge", DrumFamily::HiHat, lane(SampleSet::Drum, Hitsound::Whistle, 0)),
            ("Cross Stick", DrumFamily::Snare, lane(SampleSet::Soft, Hitsound::Clap, 0)),
            ("Reverse Crash", DrumFamily::Cymbal, lane(SampleSet::Soft, Hitsound::Finish, 0)),
        ];
        assert_eq!(got, want);
    }
}

//! Bundled drum instrument kit articulation tables (GGD P5, Matt Garstka, Invasion, GM)
//! and `.nka` export parser for [`crate::drums`].

use crate::drums::{Articulation, DrumFileRefusal};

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

/// GGD Matt Garstka Signature Drums, mapping preset "GGD", as the instrument's Mappings page shows it.
pub fn ggd_matt_garstka() -> Vec<Articulation> {
    let a = |group: &str, item: &str, note: Option<u8>| Articulation { group: group.into(), item: item.into(), note };
    vec![
        a("KICK", "Hit", Some(36)),
        a("SNARE", "Hit", Some(37)),
        a("SNARE", "Flam", Some(38)),
        a("SNARE", "Wires Off", Some(41)),
        a("SNARE", "Ruff", Some(39)),
        a("SNARE", "Sidestick", Some(40)),
        a("TOMS", "Rack Tom 1: Hit", Some(42)),
        a("TOMS", "Rack Tom 2: Hit", Some(45)),
        a("TOMS", "Floor Tom 1: Hit", Some(43)),
        a("TOMS", "Floor Tom 2: Hit", Some(46)),
        a("AUX", "Stick Click", None),
        a("HATS", "Tip Tight", Some(48)),
        a("HATS", "Edge Tight", Some(54)),
        a("HATS", "Tip Closed", Some(49)),
        a("HATS", "Edge Closed", None),
        a("HATS", "Open 1", Some(52)),
        a("HATS", "Open 2", Some(53)),
        a("HATS", "Open 3", Some(57)),
        a("HATS", "Pedal", Some(55)),
        a("HATS", "Pedal Ching", None),
        a("HATS", "CC", None),
        a("RIDE", "Bell", Some(74)),
        a("RIDE", "Ride", Some(73)),
        a("CHINA", "Hit", Some(71)),
        a("CHINA", "Choke", Some(72)),
        a("CRASHES", "Main Crash L: Hit", Some(58)),
        a("CRASHES", "Main Crash L: Choke", Some(59)),
        a("CRASHES", "Wide Crash L: Hit", None),
        a("CRASHES", "Wide Crash L: Choke", None),
        a("CRASHES", "Main Crash R: Hit", Some(61)),
        a("CRASHES", "Main Crash R: Choke", Some(62)),
        a("SPLASHES", "Splash L: Hit", Some(77)),
        a("SPLASHES", "Splash L: Choke", Some(83)),
        a("SPLASHES", "Splash C: Hit", None),
        a("SPLASHES", "Splash C: Choke", None),
        a("MINI HATS", "Hit", None),
        a("STACK", "Hit", None),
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

//! Bundled drum instrument kit articulation tables (GGD P5, Matt Garstka, Invasion, GM)
//! and `.nka` export parser for [`crate::drums`].

use crate::drums::{Articulation, DrumFileRefusal};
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
    let lower = name.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| lower.contains(w));
    let word = |w: &str| lower.split(|c: char| !c.is_ascii_alphanumeric()).any(|x| x == w);
    if has(&["kick", "bass drum"]) || word("bd") {
        DrumFamily::Kick
    } else if has(&["crash", "ride", "china", "splash", "stack", "cymbal"]) || word("bell") {
        DrumFamily::Cymbal
    } else if has(&["hat", "pedal", "tip tight", "edge tight", "tip closed", "edge closed"]) || lower.starts_with("open") || word("hh") || word("cc") {
        DrumFamily::HiHat
    } else if word("tom") || word("toms") {
        DrumFamily::Tom
    } else if has(&["snare", "sidestick", "side stick", "rim", "flam", "ruff", "wires", "stick click"]) {
        DrumFamily::Snare
    } else {
        DrumFamily::Other
    }
}

/// The slot (into the family's [`DRUM_FAMILY_SOUNDS`]) a row asks for on custom index 0, if any.
/// `first_tom`/`last_tom` say where the row stands among the kit's toms.
fn preferred_slot(family: DrumFamily, name: &str, first_tom: bool, last_tom: bool) -> Option<usize> {
    let lower = name.to_ascii_lowercase();
    match family {
        DrumFamily::Kick => Some(0),
        // A sidestick or flam before the snare itself never takes soft-hitclap from it.
        DrumFamily::Snare => lower.contains("snare").then_some(0),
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
/// `taken` (another row's) is never given out.
pub fn default_osu_lanes(names: &[&str], taken: &std::collections::HashSet<SampleIdentity>) -> Vec<SampleIdentity> {
    let target = |(set, sound): (SampleSet, Hitsound), index: u32| SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: CustomIndex::new(index) };
    let families: Vec<DrumFamily> = names.iter().map(|n| drum_family(n)).collect();
    let toms: Vec<usize> = (0..names.len()).filter(|&i| families[i] == DrumFamily::Tom).collect();
    let mut used = taken.clone();
    let mut out: Vec<Option<SampleIdentity>> = vec![None; names.len()];
    for (i, name) in names.iter().enumerate() {
        let slots = DRUM_FAMILY_SOUNDS.iter().find(|(f, _)| *f == families[i]).map_or(&[][..], |(_, s)| *s);
        let wanted = preferred_slot(families[i], name, toms.first() == Some(&i), toms.last() == Some(&i));
        if let Some(lane) = wanted.and_then(|slot| slots.get(slot)).map(|&s| target(s, 0)).filter(|lane| !used.contains(lane)) {
            used.insert(lane.clone());
            out[i] = Some(lane);
        }
    }
    for i in 0..names.len() {
        if out[i].is_some() {
            continue;
        }
        let slots = DRUM_FAMILY_SOUNDS.iter().find(|(f, _)| *f == families[i]).map_or(&[][..], |(_, s)| *s);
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
    use std::collections::HashSet;

    fn lane(set: SampleSet, sound: Hitsound, index: u32) -> SampleIdentity {
        SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: CustomIndex::new(index) }
    }

    #[test]
    fn the_owners_table_on_a_small_kit() {
        let names = ["Kick", "Snare", "Tom 1", "Tom 2", "Tom 3", "Tom 4", "Hi-Hat", "Closed Hi-Hat", "Crash", "Crash 2", "Ride", "China", "Cowbell"];
        let got = default_osu_lanes(&names, &HashSet::new());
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
        assert_eq!(default_osu_lanes(&["Kick"], &taken), [lane(Drum, n, 2)]);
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
                let lanes = default_osu_lanes(&names, &HashSet::new());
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
}

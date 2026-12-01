//! Lane headers (MAP.md W1-3): how a lane is named and which sample-set folder it sits in, ported
//! from `ui/src/editor/lanes.js` (`laneSound`, `groupedLaneRows`) and `editor/helpers.js`
//! (`mixSampleName`, `laneSounds`, `sampleFolderNames`).

/// A lane's name in its header and its tag: "Clap 2" in "Soft", "Normal" in "Soft · skin", a map
/// file under "File", one of dawsu!'s mixes under "Mix".
#[derive(Clone, Debug, PartialEq)]
pub struct LaneSound {
    pub name: String,
    pub set: String,
}

/// `laneSound`: `group` is the lane's sample set word, `index` its custom index (0 is the skin's
/// sample), `family` the index-0 name of its sound (`soft-hitclap`). File lanes have none of them.
pub fn lane_sound(name: &str, group: Option<&str>, index: Option<u32>, family: Option<&str>) -> LaneSound {
    let Some(group) = group else {
        return match mix_sample_name(name) {
            Some(mix) => LaneSound { name: mix, set: "Mix".into() },
            None => LaneSound { name: name.into(), set: "File".into() },
        };
    };
    let set = capitalise(group) + if index == Some(0) { " · skin" } else { "" };
    let sound = family.map(|f| f.split_once('-').map_or(f, |(_, sound)| sound)).and_then(sound_word);
    match sound {
        Some(sound) => LaneSound { name: sound.to_string() + &index.filter(|&i| i > 1).map(|i| format!(" {i}")).unwrap_or_default(), set },
        None => LaneSound { name: name.into(), set },
    }
}

/// `laneSounds`: the sound part of a lane name, as a header reads it.
fn sound_word(sound: &str) -> Option<&'static str> {
    Some(match sound {
        "hitnormal" => "Normal",
        "hitwhistle" => "Whistle",
        "hitfinish" => "Finish",
        "hitclap" => "Clap",
        "sliderslide" => "Slide",
        "sliderwhistle" => "Slide whistle",
        "slidertick" => "Tick",
        _ => return None,
    })
}

/// `mixSampleName`: dawsu!'s mixed samples are named by a 64-character hash; "Mix" and its first 6
/// digits read better ("Mix 0a1b2c", "Mix abcdef · 2"). `None` for any other file. Matches
/// `/^dawsu-mix-([0-9a-f]{6})[0-9a-f]*(?:-(\d+))?\.\w+$/i`.
pub fn mix_sample_name(file: &str) -> Option<String> {
    let rest = file.get(..10).filter(|p| p.eq_ignore_ascii_case("dawsu-mix-")).map(|_| &file[10..])?;
    let (stem, ext) = rest.rsplit_once('.')?;
    if ext.is_empty() || !ext.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return None;
    }
    let hex_end = stem.bytes().position(|b| !b.is_ascii_hexdigit()).unwrap_or(stem.len());
    let (hex, tail) = stem.split_at(hex_end);
    if hex.len() < 6 {
        return None;
    }
    let number = match tail.strip_prefix('-') {
        None if tail.is_empty() => None,
        Some(n) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => Some(n),
        _ => return None,
    };
    Some(format!("Mix {}", &hex[..6]) + &number.map(|n| format!(" · {n}")).unwrap_or_default())
}

fn capitalise(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// `sampleFolderNames`.
pub fn folder_name(group: &str) -> &str {
    match group {
        "normal" => "Normal set",
        "soft" => "Soft set",
        "drum" => "Drum set",
        other => other,
    }
}

/// One header row: a sample-set folder with its lane count, or a lane (an index into the rows).
#[derive(Clone, Debug, PartialEq)]
pub enum HeaderRow {
    Folder { group: String, count: usize },
    Lane(usize),
    /// The Drums view's drum with no lane: its name, and its row in Drum Map Setup.
    Drum { name: String, index: Option<usize> },
}

/// `groupedLaneRows` without folding: each folder in `folder_order` that has lanes, followed by its
/// lanes, then the lanes in no folder (map files).
pub fn header_rows(groups: &[Option<&str>], folder_order: &[&str]) -> Vec<HeaderRow> {
    let mut rows = Vec::new();
    for &folder in folder_order {
        let lanes: Vec<usize> = (0..groups.len()).filter(|&i| groups[i] == Some(folder)).collect();
        if lanes.is_empty() {
            continue;
        }
        rows.push(HeaderRow::Folder { group: folder.to_string(), count: lanes.len() });
        rows.extend(lanes.into_iter().map(HeaderRow::Lane));
    }
    rows.extend((0..groups.len()).filter(|&i| groups[i].is_none_or(|g| !folder_order.contains(&g))).map(HeaderRow::Lane));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Recorded from the original: `laneSound` in ui/src/editor/lanes.js, run with Node on
    /// scene-shaped lanes (2026-11-29): ((name, group, index, family), (header name, tag)).
    #[test]
    fn lane_sound_matches_the_js() {
        for ((name, group, index, family), (want_name, want_set)) in CASES {
            let got = lane_sound(name, group, index, family);
            assert_eq!((got.name.as_str(), got.set.as_str()), (want_name, want_set), "{name}");
        }
    }

    #[test]
    fn mix_names_follow_the_js_pattern() {
        assert_eq!(mix_sample_name("DAWSU-MIX-ABCDEF.wav").as_deref(), Some("Mix ABCDEF"));
        assert_eq!(mix_sample_name("dawsu-mix-abcde.wav"), None, "fewer than 6 hex digits");
        assert_eq!(mix_sample_name("dawsu-mix-abcdef-x.wav"), None);
        assert_eq!(mix_sample_name("dawsu-mix-abcdef"), None, "no extension");
        assert_eq!(mix_sample_name("kick.wav"), None);
    }

    #[test]
    fn folders_come_in_order_with_their_lanes_then_the_loose_files() {
        let groups = [Some("drum"), None, Some("soft"), Some("soft")];
        assert_eq!(
            header_rows(&groups, &["normal", "soft", "drum"]),
            [
                HeaderRow::Folder { group: "soft".into(), count: 2 },
                HeaderRow::Lane(2),
                HeaderRow::Lane(3),
                HeaderRow::Folder { group: "drum".into(), count: 1 },
                HeaderRow::Lane(0),
                HeaderRow::Lane(1),
            ]
        );
    }

    /// (name, group, index, family) of a scene lane.
    type Lane = (&'static str, Option<&'static str>, Option<u32>, Option<&'static str>);
    const CASES: [(Lane, (&str, &str)); 13] = [(("soft-hitnormal", Some("soft"), Some(0), Some("soft-hitnormal")), ("Normal", "Soft · skin")), (("soft-hitnormal", Some("soft"), Some(1), Some("soft-hitnormal")), ("Normal", "Soft")), (("soft-hitclap2", Some("soft"), Some(2), Some("soft-hitclap")), ("Clap 2", "Soft")), (("drum-hitnormal", Some("drum"), Some(0), Some("drum-hitnormal")), ("Normal", "Drum · skin")), (("normal-hitwhistle3", Some("normal"), Some(3), Some("normal-hitwhistle")), ("Whistle 3", "Normal")), (("drum-hitfinish", Some("drum"), Some(1), Some("drum-hitfinish")), ("Finish", "Drum")), (("soft-sliderslide", Some("soft"), Some(0), Some("soft-sliderslide")), ("Slide", "Soft · skin")), (("normal-sliderwhistle2", Some("normal"), Some(2), Some("normal-sliderwhistle")), ("Slide whistle 2", "Normal")), (("drum-slidertick", Some("drum"), Some(0), Some("drum-slidertick")), ("Tick", "Drum · skin")), (("soft-hitclap12", Some("soft"), Some(12), Some("soft-hitclap")), ("Clap 12", "Soft")), (("kick.wav", None, None, None), ("kick.wav", "File")), (("dawsu-mix-0a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f9.wav", None, None, None), ("Mix 0a1b2c", "Mix")), (("dawsu-mix-abcdef00112233445566778899aabbccddeeff00112233445566778899aabb-2.ogg", None, None, None), ("Mix abcdef · 2", "Mix"))];
}

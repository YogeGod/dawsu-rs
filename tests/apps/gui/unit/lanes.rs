use super::*;

/// Recorded from the original: `laneSound` in ui/src/editor/lanes.js, run with Node on
/// scene-shaped lanes (2026-11-29): ((name, group, index, family), (header name, tag, icon)).
#[test]
fn lane_sound_matches_the_js() {
    for ((name, group, index, family), (want_name, want_set, want_icon)) in CASES {
        let got = lane_sound(name, group, index, family);
        assert_eq!((got.name.as_str(), got.set.as_str(), got.icon), (want_name, want_set, want_icon), "{name}");
    }
    // Unknown family in a known set falls back to the File icon.
    let unknown = lane_sound("soft-custom", Some("soft"), Some(1), Some("soft-unknown"));
    assert_eq!(unknown, LaneSound { name: "soft-custom".into(), set: "Soft".into(), icon: LaneIcon::File });
}

#[test]
fn folders_loose_files_and_folded_lanes_all_keep_their_place() {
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

    // The lanes outside the kit.
    let (mut header, mut rows) = (vec![HeaderRow::Lane(0)], vec!["skin"]);
    append_other_lanes(&mut header, &mut rows, Vec::new(), false);
    assert_eq!(header, [HeaderRow::Lane(0)]);
    append_other_lanes(&mut header, &mut rows, vec!["index 2", "file"], false);
    assert_eq!(header, [HeaderRow::Lane(0), HeaderRow::Divider, HeaderRow::Lane(1), HeaderRow::Lane(2)]);
    let (mut header, mut rows) = (vec![HeaderRow::Lane(0)], vec!["kick"]);
    let others = append_other_lanes(&mut header, &mut rows, vec!["index 2", "file"], true);
    assert_eq!((header.len(), rows.len(), others), (2, 3, OtherLanes { count: 2, folded: true }), "folded lanes keep their hits and lose their rows");
    assert_eq!(rows, ["kick", "index 2", "file"]);
}

/// (name, group, index, family) of a scene lane.
type Lane = (&'static str, Option<&'static str>, Option<u32>, Option<&'static str>);
const CASES: [(Lane, (&str, &str, LaneIcon)); 13] = [
    (("soft-hitnormal", Some("soft"), Some(0), Some("soft-hitnormal")), ("Normal", "Soft · skin", LaneIcon::Normal)),
    (("soft-hitnormal", Some("soft"), Some(1), Some("soft-hitnormal")), ("Normal", "Soft", LaneIcon::Normal)),
    (("soft-hitclap2", Some("soft"), Some(2), Some("soft-hitclap")), ("Clap 2", "Soft", LaneIcon::Clap)),
    (("drum-hitnormal", Some("drum"), Some(0), Some("drum-hitnormal")), ("Normal", "Drum · skin", LaneIcon::Normal)),
    (("normal-hitwhistle3", Some("normal"), Some(3), Some("normal-hitwhistle")), ("Whistle 3", "Normal", LaneIcon::Whistle)),
    (("drum-hitfinish", Some("drum"), Some(1), Some("drum-hitfinish")), ("Finish", "Drum", LaneIcon::Finish)),
    (("soft-sliderslide", Some("soft"), Some(0), Some("soft-sliderslide")), ("Slide", "Soft · skin", LaneIcon::Slide)),
    (("normal-sliderwhistle2", Some("normal"), Some(2), Some("normal-sliderwhistle")), ("Slide whistle 2", "Normal", LaneIcon::Whistle)),
    (("drum-slidertick", Some("drum"), Some(0), Some("drum-slidertick")), ("Tick", "Drum · skin", LaneIcon::Tick)),
    (("soft-hitclap12", Some("soft"), Some(12), Some("soft-hitclap")), ("Clap 12", "Soft", LaneIcon::Clap)),
    (("kick.wav", None, None, None), ("kick.wav", "File", LaneIcon::File)),
    (("dawsu-mix-0a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f9.wav", None, None, None), ("Mix 0a1b2c", "Mix", LaneIcon::File)),
    (("dawsu-mix-abcdef00112233445566778899aabbccddeeff00112233445566778899aabb-2.ogg", None, None, None), ("Mix abcdef · 2", "Mix", LaneIcon::File)),
];

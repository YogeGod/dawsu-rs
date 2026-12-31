use super::*;

/// Recorded from the original: `laneSound` in ui/src/editor/lanes.js, run with Node on
/// scene-shaped lanes (2026-11-29): ((name, group, index, family), (header name, tag, icon)).
#[test]
fn normal_slide_tick_and_file_are_not_additions() {
    for icon in [LaneIcon::Normal, LaneIcon::Slide, LaneIcon::Tick, LaneIcon::File] {
        assert!(!is_addition(icon), "{icon:?}");
    }
}

/// Every lane, its sample layers too, shows its kind in a tile that says what it does; the
/// layer's smaller tile sits in the gap between the lane number and its indented M.
#[test]
fn every_lane_and_layer_gets_an_icon_tile_that_explains_its_kind() {
    assert!(lane_tile_tip(LaneIcon::Normal).unwrap().starts_with("Normal: the base sound"));
    for icon in [LaneIcon::Whistle, LaneIcon::Finish, LaneIcon::Clap] {
        assert!(lane_tile_tip(icon).unwrap().starts_with("Addition (whistle / finish / clap)"), "{icon:?}");
    }
    for row_h in [16.0, 30.0, 48.0] {
        let (lane, layer) = (lane_tile_rect(0.0, 20.0, row_h, false), lane_tile_rect(0.0, 20.0, row_h, true));
        assert!(lane.left() >= 30.0 && lane.right() <= 62.0, "the lane tile sits between the number and M: {lane:?}");
        assert!(layer.left() >= 30.0 && layer.right() <= 54.0, "the layer tile sits between the number and its indented M: {layer:?}");
        assert!(layer.width() < lane.width() && layer.height() <= row_h, "a layer's tile is the smaller one");
    }
}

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
fn lane_caption_shows_distinct_sample_filename_outside_drum_view() {
    assert_eq!(lane_caption(Some("soft-hitclap.wav"), "Clap", false).as_deref(), Some("soft-hitclap.wav"));
    assert_eq!(lane_caption(Some("drum-hitnormal.wav"), "Normal", false).as_deref(), Some("drum-hitnormal.wav"));
    assert_eq!(lane_caption(None, "Normal", false), None, "skin sample has no file subtitle");
    assert_eq!(lane_caption(Some("   "), "Normal", false), None, "blank sample ignored");
    assert_eq!(lane_caption(Some("kick.wav"), "kick.wav", false), None, "file lane matching title omits duplicate caption");
    assert_eq!(lane_caption(Some("kick.wav"), "Big Kick", false).as_deref(), Some("kick.wav"), "renamed file lane shows its filename");
    assert_eq!(lane_caption(Some("dawsu-mix-0a1b2c.wav"), "Mix 0a1b2c", false).as_deref(), Some("dawsu-mix-0a1b2c.wav"));
    assert_eq!(lane_caption(Some("soft-hitclap.wav"), "Snare", true), None, "drum view omits sample subtitle");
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

#[test]
fn other_lanes_follow_a_divider_and_none_adds_no_divider() {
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

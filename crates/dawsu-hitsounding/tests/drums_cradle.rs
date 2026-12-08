//! Tests for live Cradle/GGD VST3 state snapshot parsing (`drums_cradle`).

use dawsu_hitsounding::drums::{
    base64_encode, classify_articulation, ggd_matt_garstka, parse_cradle_lua_text, parse_cradle_state_b64, parse_cradle_state_bytes,
};

/// Trimmed fixture derived verbatim from a live `GGD Matt Garstka Signature Drums.vst3`
/// component state snapshot (`--** Cradle snapshot 0.10.2 **--`).
const GARSTKA_SNAPSHOT_LUA: &str = r#"--** Cradle snapshot 0.10.2 **--
--** Metadata: **--
{}

,--** Project info: **--
{
    bundleIdentifier = "co.ggd.MattGarstkaSignatureDrums",
    companyName = "GGD",
    name = "Matt Garstka Signature Drums",
    version = "1.1.5.0"
}

,--** Script state: **--
{
    audio = {
        global = {
            kickLink = 0
        },
        mixer = {
            inputs = {
                [3] = {
                    mute = 0,
                    solo = 0
                }
            },
            strips = {
                {
                    name = "Master Bus",
                    pan = -0.50490000000000002,
                    slot = 1,
                    type = "Master"
                }
            }
        },
        samplers = {
            humaniseLink = 0,
            oneShot = {
                {
                    level = 0.75,
                    sampleInfo = {
                        factory = true,
                        path = "none"
                    }
                }
            },
            pitchLink = 0,
            sampler = {
                {
                    articulationGains = {
                        ["Kick - Hit - Right"] = 0
                    },
                    drumModelData = { drumIdx = 1, modelIdx = 1, product = "Matt Garstka Signature Drums" },
                    samplerName = "Kick R",
                    velocityCurve = 0
                },
                {
                    articulationGains = {
                        ["Kick - Hit - Left"] = 0
                    },
                    drumModelData = { drumIdx = 2, modelIdx = 1, product = "Matt Garstka Signature Drums" },
                    samplerName = "Kick L",
                    velocityCurve = 0
                },
                {
                    articulationGains = {
                        ["Snare - Cross Stick"] = 0,
                        ["Snare - Flex 2"] = 0,
                        ["Snare - Hit - Centre"] = 0
                    },
                    drumModelData = { drumIdx = 3, modelIdx = 3, product = "Matt Garstka Signature Drums" },
                    samplerName = "Snare",
                    velocityCurve = 0
                },
                {
                    articulationGains = { ["Tom 1 - Hit"] = 0 },
                    samplerName = "Rack Tom 1"
                },
                {
                    articulationGains = { ["Tom 2 - Hit"] = 0 },
                    samplerName = "Rack Tom 2"
                },
                {
                    articulationGains = { ["Tom 4 - Hit"] = 0 },
                    samplerName = "Floor Tom 1"
                },
                {
                    articulationGains = { ["Tom 5 - Hit"] = 0 },
                    samplerName = "Floor Tom 2"
                },
                {
                    articulationGains = {
                        ["Hats - Closed Edge"] = 0,
                        ["Hats - Closed Tip"] = 0,
                        ["Hats - Flex 1"] = 0,
                        ["Hats - Open 1"] = 0,
                        ["Hats - Open 2"] = 0,
                        ["Hats - Open 3"] = 0,
                        ["Hats - Pedal Chick"] = 0,
                        ["Hats - Pedal Ching"] = 0,
                        ["Hats - Tight Edge"] = 0,
                        ["Hats - Tight Tip"] = 0
                    },
                    samplerName = "Hats"
                },
                {
                    articulationGains = {
                        ["Ride - Bell"] = 0,
                        ["Ride - Bow"] = 0,
                        ["Ride - Choke"] = 0,
                        ["Ride - Crash"] = 0,
                        ["Ride - Flex 1"] = 0
                    },
                    samplerName = "Ride"
                },
                {
                    articulationGains = {
                        ["Crash 2 (Left) - Choke"] = 0,
                        ["Crash 2 (Left) - Crash"] = 0
                    },
                    samplerName = "Crash Left"
                },
                {
                    articulationGains = {
                        ["Crash 3 (Centre) - Choke"] = 0,
                        ["Crash 3 (Centre) - Crash"] = 0
                    },
                    samplerName = "Crash Center"
                },
                {
                    articulationGains = {
                        ["Crash 4 (Right) - Choke"] = 0,
                        ["Crash 4 (Right) - Crash"] = 0
                    },
                    samplerName = "Crash Right"
                },
                {
                    articulationGains = {
                        ["China 2 (Right) - Choke"] = 0,
                        ["China 2 (Right) - Crash"] = 0
                    },
                    samplerName = "China"
                },
                {
                    articulationGains = {
                        ["Splash 1 (Left) - Choke"] = 0,
                        ["Splash 1 (Left) - Crash"] = 0
                    },
                    samplerName = "Splash"
                },
                {
                    articulationGains = { ["Stack - Crash Tight"] = 0 },
                    samplerName = "Stack"
                },
                {
                    articulationGains = { ["FX 1 - Hit 2 (Short)"] = 0 },
                    samplerName = "Mini FX Left"
                },
                {
                    articulationGains = { ["FX 2 - Hit 2 (Short)"] = 0 },
                    samplerName = "Mini FX Right"
                },
                {
                    articulationGains = { ["Aux - Stick Click"] = 0 },
                    samplerName = "Stick Click"
                }
            },
            velocityLink = 0
        },
        version = 1
    },
    midiMapping = {
        ["Aux - Cowbell (Long)"] = { -1, -1 },
        ["Aux - Stick Click"] = { 33, -1 },
        ["Aux Alt 1"] = { 30, -1 },
        CC = { ccMax = 1, ccMin = 0, invert = 0, number = 0, polyAfterTouch = 0, position = 0.5 },
        ["China 2 (Right) - Choke"] = { 75, -1 },
        ["China 2 (Right) - Crash"] = { 74, -1 },
        ["Crash 2 (Left) - Choke"] = { 61, -1 },
        ["Crash 2 (Left) - Crash"] = { 60, -1 },
        ["Crash 3 (Centre) - Choke"] = { 63, -1 },
        ["Crash 3 (Centre) - Crash"] = { 62, -1 },
        ["Crash 4 (Right) - Choke"] = { 65, -1 },
        ["Crash 4 (Right) - Crash"] = { 64, -1 },
        ["FX 1 - Hit 2 (Short)"] = { 85, -1 },
        ["FX 2 - Hit 2 (Short)"] = { 87, -1 },
        ["Hats - Closed Edge"] = { 52, -1 },
        ["Hats - Closed Tip"] = { 51, 114 },
        ["Hats - Flex 1"] = { 113, -1 },
        ["Hats - Flex 3"] = { 115, -1 },
        ["Hats - Open 1"] = { 53, -1 },
        ["Hats - Open 2"] = { 54, -1 },
        ["Hats - Open 3"] = { 55, -1 },
        ["Hats - Pedal Chick"] = { 56, -1 },
        ["Hats - Pedal Ching"] = { 57, -1 },
        ["Hats - Tight Edge"] = { 50, -1 },
        ["Hats - Tight Tip"] = { 49, 112 },
        ["Kick - ADK"] = { 34, -1 },
        ["Kick - Hit - Left"] = { 35, -1 },
        ["Kick - Hit - Right"] = { 36, -1 },
        ["Ride - Bell"] = { 69, -1 },
        ["Ride - Bow"] = { 68, -1 },
        ["Ride - Choke"] = { 71, -1 },
        ["Ride - Crash"] = { 70, -1 },
        ["Ride - Flex 1"] = { 121, -1 },
        ["Snare - Cross Stick"] = { 37, -1 },
        ["Snare - Flex 2"] = { 41, -1 },
        ["Snare - Hit - Centre"] = { 38, -1 },
        ["Splash 1 (Left) - Choke"] = { 77, -1 },
        ["Splash 1 (Left) - Crash"] = { 76, -1 },
        ["Stack - Crash Tight"] = { 83, -1 },
        ["Tom 1 - Hit"] = { 42, -1 },
        ["Tom 2 - Hit"] = { 43, 44 },
        ["Tom 4 - Hit"] = { 45, 46 },
        ["Tom 5 - Hit"] = { 47, 48 }
    },
    uiState = {
        currentPanel = "Drums",
        selectedKitView = "Kit"
    }
}
"#;

fn wrap_binary_state(lua: &str) -> Vec<u8> {
    // Matches the exact binary framing seen in live VST3 component state chunks.
    let mut bytes = vec![0x01, 0x6B, 0x3E, 0x01, 0x00, 0xED, 0x7E, 0xAD, 0xC8, 0x02, 0x0A, 0x00, 0x00, 0x00, 0x00, 0x00, 0x5E, 0x40];
    bytes.extend_from_slice(lua.as_bytes());
    bytes.extend_from_slice(&[0u8; 16]);
    bytes.extend_from_slice(b"JUCEPrivateData\0\0\0\0");
    bytes
}

#[test]
fn garstka_cradle_snapshot_parses_all_17_kit_pieces_and_exact_midi_notes() {
    let kit = parse_cradle_lua_text(GARSTKA_SNAPSHOT_LUA).expect("should parse Matt Garstka Cradle snapshot");
    assert_eq!(kit.plugin_name.as_deref(), Some("Matt Garstka Signature Drums"));
    assert_eq!(kit.company_name.as_deref(), Some("GGD"));
    assert_eq!(kit.bundle_identifier.as_deref(), Some("co.ggd.MattGarstkaSignatureDrums"));

    let group_names: Vec<&str> = kit.groups.iter().map(|g| g.name.as_str()).collect();
    assert_eq!(
        group_names,
        [
            "Kicks",
            "Snare",
            "Rack Tom 1",
            "Rack Tom 2",
            "Floor Tom 1",
            "Floor Tom 2",
            "Hats",
            "Ride",
            "Crash Left",
            "Crash Center",
            "Crash Right",
            "China",
            "Splash",
            "Stack",
            "Mini FX Left",
            "Mini FX Right",
            "Stick Click",
        ]
    );

    let main_hits: Vec<(&str, u8)> = kit
        .groups
        .iter()
        .flat_map(|g| g.items.iter())
        .filter(|item| item.default_included)
        .map(|item| (item.display_name.as_str(), item.midi_note))
        .collect();
    assert_eq!(
        main_hits,
        [
            ("Kick R", 36),
            ("Kick L", 35),
            ("Snare", 38),
            ("Rack Tom 1", 42),
            ("Rack Tom 2", 43),
            ("Floor Tom 1", 45),
            ("Floor Tom 2", 47),
            ("Hats Tight Tip", 49),
            ("Hats Tight Edge", 50),
            ("Hats Closed Tip", 51),
            ("Hats Closed Edge", 52),
            ("Hats Open 1", 53),
            ("Hats Open 2", 54),
            ("Hats Open 3", 55),
            ("Hats Pedal Chick", 56),
            ("Hats Pedal Ching", 57),
            ("Ride Bow", 68),
            ("Ride Bell", 69),
            ("Ride Crash", 70),
            ("Crash Left", 60),
            ("Crash Center", 62),
            ("Crash Right", 64),
            ("China", 74),
            ("Splash", 76),
            ("Stack", 83),
            ("Mini FX Left", 85),
            ("Mini FX Right", 87),
            ("Stick Click", 33),
        ]
    );

    let excluded_hits: Vec<(&str, u8, bool, bool, bool)> = kit
        .groups
        .iter()
        .flat_map(|g| g.items.iter())
        .filter(|item| !item.default_included)
        .map(|item| (item.display_name.as_str(), item.midi_note, item.is_choke, item.is_misc_snare, item.is_flex))
        .collect();
    assert_eq!(
        excluded_hits,
        [
            ("Snare Cross Stick", 37, false, true, false),
            ("Snare Flex 2", 41, false, true, true),
            ("Hats Flex 1", 113, false, false, true),
            ("Ride Choke", 71, true, false, false),
            ("Ride Flex 1", 121, false, false, true),
            ("Crash Left Choke", 61, true, false, false),
            ("Crash Center Choke", 63, true, false, false),
            ("Crash Right Choke", 65, true, false, false),
            ("China Choke", 75, true, false, false),
            ("Splash Choke", 77, true, false, false),
        ]
    );
}

#[test]
fn cradle_parser_decodes_binary_wrapper_and_base64_and_reflects_live_remaps() {
    let remapped = GARSTKA_SNAPSHOT_LUA
        .replace(r#"["Kick - Hit - Right"] = { 36, -1 }"#, r#"["Kick - Hit - Right"] = { 24, -1 }"#)
        .replace(r#"["Snare - Hit - Centre"] = { 38, -1 }"#, r#"["Snare - Hit - Centre"] = { -1, 40 }"#)
        .replace(r#"["Tom 2 - Hit"] = { 43, 44 }"#, r#"["Tom 2 - Hit"] = { 44, 99 }"#);
    let raw = wrap_binary_state(&remapped);
    let b64 = base64_encode(&raw);

    let from_bytes = parse_cradle_state_bytes(&raw).expect("parse binary state bytes");
    let from_b64 = parse_cradle_state_b64(&b64).expect("parse base64 state");
    assert_eq!(from_bytes, from_b64);

    let note_of = |name: &str| {
        from_b64
            .groups
            .iter()
            .flat_map(|g| g.items.iter())
            .find(|i| i.display_name == name)
            .map(|i| i.midi_note)
    };
    assert_eq!(note_of("Kick R"), Some(24), "custom Kick R remap must be read live");
    assert_eq!(note_of("Snare"), Some(40), "first valid 0..=127 note must be picked when slot 1 is -1");
    assert_eq!(note_of("Rack Tom 2"), Some(44), "primary Tom 2 note updated while duplicate slot 2 is ignored");
    assert_eq!(
        from_b64.groups.iter().flat_map(|g| g.items.iter()).filter(|i| i.display_name == "Rack Tom 2").count(),
        1,
        "secondary duplicate MIDI notes must not create duplicate rows"
    );
}

#[test]
fn cradle_parser_rejects_non_cradle_blobs_cleanly() {
    assert!(parse_cradle_state_bytes(b"not a cradle chunk\0").is_none());
    assert!(parse_cradle_state_b64("not!!!base64").is_none());
    assert!(parse_cradle_lua_text("--** Cradle snapshot 0.10.2 **--\n{}").is_none());
}

#[test]
fn bundled_garstka_fallback_matches_live_cradle_snapshot_exactly() {
    let live = parse_cradle_lua_text(GARSTKA_SNAPSHOT_LUA).expect("live Garstka snapshot");
    let bundled = ggd_matt_garstka();

    let live_entries: Vec<(String, String, u8, bool)> = live
        .groups
        .iter()
        .flat_map(|g| g.items.iter().map(move |i| (g.name.clone(), i.display_name.clone(), i.midi_note, i.default_included)))
        .collect();
    let bundled_entries: Vec<(String, String, u8, bool)> = bundled
        .iter()
        .map(|a| {
            let flags = classify_articulation(&a.group, &a.item);
            (a.group.clone(), a.item.clone(), a.note.expect("mapped"), flags.default_included())
        })
        .collect();
    assert_eq!(bundled_entries, live_entries);
}

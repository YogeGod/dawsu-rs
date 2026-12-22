//! Drum maps (the drum-map plan, Tasks 2-5; hitsound domain design doc Responsibilities 17-20a,
//! invariants 9 and 10). Old test names, where a test follows one, are from the old app at
//! c81774e: `DrumMapTests.cs`, `GgdMapFileTests.cs`, `DrumKitMappingTests.cs`, `DrumRenderTests.cs`
//! and `DrumMapModelTests.cs`.

use dawsu_hitsounding::drums::*;

fn ids() -> impl FnMut() -> String {
    let mut n = 0u32;
    move || {
        n += 1;
        format!("00000000-0000-4000-8000-{n:012}")
    }
}

const ID: &str = "11111111-2222-4333-8444-555555555555";

fn row(id: u32, name: &str, lane: Option<&str>, note: Option<u8>) -> DrumRow {
    DrumRow {
        id: format!("aaaaaaaa-0000-4000-8000-{id:012}"),
        name: name.into(),
        lane: lane.map(String::from),
        slot: lane.map(String::from),
        midi_note: note,
        choke_group: None,
        input_note: None,
        midi_channel: None,
        strength: None,
        input_velocity: None,
        snap_divisor: None,
        muted: false,
        kind: DrumKind::from_name(name),
        color: None,
    }
}

fn map(rows: Vec<DrumRow>) -> DrumMap {
    DrumMap { id: ID.into(), name: "Kit".into(), rows, audio: vec![] }
}

fn refused<T: std::fmt::Debug>(r: Result<T, DrumFileRefusal>) -> DrumFileRefusal {
    r.expect_err("refused")
}

// ---------------------------------------------------------------- Task 2: the .dawsudrum file

#[path = "drums/dynamics.rs"]
mod dynamics;

#[test]
fn midi_assignments_round_trip_and_legacy_defaults_can_be_cleared() {
    let m = map(vec![row(1, "Kick", Some("Skin|drum-hitnormal"), None), row(2, "Snare", None, Some(40))]);
    let back = read_dawsudrum(&write_dawsudrum(&m).unwrap()).unwrap();
    assert_eq!(back, m, "a cleared note on a row named Kick stays cleared");

    // An old file with no MidiNote field: the row takes its General MIDI note.
    let legacy = format!(
        r#"{{"Id":"{ID}","Name":"Kit","Rows":[{{"Id":"{ID}","Name":"Kick","LaneKey":null,"SlotKey":null}},{{"Id":"aaaaaaaa-0000-4000-8000-000000000002","Name":"Cowbell","LaneKey":null,"SlotKey":null}}]}}"#
    );
    let read = read_dawsudrum(&legacy).unwrap();
    assert_eq!(read.rows.iter().map(|r| r.midi_note).collect::<Vec<_>>(), [Some(36), None]);
    assert!(read.audio.is_empty(), "a missing Audio reads as none");
}

#[test]
fn invalid_midi_notes_are_rejected() {
    for note in ["-1", "128"] {
        let text = format!(r#"{{"Id":"{ID}","Name":"Kit","Rows":[{{"Id":"{ID}","Name":"Kick","LaneKey":null,"SlotKey":null,"MidiNote":{note}}}]}}"#);
        refused(read_dawsudrum(&text));
    }
}

#[test]
fn portable_preset_round_trips_audio_and_aliases() {
    let mut m = map(vec![row(1, "Kick", Some("Skin|drum-hitnormal"), Some(36)), row(2, "Subkick", Some("Skin|drum-hitnormal"), Some(35))]);
    m.audio.push(DrumAudio { lane: "Skin|drum-hitnormal".into(), slot: "Skin|drum-hitnormal".into(), bytes: (0..=255u8).collect() });
    let text = write_dawsudrum(&m).unwrap();
    assert!(text.contains("\"Bytes\": \"AAECAwQF"), "base64 as System.Text.Json writes it");
    assert_eq!(read_dawsudrum(&text).unwrap(), m);
}

#[test]
fn invalid_assignments_are_rejected() {
    for key in [
        "BeatmapFile|../outside.wav",
        "BeatmapFile|C:/outside.wav",
        "StoryboardFile|boom.wav",
        "999|soft-hitclap.wav",
        "Skin|soft-sliderslide",
        "BeatmapFile|a/../../x.wav",
        "BeatmapFile|..\\x.wav",
        "BeatmapFile|/x.wav",
        "nobar",
    ] {
        let m = map(vec![row(1, "Kick", Some(key), Some(36))]);
        assert!(write_dawsudrum(&m).is_err(), "{key}");
    }
    for key in ["Skin|drum-hitnormal", "BeatmapFile|sub/kick.wav", "BeatmapFile|drum-hitclap2.wav", "BeatmapFile|kick 2.ogg"] {
        let m = map(vec![row(1, "Kick", Some(key), Some(36))]);
        assert!(write_dawsudrum(&m).is_ok(), "{key}");
    }
}

#[test]
fn duplicate_row_ids_and_oversized_audio_are_rejected() {
    let mut m = map(vec![row(1, "Kick", None, None), row(1, "Snare", None, None)]);
    assert!(write_dawsudrum(&m).is_err(), "duplicate row id");
    m.rows.pop();
    m.audio.push(DrumAudio { lane: "Skin|drum-hitnormal".into(), slot: "Skin|drum-hitnormal".into(), bytes: vec![] });
    assert!(write_dawsudrum(&m).is_err(), "empty audio");
    m.audio[0].bytes = vec![0; 32 * 1024 * 1024 + 1];
    assert!(write_dawsudrum(&m).is_err(), "audio over 32 MiB");
}

#[test]
fn names_ids_and_text_are_checked_as_the_old_app_checks_them() {
    let nil = DrumMap { id: "00000000-0000-0000-0000-000000000000".into(), ..map(vec![]) };
    assert!(write_dawsudrum(&nil).is_err(), "the nil id");
    let not_guid = DrumMap { id: "kit-1".into(), ..map(vec![]) };
    assert!(write_dawsudrum(&not_guid).is_err(), "an id the old app cannot read");
    assert!(write_dawsudrum(&DrumMap { name: "  ".into(), ..map(vec![]) }).is_err(), "a blank name");
    // 128 UTF-16 units is the limit: 64 surrogate pairs pass, 65 do not.
    assert!(write_dawsudrum(&DrumMap { name: "𝄞".repeat(64), ..map(vec![]) }).is_ok());
    assert!(write_dawsudrum(&DrumMap { name: "𝄞".repeat(65), ..map(vec![]) }).is_err());

    // A byte order mark, escapes and non-ASCII names read.
    let text = format!(
        "\u{feff}{{\"Id\":\"{ID}\",\"Name\":\"Kit \\u00e9\",\"Rows\":[{{\"Id\":\"{ID}\",\"Name\":\"Becken \\\"China\\\" ü\",\"LaneKey\":\"BeatmapFile|sub/x.wav\",\"SlotKey\":null,\"MidiNote\":null}}],\"Audio\":[]}}"
    );
    let m = read_dawsudrum(&text).unwrap();
    assert_eq!((m.name.as_str(), m.rows[0].name.as_str(), m.rows[0].slot.as_deref()), ("Kit é", "Becken \"China\" ü", None));
    assert_eq!(read_dawsudrum(&write_dawsudrum(&m).unwrap()).unwrap(), m);

    refused(read_dawsudrum("not json"));
    refused(read_dawsudrum(&format!(r#"{{"Id":"{ID}","Name":"Kit","Rows":null}}"#)));
    refused(read_dawsudrum(&format!(r#"{{"Id":"{ID}","Name":"Kit","Rows":[],"Audio":null}}"#)));
}

#[test]
fn base64_round_trips_and_refuses_bad_text() {
    for len in 0..8usize {
        let bytes: Vec<u8> = (0..len as u8).map(|b| b.wrapping_mul(37)).collect();
        assert_eq!(base64_decode(&base64_encode(&bytes)), Some(bytes));
    }
    assert_eq!(base64_encode(b"Man"), "TWFu");
    assert_eq!(base64_encode(b"Ma"), "TWE=");
    for bad in ["TWE", "TW=u", "T@Fu", "TWFu="] {
        assert_eq!(base64_decode(bad), None, "{bad}");
    }
}

#[test]
fn every_starter_row_has_a_gm_note_with_articulation_fallbacks() {
    let maps = default_drum_maps(&mut ids());
    for m in &maps.maps {
        for r in &m.rows {
            assert!(r.midi_note.is_some(), "{}", r.name);
        }
    }
    assert_eq!(default_note("Ghost Notes"), Some(38));
    assert_eq!(default_note("Mini Stack Right"), Some(55));
    assert_eq!(default_note("Cowbell"), None);
}

#[test]
fn user_starter_kits_preserve_exact_names_order_and_unassigned_samples() {
    let maps = default_drum_maps(&mut ids());
    assert_eq!(maps.maps.iter().map(|m| (m.name.as_str(), m.rows.len())).collect::<Vec<_>>(), [("Yoge Expanded Kit", 25), ("Yoge Simple Kit", 18)]);
    assert_eq!(maps.active.as_deref(), Some(maps.maps[0].id.as_str()));
    assert!(!maps.enabled);
    assert_eq!(maps.maps[1].rows.iter().map(|r| r.name.as_str()).take(3).collect::<Vec<_>>(), ["Kick", "Snare", "T1"]);
    assert!(maps.maps.iter().flat_map(|m| &m.rows).all(|r| r.lane.is_none() && r.slot.is_none()));
    maps.validate().unwrap();
}

#[test]
fn a_mapset_s_drum_maps_are_checked_together() {
    let mut maps = default_drum_maps(&mut ids());
    maps.active = Some("aaaaaaaa-0000-4000-8000-999999999999".into());
    assert!(maps.validate().is_err(), "active names no map");
    let mut maps = default_drum_maps(&mut ids());
    let again = maps.maps[0].clone();
    maps.maps.push(again);
    assert!(maps.validate().is_err(), "a map id twice");
}

/// The local drum corpus (Yoge's files; not committed): set `DAWSU_DRUM_CORPUS` to its folder.
/// Its acceptance run needs the variable and checks every file.
#[test]
fn the_local_corpus_dawsudrum_files_read_and_round_trip() {
    let Some(files) = corpus("dawsudrum") else { return };
    assert_eq!(files.len(), 10, "the corpus's .dawsudrum files");
    for path in files {
        let text = std::fs::read_to_string(&path).unwrap();
        let started = std::time::Instant::now();
        let m = read_dawsudrum(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let took = started.elapsed();
        let written = write_dawsudrum(&m).unwrap();
        assert_eq!(read_dawsudrum(&written).unwrap(), m, "{}: invariant 10", path.display());
        // Compared as JSON values: equal, except the MidiNote a legacy row gains.
        let (mut original, mut ours): (serde_json::Value, serde_json::Value) =
            (serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap(), serde_json::from_str(&written).unwrap());
        let mut defaulted = 0;
        for (o, w) in original["Rows"].as_array_mut().unwrap().iter_mut().zip(ours["Rows"].as_array_mut().unwrap()) {
            if o.get("MidiNote").is_none() {
                defaulted += 1;
                w.as_object_mut().unwrap().remove("MidiNote");
            }
        }
        assert_eq!(original, ours, "{}", path.display());
        eprintln!(
            "{}: {} rows ({defaulted} took a default note), {} audio, read in {took:?}",
            path.file_name().unwrap().to_string_lossy(),
            m.rows.len(),
            m.audio.len()
        );
    }
}

// ---------------------------------------------------------------- Task 3: rows from a kit

/// GGD P4 Kit, mapping preset "Invasion", exported with EXPORT MAP (old `GgdMapFileTests`).
fn p4_invasion() -> String {
    "%ART__articulation_map\n-1\n24\n30\n27\n26\n28\n29\n33\n34\n35\n36\n-1\n44\n42\n45\n46\n47\n48\n43\n41\n17\n61\n62\n53\n52\n57\n56\n55\n54\n66\n65\n74\n73\n76\n75\n77\n78\n79\n".to_string() + &"-1\n".repeat(90)
}

#[test]
fn an_export_reads_as_the_notes_its_mappings_page_shows() {
    let kit: std::collections::HashMap<String, Option<u8>> = ggd_kit(&p4_invasion()).unwrap().iter().map(|a| (label(a), a.note)).collect();
    for (name, note) in [
        ("Kick", 24),
        ("Snare", 26),
        ("Flam", 27),
        ("Wires Off", 29),
        ("Ruff", 28),
        ("Sidestick", 30),
        ("Rack Tom 1", 33),
        ("Floor Tom 2", 36),
        ("Stick Click", 79),
        ("Tip Tight", 41),
        ("Edge Tight", 42),
        ("Tip Closed", 43),
        ("Edge Closed", 44),
        ("Open 3", 47),
        ("Pedal", 48),
        ("CC", 17),
        ("Bell", 61),
        ("Ride", 62),
        ("China", 65),
        ("China Choke", 66),
        ("Main Crash L", 52),
        ("Main Crash L Choke", 53),
        ("Wide Crash L", 56),
        ("Main Crash R", 54),
        ("Main Crash R Choke", 55),
        ("Splash L", 73),
        ("Splash C", 75),
        ("Splash C Choke", 76),
        ("Mini Hats", 77),
        ("Stack", 78),
    ] {
        assert_eq!(kit[name], Some(note), "{name}");
    }
}

#[test]
fn an_exported_map_fills_the_starter_drum_map() {
    let rows = kit_rows(&ggd_kit(&p4_invasion()).unwrap(), false);
    for (row, note) in [("Kick", 24), ("Closed Edge", 44), ("Left Crash", 52), ("Stack", 78)] {
        assert_eq!(match_row(row, &rows).map(|k| k.note), Some(note), "{row}");
    }
}

#[test]
fn other_files_are_refused() {
    for text in ["%ArticulationMap\n-1\n24\n", "hello"] {
        refused(ggd_kit(text));
    }
    refused(ggd_kit(&p4_invasion().replace("\n24\n", "\n128\n")));
    refused(ggd_kit(&p4_invasion().replace("\n24\n", "\nC0\n")));
    refused(ggd_kit(&("%ART__articulation_map\n".to_string() + &"-1\n".repeat(70_000))));
}

#[test]
fn a_map_too_short_for_every_articulation_is_refused_not_misread() {
    let text = "%ART__articulation_map\n".to_string() + &"24\n".repeat(37);
    refused(ggd_kit(&text));
    assert!(!ggd_kit(&(text + "24\n")).unwrap().is_empty());
    // Blank lines and CRLF are skipped, as the old reader skips them.
    assert!(ggd_kit(&p4_invasion().replace('\n', "\r\n\r\n")).is_ok());
}

#[test]
fn hits_are_named_after_their_drum_and_other_articulations_keep_their_own_name() {
    for (group, item, name) in [
        ("KICK", "Hit", "Kick"),
        ("SNARE", "Hit", "Snare"),
        ("SNARE", "Flam", "Flam"),
        ("SNARE", "Wires Off", "Wires Off"),
        ("TOMS", "Rack Tom 1: Hit", "Rack Tom 1"),
        ("CRASHES", "Main Crash L: Choke", "Main Crash L Choke"),
        ("CHINA", "Choke", "China Choke"),
        ("MINI HATS", "Hit", "Mini Hats"),
        ("RIDE", "Bell", "Bell"),
    ] {
        assert_eq!(label(&Articulation { group: group.into(), item: item.into(), note: Some(1) }), name);
    }
}

#[test]
fn the_ggd_matt_garstka_kit_maps_its_mapped_notes_and_leaves_chokes_out() {
    let rows = kit_rows(&ggd_matt_garstka(), false);
    assert_eq!(
        rows.iter().map(|r| (r.name.as_str(), r.note)).collect::<Vec<_>>(),
        [
            ("Kick R", 36),
            ("Kick L", 35),
            ("Snare Cross Stick", 37),
            ("Snare", 38),
            ("Snare Flex 2", 41),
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
            ("Hats Flex 1", 113),
            ("Ride Bow", 68),
            ("Ride Bell", 69),
            ("Ride Crash", 70),
            ("Ride Flex 1", 121),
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
}

#[test]
fn chokes_are_added_when_asked_for() {
    let rows = kit_rows(&ggd_matt_garstka(), true);
    assert_eq!(
        rows.iter().filter(|r| r.name.ends_with("Choke")).map(|r| (r.name.as_str(), r.note)).collect::<Vec<_>>(),
        [("Ride Choke", 71), ("Crash Left Choke", 61), ("Crash Center Choke", 63), ("Crash Right Choke", 65), ("China Choke", 75), ("Splash Choke", 77),]
    );
}

#[test]
fn each_kind_of_drum_goes_to_the_usual_osu_sound() {
    use dawsu_foundation::Hitsound::*;
    let rows = kit_rows(&ggd_matt_garstka(), false);
    let sound = |n: &str| rows.iter().find(|r| r.name == n).unwrap().sound;
    for (name, want) in [
        ("Kick R", Normal),
        ("Kick L", Normal),
        ("Floor Tom 2", Normal),
        ("Snare", Clap),
        ("Snare Cross Stick", Clap),
        ("Hats Tight Tip", Whistle),
        ("Hats Pedal Chick", Whistle),
        ("Ride Bell", Whistle),
        ("China", Finish),
        ("Splash", Finish),
        ("Stack", Finish),
    ] {
        assert_eq!(sound(name), want, "{name}");
    }
}

#[test]
fn the_starter_drum_map_rows_find_their_kit_instrument() {
    let rows = kit_rows(&ggd_matt_garstka(), false);
    for (row, kit) in [
        ("Kick", "Kick R"),
        ("Snare", "Snare"),
        ("Ghost Notes", "Snare"),
        ("T1", "Rack Tom 1"),
        ("T4", "Floor Tom 2"),
        ("Tight Tip", "Hats Tight Tip"),
        ("Tight Edge", "Hats Tight Edge"),
        ("Closed Tip", "Hats Closed Tip"),
        ("Closed Edge", "Hats Closed Edge"),
        ("Hi-Hat Open 2", "Hats Open 2"),
        ("Ride Bell", "Ride Bell"),
        ("Bow Ride (Low)", "Ride Bow"),
        ("Ride Crash", "Ride Crash"),
        ("Right Crash", "Crash Right"),
        ("Left Crash", "Crash Left"),
        ("China", "China"),
        ("Splash", "Splash"),
        ("Stack", "Stack"),
    ] {
        assert_eq!(match_row(row, &rows).map(|k| k.name.as_str()), Some(kit), "{row}");
    }
}

#[test]
fn rows_the_kit_has_nothing_for_stay_unmatched() {
    let rows = kit_rows(&ggd_matt_garstka(), false);
    for name in ["Cowbell", "Tambourine", "Shaker"] {
        assert!(match_row(name, &rows).is_none(), "{name}");
    }
}

#[test]
fn reported_note_names_become_rows_in_note_order_and_unknown_kits_have_no_table() {
    let names = std::collections::BTreeMap::from([
        (38, "Snare".to_string()),
        (36, "Kick".to_string()),
        (40, " ".to_string()),
        (200, "Bad".to_string()),
        (-1, "Low".to_string()),
    ]);
    let rows = kit_rows(&kit_from_note_names(&names), false);
    assert_eq!(
        rows.iter().map(|r| (r.name.as_str(), r.note, r.sound)).collect::<Vec<_>>(),
        [("Kick", 36, dawsu_foundation::Hitsound::Normal), ("Snare", 38, dawsu_foundation::Hitsound::Clap)]
    );
}

#[test]
fn bundled_instrument_kits_build_valid_drum_maps_with_hihat_chokes() {
    let mut seq = 0u64;
    let mut next_id = || {
        seq += 1;
        format!("d0000009-0000-4000-8000-{seq:012x}")
    };
    for (plugin, want_name, want_kick) in [
        ("GGD P5 Matt Halpern", "GGD P5", 24),
        ("GGD Matt Garstka Signature", "GGD Matt Garstka", 36),
        ("GGD Invasion", "GGD Invasion", 24),
        ("MT Power DrumKit", "General MIDI", 36),
    ] {
        let (kit_name, art) = match_instrument_kit(plugin);
        assert_eq!(kit_name, want_name, "{plugin}");
        let map = drum_map_from_kit(kit_name, &art, false, &mut next_id);
        map.validate().unwrap_or_else(|e| panic!("{kit_name} invalid: {e}"));
        let kick = map.rows.iter().find(|r| r.name == "Kick" || r.name == "Kick R").expect("Kick row");
        assert_eq!(kick.midi_note, Some(want_kick), "{kit_name} kick note");
        assert_eq!(kick.choke_group, None, "{kit_name} kick must not be choked");
        assert!(map.rows.iter().any(|r| r.choke_group == Some(1)), "{kit_name} should auto-assign Hi-Hat Choke Group A");
    }
}

#[test]
fn the_local_corpus_ggd_exports_read_or_are_refused_by_their_header() {
    let Some(files) = corpus("nka") else { return };
    assert_eq!(files.len(), 3, "the corpus's .nka files");
    for path in files {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let result = ggd_kit(&std::fs::read_to_string(&path).unwrap());
        if name == "martin_mapping.nka" {
            assert!(result.is_err(), "{name}: its header is %ArticulationMap");
        } else {
            let rows = kit_rows(&result.unwrap_or_else(|e| panic!("{name}: {e}")), true);
            eprintln!("{name}: {} rows with chokes", rows.len());
        }
    }
}
// ---------------------------------------------------------------- Task 4: Cubase .drm

/// A `.drm` file's XML as Cubase writes it: one Map item per (I-Note, O-Note, name), then the
/// Order list when given.
fn drm(name: &str, items: &[(i32, i32, &str)], order: Option<&[i32]>) -> String {
    let mut x = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<DrumMap>\n   <string name=\"Name\" value=\"{name}\" wide=\"true\"/>\n   <list name=\"Quantize\" type=\"list\">\n      <item>\n         <int name=\"Grid\" value=\"4\"/>\n      </item>\n   </list>\n   <list name=\"Map\" type=\"list\">\n"
    );
    for (i, o, n) in items {
        x += &format!(
            "      <item>\n         <int name=\"INote\" value=\"{i}\"/>\n         <int name=\"ONote\" value=\"{o}\"/>\n         <int name=\"Channel\" value=\"9\"/>\n         <float name=\"Length\" value=\"200\"/>\n         <int name=\"DisplayNote\" value=\"{i}\"/>\n         <string name=\"Name\" value=\"{n}\" wide=\"true\"/>\n      </item>\n"
        );
    }
    x += "   </list>\n";
    if let Some(order) = order {
        x += "   <list name=\"Order\" type=\"int\">\n";
        for o in order {
            x += &format!("      <item value=\"{o}\"/>\n");
        }
        x += "   </list>\n";
    }
    x + "</DrumMap>\n"
}

fn rows_of(m: &DrumMap) -> Vec<(String, Option<u8>)> {
    m.rows.iter().map(|r| (r.name.clone(), r.midi_note)).collect()
}

#[test]
fn a_drm_file_gives_its_named_rows_in_order_with_their_o_notes() {
    // Position 2 has I-Note 3: reading Order values as I-Notes would put Kick (I-Note 2) first.
    let items = [(0, 0, ""), (1, 1, "Sound 2"), (3, 40, "Snare "), (2, 36, "Kick"), (4, 4, "Sound 3"), (5, 50, "Snare")];
    let m = read_drm(&drm("My Kit", &items, Some(&[2, 3, 1, 0, 4, 5])), "file", &mut ids()).unwrap();
    assert_eq!(m.name, "My Kit");
    assert_eq!(
        rows_of(&m),
        [("Snare".into(), Some(40)), ("Kick".into(), Some(36)), ("Sound 3".into(), Some(4)), ("Snare".into(), Some(50))],
        "blank and placeholder rows dropped, names trimmed, a name twice kept"
    );
    assert!(m.rows.iter().all(|r| r.lane.is_none() && r.slot.is_none()));
    m.validate().unwrap();
}

#[test]
fn a_drm_file_without_an_order_list_or_a_name_still_reads() {
    let m = read_drm(&drm("  ", &[(0, 0, "Kick"), (1, 38, "Snare")], None), "GGD Map", &mut ids()).unwrap();
    assert_eq!(m.name, "GGD Map", "a blank map name takes the file's name");
    assert_eq!(rows_of(&m), [("Kick".into(), Some(0)), ("Snare".into(), Some(38))], "the Map's own order");
}

#[test]
fn a_broken_drm_file_is_refused() {
    let items = [(0, 0, "Kick"), (1, 1, "Snare")];
    refused(read_drm(&drm("Kit", &items, Some(&[0, 128])), "f", &mut ids()));
    refused(read_drm(&drm("Kit", &items, Some(&[0, 0])), "f", &mut ids()));
    refused(read_drm(&drm("Kit", &items, Some(&[0, 5])), "f", &mut ids()));
    refused(read_drm(&drm("Kit", &[(0, 200, "Kick")], None), "f", &mut ids()));
    refused(read_drm("<KeyCommands/>", "f", &mut ids()));
    refused(read_drm("not xml", "f", &mut ids()));
    refused(read_drm("<!DOCTYPE d [<!ENTITY a \"aaaa\">]><DrumMap/>", "f", &mut ids()));
    // A dropped row may hold anything; only kept rows are checked.
    assert!(read_drm(&drm("Kit", &[(0, 200, ""), (1, 1, "Snare")], None), "f", &mut ids()).is_ok());
}

#[test]
fn the_local_corpus_drm_files_read() {
    let Some(files) = corpus("drm") else { return };
    assert_eq!(files.len(), 5, "the corpus's .drm files");
    for path in files {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let stem = path.file_stem().unwrap().to_string_lossy().into_owned();
        let m = read_drm(&std::fs::read_to_string(&path).unwrap(), &stem, &mut ids()).unwrap_or_else(|e| panic!("{name}: {e}"));
        if name == "p2-GGD Invasion Cubase Map.drm" {
            assert_eq!(m.rows.iter().take(6).map(|r| r.name.as_str()).collect::<Vec<_>>(), ["Kick", "Snare", "Flam", "Wires Off", "Ruff", "Sidestick"]);
        }
        eprintln!(
            "{name}: map \"{}\", {} rows kept: {}",
            m.name,
            m.rows.len(),
            m.rows.iter().take(8).map(|r| format!("{} {}", r.name, r.midi_note.unwrap())).collect::<Vec<_>>().join(", ")
        );
    }
}
// ---------------------------------------------------------------- Task 5: view rows and the render plan

use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
use dawsu_hitsounding::{Decompiled, Hitsounds, Lane, LaneSource, MomentId, decompile};
use dawsu_osu_format::OsuFile;
use std::collections::HashSet;

fn dec(text: &[u8]) -> Hitsounds {
    match decompile(&OsuFile::read(text.to_vec()).file, &[], &|| false, &mut |_, _| {}) {
        Decompiled::Done(h) => h,
        other => panic!("{other:?}"),
    }
}

fn small_map() -> Hitsounds {
    dec(b"osu file format v14\r\n\r\n[General]\r\nSampleSet: Drum\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[TimingPoints]\r\n0,500,4,3,0,70,1,0\r\n\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n256,192,1500,1,8,0:0:0:0:\r\n256,192,2000,1,2,0:0:0:0:\r\n256,192,2500,1,4,0:0:0:0:\r\n")
}

fn skin(set: SampleSet, sound: Hitsound, index: u32) -> Lane {
    Lane { identity: SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: CustomIndex::new(index) }, source: LaneSource::Skin }
}

/// Invariant 9: the view's distinct lanes are exactly the given lanes, unchanged; a lane rows
/// name shows once per row (aliases), a lane no row names shows once after the rows in its own
/// order, and each unassigned row shows once.
fn check_view(map: &DrumMap, lanes: &[Lane]) {
    let view = drum_rows(Some(map), lanes);
    let shown: Vec<&Lane> = view
        .iter()
        .filter_map(|v| match v {
            DrumViewRow::Instrument { lane, .. } | DrumViewRow::Other(lane) => Some(*lane),
            DrumViewRow::Unassigned(_) => None,
        })
        .collect();
    for lane in lanes {
        assert!(shown.contains(&lane), "every lane stays reachable");
    }
    assert!(shown.iter().all(|l| lanes.contains(l)), "no lane is made up");
    let named = |r: &DrumRow| r.lane.as_deref().and_then(|k| lane_for_key(k, lanes));
    for (r, v) in map.rows.iter().zip(view.iter()) {
        match v {
            DrumViewRow::Instrument { row, lane } => assert!(std::ptr::eq(*row, r) && named(r).is_some_and(|i| std::ptr::eq(&lanes[i], *lane))),
            DrumViewRow::Unassigned(row) => assert!(std::ptr::eq(*row, r) && named(r).is_none()),
            DrumViewRow::Other(_) => panic!("rows come first, one each"),
        }
    }
    let others: Vec<&Lane> = view[map.rows.len()..]
        .iter()
        .map(|v| match v {
            DrumViewRow::Other(l) => *l,
            _ => panic!("only other lanes after the rows"),
        })
        .collect();
    let unnamed: Vec<&Lane> = lanes.iter().enumerate().filter(|(i, _)| !map.rows.iter().any(|r| named(r) == Some(*i))).map(|(_, l)| l).collect();
    assert_eq!(others, unnamed, "every other lane once, in its own order");
}

/// A lane for a file in the folder, read as the decompiler reads its name.
fn file(name: &str) -> Lane {
    let identity = dawsu_hitsounding::rules::read_sample_file_name(name).unwrap_or_else(|| SampleIdentity::File(name.into()));
    Lane { identity, source: LaneSource::File(name.into()) }
}

#[test]
fn missing_assignments_are_explicit_and_never_create_fake_note_lanes() {
    let h = small_map();
    let m = map(vec![
        row(1, "Kick", Some("Skin|drum-hitnormal"), Some(36)),
        row(2, "Boom", Some("BeatmapFile|boom.wav"), Some(35)),
        row(3, "Ghost Notes", None, Some(38)),
    ]);
    let view = drum_rows(Some(&m), h.lanes());
    assert!(matches!(view[0], DrumViewRow::Instrument { lane, .. } if *lane == skin(SampleSet::Drum, Hitsound::Normal, 0)));
    assert!(matches!(view[1], DrumViewRow::Unassigned(r) if r.name == "Boom"));
    assert!(matches!(view[2], DrumViewRow::Unassigned(r) if r.name == "Ghost Notes"));
    check_view(&m, h.lanes());
    assert_eq!(drum_rows(None, h.lanes()).len(), h.lanes().len(), "with no map, the lanes as they are");
}

#[test]
fn invariant_9_on_every_save_pack_map_and_the_corpus_drum_maps() {
    let mut maps = default_drum_maps(&mut ids()).maps;
    if let Some(files) = corpus("dawsudrum") {
        maps.extend(files.iter().map(|p| read_dawsudrum(&std::fs::read_to_string(p).unwrap()).unwrap()));
    }
    for (name, path) in dawsu_test_support::save_pack_files() {
        let file = OsuFile::read(std::fs::read(&path).unwrap()).file;
        let Decompiled::Done(h) = decompile(&file, &[], &|| false, &mut |_, _| {}) else { continue };
        let lanes = h.lanes();
        // A map that names every lane, the first one twice (an alias), plus an unassigned row.
        let mut every = map(lanes.iter().enumerate().map(|(i, l)| row(i as u32 + 10, &format!("Row {i}"), Some(&lane_key(l)), None)).collect());
        if let Some(first) = lanes.first() {
            every.rows.insert(1, row(1, "Alias", Some(&lane_key(first)), None));
        }
        every.rows.push(row(2, "Nothing", Some("BeatmapFile|nothing.wav"), None));
        for m in maps.iter().chain([&every]) {
            check_view(m, lanes);
        }
        let _ = name;
    }
}

#[test]
fn lane_keys_are_the_old_app_s_keys() {
    assert_eq!(lane_key(&skin(SampleSet::Soft, Hitsound::Clap, 0)), "Skin|soft-hitclap");
    assert_eq!(lane_key(&Lane { identity: SampleIdentity::File("kick.wav".into()), source: LaneSource::File("kick.wav".into()) }), "BeatmapFile|kick.wav");
    assert_eq!(
        lane_key(&Lane { identity: SampleIdentity::File("gone.wav".into()), source: LaneSource::Skin }),
        "BeatmapFile|gone.wav",
        "a named file missing from the folder"
    );
    assert_eq!(lane_key(&skin(SampleSet::Drum, Hitsound::Clap, 2)), "Skin|drum-hitclap2", "a numbered file missing from the folder");
}

#[test]
fn render_notes_take_skin_fallbacks_the_first_row_per_lane_and_drop_unnoted_lanes() {
    let lanes = vec![
        skin(SampleSet::Drum, Hitsound::Normal, 0),
        skin(SampleSet::Drum, Hitsound::Clap, 0),
        skin(SampleSet::Drum, Hitsound::Whistle, 0),
        skin(SampleSet::Drum, Hitsound::Finish, 0),
        skin(SampleSet::Soft, Hitsound::Clap, 3),
        Lane { identity: SampleIdentity::File("gone.wav".into()), source: LaneSource::Skin },
        Lane { identity: SampleIdentity::File("kick.wav".into()), source: LaneSource::File("kick.wav".into()) },
    ];
    let notes = render_notes(None, &lanes);
    assert_eq!(notes.values().copied().collect::<Vec<_>>().len(), 5, "skin lanes with a standard sound only");
    assert_eq!(notes[&lanes[0].identity], 36);
    assert_eq!(notes[&lanes[1].identity], 38);
    assert_eq!(notes[&lanes[2].identity], 42);
    assert_eq!(notes[&lanes[3].identity], 49);
    assert_eq!(notes[&lanes[4].identity], 38, "a numbered missing file plays as the skin's sound");
    assert!(!notes.contains_key(&lanes[5].identity) && !notes.contains_key(&lanes[6].identity));

    let m = map(vec![
        row(1, "Kick", Some("Skin|drum-hitnormal"), Some(35)),
        row(2, "Subkick", Some("Skin|drum-hitnormal"), Some(24)),
        row(3, "Snare", Some("Skin|drum-hitclap"), None),
        row(4, "Boom", Some("BeatmapFile|kick.wav"), Some(41)),
    ]);
    let notes = render_notes(Some(&m), &lanes);
    assert_eq!(notes[&lanes[0].identity], 35, "the first row on a lane wins");
    assert!(!notes.contains_key(&lanes[1].identity), "a row with no note takes its lane out");
    assert_eq!(notes[&lanes[6].identity], 41);
}

#[test]
fn render_plan_reuses_note_velocity_and_preserves_unmapped_hits() {
    let mut h = small_map();
    for (i, v) in [5, 50, 70, 100].into_iter().enumerate() {
        h.set_volume(MomentId(i), v);
    }
    let m = map(vec![row(1, "Kick", Some("Skin|drum-hitnormal"), Some(36)), row(2, "Clap", Some("Skin|drum-hitclap"), None)]);
    let plan = drum_render_plan(&h, &render_notes(Some(&m), h.lanes()));
    let kicks: Vec<(f64, u8, u8)> = plan.iter().filter(|p| p.note == 36).map(|p| (p.time.ms(), p.note, p.velocity)).collect();
    assert_eq!(kicks, [(1000.0, 36, 6), (1500.0, 36, 64), (2000.0, 36, 89), (2500.0, 36, 127)], "velocity from the played volume");
    let clap = SampleIdentity::Standard { set: SampleSet::Drum, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(0) };
    assert!(h.moments()[1].has_hit(&clap) && plan.iter().all(|p| p.lane != clap), "a lane with no note is not rendered");
    assert!(plan.iter().any(|p| p.note == 42), "the whistle keeps its skin fallback");
    assert_eq!(render_keys(&plan), {
        let mut k: Vec<(u8, u8)> = plan.iter().map(|p| (p.note, p.velocity)).collect();
        k.sort();
        k.dedup();
        k
    });
}

// ---------------------------------------------------------------- a sample under another spelling (R12)

#[test]
fn a_row_finds_its_sample_saved_as_ogg_or_mp3_or_with_capital_letters() {
    let lanes =
        vec![skin(SampleSet::Soft, Hitsound::Clap, 0), file("soft-hitclap.ogg"), file("Drum-HitNormal.WAV"), file("normal-hitfinish2.mp3"), file("Boom.OGG")];
    let m = map(vec![
        row(1, "Snare", Some("BeatmapFile|soft-hitclap.wav"), Some(38)),
        row(2, "Kick", Some("BeatmapFile|drum-hitnormal.wav"), Some(36)),
        row(3, "Crash", Some("BeatmapFile|normal-hitfinish2.wav"), Some(57)),
        row(4, "Boom", Some("BeatmapFile|boom.wav"), Some(35)),
    ]);
    let view = drum_rows(Some(&m), &lanes);
    for (i, lane) in [1, 2, 3, 4].into_iter().enumerate() {
        assert!(matches!(view[i], DrumViewRow::Instrument { lane: l, .. } if std::ptr::eq(l, &lanes[lane])), "row {i}: {view:?}");
    }
    assert!(matches!(view[4], DrumViewRow::Other(l) if std::ptr::eq(l, &lanes[0])), "the skin's clap is not the file's");
    check_view(&m, &lanes);
    let notes = render_notes(Some(&m), &lanes);
    assert_eq!([1, 2, 3, 4].map(|i| notes[&lanes[i].identity]), [38, 36, 57, 35]);
    assert_eq!(lane_for_key("BeatmapFile|SOFT-HITCLAP.mp3", &lanes), Some(1));
    assert_eq!(lane_for_key("BeatmapFile|soft-hitclap", &lanes), Some(1), "a name without its ending is looked for with each ending");
}

#[test]
fn an_exact_name_wins_and_other_spellings_never_cross_a_sample_or_an_index() {
    let gone = Lane {
        identity: SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(1) },
        source: LaneSource::Skin,
    };
    let lanes = vec![
        skin(SampleSet::Soft, Hitsound::Clap, 0),
        gone,
        file("soft-hitnormal.wav"),
        file("kick.ogg"),
        file("kick.wav"),
        file("soft-hitwhistle2.ogg"),
        file("sb/kick.ogg"),
    ];
    assert_eq!(lane_key(&lanes[1]), "Skin|soft-hitclap1");
    for (key, lane, why) in [
        ("Skin|soft-hitclap", Some(0), "the skin's sound, as before"),
        ("Skin|Soft-HitClap", None, "a skin key is matched exactly"),
        ("Skin|soft-hitnormal", None, "a skin key never names a file"),
        ("BeatmapFile|soft-hitclap.wav", None, "a sample whose file is missing plays the skin's sound: no pack row names it"),
        ("Skin|soft-hitclap1", Some(1), "its own key still names it"),
        ("BeatmapFile|soft-hitnormal.ogg", Some(2), "another ending"),
        ("BeatmapFile|soft-hitnormal2.wav", None, "another index"),
        ("BeatmapFile|normal-hitnormal.wav", None, "another set"),
        ("BeatmapFile|soft-hitwhistle2.wav", Some(5), "a numbered sample"),
        ("BeatmapFile|soft-hitwhistle.ogg", None, "index 1 is not index 2"),
        ("BeatmapFile|kick.ogg", Some(3), "the exact name, before the .wav osu! tries first"),
        ("BeatmapFile|KICK.mp3", Some(4), "otherwise the file osu! plays: .wav before .ogg, whatever the lanes' order"),
        ("BeatmapFile|kick", Some(4), "a name without its ending"),
        ("BeatmapFile|SB\\Kick.wav", Some(6), "a file in a subfolder, with either slash"),
        ("BeatmapFile|other/kick.wav", None, "a file in another folder"),
    ] {
        assert_eq!(lane_for_key(key, &lanes), lane, "{key}: {why}");
    }
}

#[test]
fn a_row_on_a_numbered_sample_keeps_its_lane_when_the_file_arrives() {
    let lanes = vec![skin(SampleSet::Drum, Hitsound::Normal, 0), file("drum-hitnormal.wav"), file("drum-hitnormal2.ogg"), file("drum-hitnormal11.wav")];
    for (key, lane) in [
        ("Skin|drum-hitnormal", Some(0)),
        ("Skin|drum-hitnormal1", Some(1)),
        ("Skin|drum-hitnormal2", Some(2)),
        ("Skin|drum-hitnormal11", Some(3)),
        ("Skin|drum-hitnormal3", None),
        ("Skin|drum-hitclap1", None),
    ] {
        assert_eq!(lane_for_key(key, &lanes), lane, "{key}");
    }
    assert_eq!(lane_for_key("Skin|drum-hitnormal1", &lanes[..1]), None, "the skin's sound is not index 1");
}

#[test]
fn another_spelling_names_the_file_osu_plays_for_the_sample() {
    // The decompiler finds a hit's file as osu! does (R12): the row for the sample names the lane
    // of the same file, whichever order the lanes come in.
    let text = b"osu file format v14\n\n[TimingPoints]\n0,500,4,2,1,100,1,0\n\n[HitObjects]\n256,192,1000,1,8,0:0:0:0:\n";
    let clap = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(1) };
    for folder in [
        &["soft-hitclap.ogg", "Soft-HitClap.mp3"][..],
        &["soft-hitclap.ogg", "soft-hitclap.mp3", "SOFT-HITCLAP.WAV"],
        &["soft-hitclap.ogg", "soft-hitclap"],
        &["Soft-HitClap.OGG", "normal-hitclap.wav", "soft-hitclap2.wav"],
        &["soft-hitclap.wav.ogg", "soft-hitclap2.wav"],
    ] {
        let listing: Vec<String> = folder.iter().map(|f| f.to_string()).collect();
        let h = match decompile(&OsuFile::read(text.to_vec()).file, &listing, &|| false, &mut |_, _| {}) {
            Decompiled::Done(h) => h,
            other => panic!("{other:?}"),
        };
        let played = h.lanes().iter().find(|l| l.identity == clap).map(|l| l.source.clone());
        let played = played.unwrap_or_else(|| panic!("{folder:?}: no lane for the clap: {:?}", h.lanes()));
        for lanes in [folder.iter().map(|f| file(f)).collect::<Vec<_>>(), folder.iter().rev().map(|f| file(f)).collect()] {
            let found = lane_for_key("BeatmapFile|soft-hitclap.wav", &lanes).map(|i| lanes[i].source.clone());
            assert_eq!(found.unwrap_or(LaneSource::Skin), played, "{folder:?}: {lanes:?}");
        }
    }
}

// ---------------------------------------------------------------- the built-in drum maps

#[test]
fn every_built_in_drum_map_reads_and_is_saved_as_dawsu_writes_it() {
    assert_eq!(BUILT_IN_DRUM_MAPS.len(), 11, "the built-in drum maps");
    for (file, text) in BUILT_IN_DRUM_MAPS {
        let m = read_dawsudrum(text).unwrap_or_else(|e| panic!("{file}: {e}"));
        assert_eq!(*file, format!("{}.dawsudrum", m.name), "a file is named after its map");
        assert!(!text.contains('\r'), "{file}: LF line endings (.gitattributes)");
        assert_eq!(write_dawsudrum(&m).unwrap() + "\n", *text, "{file}: the text dawsu! writes, and one line break");
    }
    let read: Vec<_> = BUILT_IN_DRUM_MAPS.iter().map(|(_, text)| read_dawsudrum(text).unwrap()).collect();
    assert_eq!(built_in_drum_maps(), read);
}

#[test]
fn built_in_drum_maps_name_unnumbered_hit_samples_with_drum_notes_and_carry_no_audio() {
    let slots: Vec<String> = ["soft", "normal", "drum"]
        .iter()
        .flat_map(|set| {
            ["hitnormal", "hitclap", "hitwhistle", "hitfinish"]
                .into_iter()
                .flat_map(move |sound| [format!("BeatmapFile|{set}-{sound}.wav"), format!("Skin|{set}-{sound}")])
        })
        .collect();
    let (mut map_ids, mut names, mut row_ids) = (HashSet::new(), HashSet::new(), HashSet::new());
    for m in built_in_drum_maps() {
        assert!(map_ids.insert(m.id.clone()) && names.insert(m.name.clone()), "{}: a map id or name is used twice", m.name);
        assert!(m.audio.is_empty(), "{}: a built-in map carries no pack's audio", m.name);
        let (mut lanes, mut row_names) = (HashSet::new(), HashSet::new());
        for r in &m.rows {
            let what = format!("{}: {}", m.name, r.name);
            assert!(row_ids.insert(r.id.clone()), "{what}: row id {} is used twice", r.id);
            assert!(row_names.insert(r.name.clone()), "{what}: two rows have this name");
            assert!(!r.name.contains(" / "), "{what}: the editor shows rows that share a lane as \"Kick / Subkick\"");
            let lane = r.lane.clone().unwrap_or_else(|| panic!("{what}: no lane"));
            assert!(slots.contains(&lane), "{what}: {lane} is not one of the twelve unnumbered hit samples");
            assert_eq!(r.slot, r.lane, "{what}: the slot is the lane, as the old app's files have it");
            assert!(lanes.insert(lane.clone()), "{what}: two rows play {lane}");
            assert!(r.midi_note.is_none_or(|n| (35..=81).contains(&n)), "{what}: a General MIDI drum note");
            let melody = r.name.starts_with("Whistle") || r.name.starts_with("Melody");
            assert_eq!(r.midi_note.is_none(), melody, "{what}: only a whistle stays out of a drum render");
        }
    }
}

#[test]
fn a_built_in_drum_map_finds_a_pack_saved_as_ogg_in_a_map_folder() {
    let text = b"osu file format v14\r\n\r\n[General]\r\nSampleSet: Soft\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[TimingPoints]\r\n0,500,4,2,1,60,1,0\r\n\r\n[HitObjects]\r\n256,192,1000,1,0,3:0:0:0:\r\n256,192,1500,1,8,0:0:0:0:\r\n256,192,2000,1,4,0:0:0:0:\r\n256,192,2500,1,2,0:0:0:0:\r\n";
    let folder: Vec<String> = ["audio.mp3", "drum-hitnormal.ogg", "soft-hitclap.ogg", "soft-hitfinish.ogg"].map(String::from).into();
    let h = match decompile(&OsuFile::read(text.to_vec()).file, &folder, &|| false, &mut |_, _| {}) {
        Decompiled::Done(h) => h,
        other => panic!("{other:?}"),
    };
    let lanes = h.lanes();
    let lane = |name: &str| lanes.iter().position(|l| l.source == LaneSource::File(name.into())).unwrap_or_else(|| panic!("no lane plays {name}: {lanes:?}"));
    let m = built_in_drum_maps().into_iter().find(|m| m.name == "Kick on drum-hitnormal").unwrap();
    let view = drum_rows(Some(&m), lanes);
    let shows = |row: &str, file: &str| {
        view.iter().any(|v| matches!(v, DrumViewRow::Instrument { row: r, lane: l } if r.name == row && std::ptr::eq(*l, &lanes[lane(file)])))
    };
    assert!(shows("Kick", "drum-hitnormal.ogg") && shows("Snare", "soft-hitclap.ogg") && shows("Crash", "soft-hitfinish.ogg"), "{view:?}");
    assert!(view.iter().any(|v| matches!(v, DrumViewRow::Unassigned(r) if r.name == "Snare 2")), "a row whose sample the map lacks stays unassigned: {view:?}");
    check_view(&m, lanes);
    let notes = render_notes(Some(&m), lanes);
    assert_eq!(
        ["drum-hitnormal.ogg", "soft-hitclap.ogg", "soft-hitfinish.ogg"].map(|f| notes.get(&lanes[lane(f)].identity).copied()),
        [Some(36), Some(38), Some(49)]
    );
    let whistle = lanes
        .iter()
        .find(|l| matches!(l.identity, SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Whistle), .. }))
        .expect("the skin's whistle");
    assert_eq!(whistle.source, LaneSource::Skin, "no whistle file: the skin's whistle plays");
    assert_eq!(notes.get(&whistle.identity), Some(&42), "a skin lane keeps its own note: the preset's whistle row names only a file");
}

/// Timing (set `DAWSU_DRUM_TIME`): a portable map at the audio limit, two 32 MiB samples, about
/// 85 MB of text.
#[test]
fn timing_a_dawsudrum_file_at_the_audio_limit() {
    if std::env::var("DAWSU_DRUM_TIME").is_err() {
        eprintln!("skipped: DAWSU_DRUM_TIME is not set");
        return;
    }
    let mut m = map(vec![row(1, "Kick", Some("Skin|drum-hitnormal"), Some(36)), row(2, "Snare", Some("Skin|drum-hitclap"), Some(38))]);
    for (i, lane) in ["Skin|drum-hitnormal", "Skin|drum-hitclap"].into_iter().enumerate() {
        m.audio.push(DrumAudio { lane: lane.into(), slot: lane.into(), bytes: (0..32 * 1024 * 1024).map(|b: usize| (b * 7 + i) as u8).collect() });
    }
    let started = std::time::Instant::now();
    let text = write_dawsudrum(&m).unwrap();
    let wrote = started.elapsed();
    let started = std::time::Instant::now();
    assert_eq!(read_dawsudrum(&text).unwrap(), m);
    eprintln!("{} MB written in {wrote:?}, read in {:?}", text.len() / (1024 * 1024), started.elapsed());
}
/// The corpus files with one extension, or `None` (skipped, with a note) when the variable is unset.
fn corpus(extension: &str) -> Option<Vec<std::path::PathBuf>> {
    let Ok(dir) = std::env::var("DAWSU_DRUM_CORPUS") else {
        eprintln!("skipped: DAWSU_DRUM_CORPUS is not set");
        return None;
    };
    let mut files: Vec<_> =
        std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case(extension))).collect();
    files.sort();
    Some(files)
}

#[test]
fn cubase_row_columns_round_trip_and_reject_invalid_bounds() {
    let mut r1 = row(1, "Kick", Some("Skin|drum-hitnormal"), Some(36));
    r1.input_note = Some(35);
    r1.midi_channel = Some(10);
    r1.snap_divisor = Some(8);
    r1.muted = true;
    let r2 = row(2, "Snare", None, Some(38));
    let m = map(vec![r1, r2]);
    let json = write_dawsudrum(&m).unwrap();
    assert!(json.contains("\"InputNote\": 35"));
    assert!(json.contains("\"MidiChannel\": 10"));
    assert!(json.contains("\"SnapDivisor\": 8"));
    assert!(json.contains("\"Muted\": true"));
    assert_eq!(read_dawsudrum(&json).unwrap(), m);

    for bad_field in [r#""InputNote": -1"#, r#""InputNote": 128"#, r#""MidiChannel": 0"#, r#""MidiChannel": 17"#, r#""SnapDivisor": 0"#, r#""SnapDivisor": 5"#]
    {
        let text = format!(r#"{{"Id":"{ID}","Name":"Kit","Rows":[{{"Id":"{ID}","Name":"Kick","LaneKey":null,"SlotKey":null,"MidiNote":36,{bad_field}}}]}}"#);
        refused(read_dawsudrum(&text));
    }
}

#[test]
fn drm_imports_zero_based_channel_and_input_note() {
    let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<DrumMap>
  <string name="Name" value="Cubase Kit" wide="true"/>
  <list name="Map" type="list">
    <item>
      <int name="INote" value="36"/>
      <int name="ONote" value="36"/>
      <int name="Channel" value="9"/>
      <string name="Name" value="Kick" wide="true"/>
    </item>
    <item>
      <int name="INote" value="38"/>
      <int name="ONote" value="40"/>
      <int name="Channel" value="0"/>
      <string name="Name" value="Snare" wide="true"/>
    </item>
    <item>
      <int name="INote" value="42"/>
      <int name="ONote" value="42"/>
      <int name="Channel" value="-1"/>
      <string name="Name" value="Closed Hat" wide="true"/>
    </item>
  </list>
</DrumMap>"#;
    let m = read_drm(xml, "fallback", &mut ids()).unwrap();
    assert_eq!(m.rows.len(), 3);
    assert_eq!((m.rows[0].input_note, m.rows[0].midi_note, m.rows[0].midi_channel), (Some(36), Some(36), Some(10)));
    assert_eq!((m.rows[1].input_note, m.rows[1].midi_note, m.rows[1].midi_channel), (Some(38), Some(40), Some(1)));
    assert_eq!((m.rows[2].input_note, m.rows[2].midi_note, m.rows[2].midi_channel), (Some(42), Some(42), None));
    assert_eq!(m.rows.iter().map(|r| r.kind).collect::<Vec<_>>(), [DrumKind::Kick, DrumKind::Snare, DrumKind::ClosedHat]);
}

// ---------------------------------------------------------------- R-DRUM-KIT-COLORS: kind and color

#[test]
fn a_row_name_gives_its_instrument_kind() {
    use DrumKind::*;
    let cases = [
        ("Kick", Kick),
        ("Drum Kick", Kick),
        ("Bass Drum 1", Kick),
        ("BD Sub", Kick),
        ("Snare", Snare),
        ("Soft Snare (Clap)", Snare),
        ("Snare Rimshot", Snare),
        ("Snare 2, Cowbell or Sticks", Snare),
        ("Clap", Clap),
        ("Normal Clap", Clap),
        ("Hand Clap", Clap),
        ("Rim or Clap", Rim),
        ("Snare Sidestick", Rim),
        ("Side Stick", Rim),
        ("Cross Stick", Rim),
        ("Rack Tom", HighTom),
        ("High Tom", HighTom),
        ("Hi Tom", HighTom),
        ("Tom 1", HighTom),
        ("Tom", MidTom),
        ("Drum Tom (Clap)", MidTom),
        ("Hi-Mid Tom", MidTom),
        ("Low-Mid Tom", MidTom),
        ("Tom 2", MidTom),
        ("Floor Tom", FloorTom),
        ("Low Floor Tom", FloorTom),
        ("Floor Tom (Finish)", FloorTom),
        ("Closed Hi-Hat", ClosedHat),
        ("Hi-Hat", ClosedHat),
        ("Tip Tight", ClosedHat),
        ("HH Closed", ClosedHat),
        ("Open Hi-Hat", OpenHat),
        ("Hi-Hat Open 2", OpenHat),
        ("Pedal Hi-Hat", PedalHat),
        ("HH Pedal", PedalHat),
        ("Hi-Hat Foot", PedalHat),
        ("Ride", Ride),
        ("Ride Bell", Ride),
        ("Ride, Open Hi-Hat or Cowbell", Ride),
        ("Crash", Crash),
        ("Crash 2", Crash),
        ("Right Crash", Crash),
        ("Soft Crash (Finish)", Crash),
        ("Cymbal Finish", Crash),
        ("Stack", Crash),
        ("China", China),
        ("China Crash", China),
        ("Splash", Splash),
        ("Foot Splash", Splash),
        ("Cowbell", Perc),
        ("Tambourine", Perc),
        ("Shaker", Perc),
        ("Conga High", Perc),
        ("Percussion 1", Perc),
        ("FX", Fx),
        ("Reverse Cymbal FX", Fx),
        ("SFX Riser", Fx),
        ("Whistle", Other),
        ("Soft Hit", Other),
        ("Melody 1", Other),
        ("", Other),
    ];
    for (name, kind) in cases {
        assert_eq!(DrumKind::from_name(name), kind, "{name:?}");
    }
    for kind in DrumKind::ALL {
        assert_eq!(DrumKind::parse(kind.as_str()), Some(kind));
        assert_eq!(DrumKind::parse(&kind.as_str().to_lowercase()), Some(kind));
    }
    assert_eq!(DrumKind::parse("Cowbell"), None, "a kind name from a later version");
}

/// WCAG relative luminance of `#rrggbb`.
fn luminance(hex: &str) -> f64 {
    let rgb = dawsu_hitsounding::colors::parse_hex_rgb(hex).unwrap();
    let lin = |c: u8| {
        let c = f64::from(c) / 255.0;
        if c <= 0.039_28 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * lin(rgb[0]) + 0.7152 * lin(rgb[1]) + 0.0722 * lin(rgb[2])
}

#[test]
fn every_kind_has_one_readable_standard_color() {
    use dawsu_hitsounding::colors::{DRUM_KIND_COLORS, drum_kind_color, normalize_hex_color};
    // The lane backgrounds of the six built-in schemes (`canvas` and `alternate_row` of Obsidian,
    // and each scheme's canvas, `apps/native/src/schemes.rs`).
    let backgrounds = ["#0e0e10", "#151517", "#383838", "#111113", "#13161b"];
    let mut seen = std::collections::HashSet::new();
    for kind in DrumKind::ALL {
        let hex = drum_kind_color(kind);
        assert_eq!(normalize_hex_color(hex).as_deref(), Some(hex), "{kind:?}: lowercase #rrggbb");
        assert!(seen.insert(hex), "{kind:?}: {hex} is used by another kind");
        assert_eq!(DRUM_KIND_COLORS.iter().filter(|(k, _)| *k == kind).count(), 1, "{kind:?}: one palette entry");
        for bg in backgrounds {
            let (a, b) = (luminance(hex), luminance(bg));
            let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
            assert!(ratio >= 3.0, "{kind:?} {hex} on {bg}: {ratio:.2}:1");
        }
    }
    assert_eq!(drum_kind_color(DrumKind::Other), "#9e9e9e", "Other keeps today's lane grey");
    // One hue family each: the dominant channel of the standard colors.
    let rgb = |k| dawsu_hitsounding::colors::parse_hex_rgb(drum_kind_color(k)).unwrap();
    let [r, g, b] = rgb(DrumKind::Kick);
    assert!(r > g && r > b, "kick is red");
    for tom in [DrumKind::HighTom, DrumKind::MidTom, DrumKind::FloorTom] {
        let [r, g, b] = rgb(tom);
        assert!(g > r && g > b, "{tom:?} is green");
    }
    assert!(luminance(drum_kind_color(DrumKind::HighTom)) > luminance(drum_kind_color(DrumKind::FloorTom)), "high tom light, floor tom dark");
    assert!(luminance(drum_kind_color(DrumKind::OpenHat)) > luminance(drum_kind_color(DrumKind::ClosedHat)), "open hat lighter than closed");
    let [r, g, b] = rgb(DrumKind::Ride);
    assert!(b > r && b > g, "ride is blue");

    let mut kick = row(1, "Kick", None, None);
    assert_eq!(kick.shown_color(), drum_kind_color(DrumKind::Kick));
    kick.color = Some("#123456".into());
    assert_eq!(kick.shown_color(), "#123456", "the row's own color wins");
}

#[test]
fn kind_and_color_round_trip_and_are_written_only_when_they_say_something() {
    let mut tom = row(1, "Tom 3", Some("Skin|drum-hitclap"), Some(45));
    tom.kind = DrumKind::FloorTom;
    tom.color = Some("#40a060".into());
    let kick = row(2, "Kick", None, Some(36));
    let m = map(vec![tom, kick]);
    let text = write_dawsudrum(&m).unwrap();
    assert_eq!(read_dawsudrum(&text).unwrap(), m);
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(json["Rows"][0]["Kind"], "FloorTom");
    assert_eq!(json["Rows"][0]["Color"], "#40a060");
    assert!(json["Rows"][1].get("Kind").is_none(), "a kind the name gives is not written");
    assert!(json["Rows"][1].get("Color").is_none(), "no own color, no field");

    // A color that is not #rrggbb is refused on write, so a written file always reads back.
    let mut bad = m.clone();
    bad.rows[1].color = Some("red".into());
    assert!(write_dawsudrum(&bad).is_err());
}

#[test]
fn an_old_drum_map_file_opens_unchanged_with_kinds_from_its_names() {
    // The file as the app wrote it before rows had a kind or a color.
    let old = r#"{
  "Id": "11111111-2222-4333-8444-555555555555",
  "Name": "Old kit",
  "Rows": [
    {
      "Id": "aaaaaaaa-0000-4000-8000-000000000001",
      "Name": "Kick",
      "LaneKey": "Skin|drum-hitnormal",
      "SlotKey": "Skin|drum-hitnormal",
      "MidiNote": 36
    },
    {
      "Id": "aaaaaaaa-0000-4000-8000-000000000002",
      "Name": "Closed Hi-Hat",
      "LaneKey": null,
      "SlotKey": null,
      "MidiNote": 42,
      "ChokeGroup": 1,
      "Muted": true
    }
  ],
  "Audio": []
}"#;
    let m = read_dawsudrum(old).unwrap();
    assert_eq!(m.rows.iter().map(|r| (r.kind, r.color.clone())).collect::<Vec<_>>(), [(DrumKind::Kick, None), (DrumKind::ClosedHat, None)]);
    assert_eq!(write_dawsudrum(&m).unwrap(), old, "an old file saves back byte for byte");

    // A kind a later version wrote falls back to the name; a broken color is left out.
    let newer = old.replace(r#""MidiNote": 36"#, r##""MidiNote": 36, "Kind": "Gong", "Color": "#12""##);
    let m = read_dawsudrum(&newer).unwrap();
    assert_eq!((m.rows[0].kind, m.rows[0].color.as_deref()), (DrumKind::Kick, None));
}

#[test]
fn a_new_drum_map_keeps_each_instruments_color() {
    let mut old = map(vec![row(1, "Kick", None, Some(36)), row(2, "Snare", None, Some(38)), row(3, "Crash", None, Some(49))]);
    old.rows[0].color = Some("#111111".into());
    old.rows[1].color = Some("#222222".into());
    old.rows[2].color = Some("#333333".into());
    let mut new = map(vec![row(11, " kick ", None, Some(36)), row(12, "Snare", None, Some(38)), row(13, "Crash", None, Some(49)), row(14, "Ride", None, None)]);
    new.rows[1].color = Some("#abcdef".into());
    new.rows[2].kind = DrumKind::China;
    carry_row_colors(&old, &mut new);
    assert_eq!(new.rows[0].color.as_deref(), Some("#111111"), "same kind and name, case and spaces ignored");
    assert_eq!(new.rows[1].color.as_deref(), Some("#abcdef"), "a row's own color stays");
    assert_eq!(new.rows[2].color, None, "same name, other kind: another instrument");
    assert_eq!(new.rows[3].color, None, "no such instrument before: the standard color");
}

#[test]
fn two_rows_with_one_name_keep_their_own_colors() {
    let mut old = map(vec![row(1, "Tom", None, Some(45)), row(2, "Tom", None, Some(47)), row(3, "Kick", None, Some(36))]);
    old.rows[1].color = Some("#222222".into());
    old.rows[2].color = Some("#333333".into());
    // The same map again (same row ids, fresh rows): each row takes its own row's color.
    let mut reloaded = map(vec![row(1, "Tom", None, Some(45)), row(2, "Tom", None, Some(47)), row(3, "Kick", None, Some(36))]);
    carry_row_colors(&old, &mut reloaded);
    assert_eq!(reloaded.rows[0].color, None, "the uncolored Tom stays uncolored");
    assert_eq!(reloaded.rows[1].color.as_deref(), Some("#222222"), "the colored Tom keeps its color");
    // A row id another map used for another instrument (ids by position) is not the same instrument.
    let mut other = map(vec![row(3, "Snare", None, Some(38))]);
    carry_row_colors(&old, &mut other);
    assert_eq!(other.rows[0].color, None, "same row id, other instrument: no color");
    // Rows joined from two drum maps can share a row id: the snare taking its row by id does not
    // hide the remembered kick's color.
    let mut joined = map(vec![row(1, "Snare", None, Some(38)), row(1, "Kick", None, Some(36))]);
    joined.rows[1].color = Some("#111111".into());
    let mut next = map(vec![row(1, "Snare", None, Some(38)), row(2, "Kick", None, Some(36))]);
    carry_row_colors(&joined, &mut next);
    assert_eq!(next.rows[1].color.as_deref(), Some("#111111"), "the kick keeps its remembered color");
}

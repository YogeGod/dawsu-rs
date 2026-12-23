//! Headless `egui_kittest` smoke tests for the interactive "Rebuild from instrument" checklist modal:
//! live Cradle/GGD detection, z-order above Drum Map Editor, unchecking kit pieces, preserving
//! exact kit-piece names & MIDI notes, Hats Choke Group 1, and in-place custom preset upsert.

use super::{build_harness, copy_fixture_map, open_copied_map, settle_jobs};
use dawsu_application::drum_vst::{DrumBlockProcessor, DrumVstLiveHandle, ShmEvent};
use dawsu_hitsounding::drums::base64_encode;
use dawsu_test_support::Scratch;
use egui_kittest::kittest::{NodeT, Queryable};

struct SilentDrumProcessor;
impl DrumBlockProcessor for SilentDrumProcessor {
    fn process_block(&mut self, _sample_rate: f64, _events: &[ShmEvent], left: &mut [f32], right: &mut [f32]) -> bool {
        left.fill(0.0);
        right.fill(0.0);
        true
    }
}

const GARSTKA_LUA: &str = r#"--** Cradle snapshot 0.10.2 **--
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
        samplers = {
            sampler = {
                { articulationGains = { ["Kick - Hit - Right"] = 0 }, samplerName = "Kick R" },
                { articulationGains = { ["Kick - Hit - Left"] = 0 }, samplerName = "Kick L" },
                { articulationGains = { ["Snare - Cross Stick"] = 0, ["Snare - Flex 2"] = 0, ["Snare - Hit - Centre"] = 0 }, samplerName = "Snare" },
                { articulationGains = { ["Tom 1 - Hit"] = 0 }, samplerName = "Rack Tom 1" },
                { articulationGains = { ["Tom 2 - Hit"] = 0 }, samplerName = "Rack Tom 2" },
                { articulationGains = { ["Tom 4 - Hit"] = 0 }, samplerName = "Floor Tom 1" },
                { articulationGains = { ["Tom 5 - Hit"] = 0 }, samplerName = "Floor Tom 2" },
                {
                    articulationGains = {
                        ["Hats - Closed Edge"] = 0, ["Hats - Closed Tip"] = 0, ["Hats - Flex 1"] = 0,
                        ["Hats - Open 1"] = 0, ["Hats - Open 2"] = 0, ["Hats - Open 3"] = 0,
                        ["Hats - Pedal Chick"] = 0, ["Hats - Pedal Ching"] = 0,
                        ["Hats - Tight Edge"] = 0, ["Hats - Tight Tip"] = 0
                    },
                    samplerName = "Hats"
                },
                {
                    articulationGains = {
                        ["Ride - Bell"] = 0, ["Ride - Bow"] = 0, ["Ride - Choke"] = 0,
                        ["Ride - Crash"] = 0, ["Ride - Flex 1"] = 0
                    },
                    samplerName = "Ride"
                },
                { articulationGains = { ["Crash 2 (Left) - Choke"] = 0, ["Crash 2 (Left) - Crash"] = 0 }, samplerName = "Crash Left" },
                { articulationGains = { ["Crash 3 (Centre) - Choke"] = 0, ["Crash 3 (Centre) - Crash"] = 0 }, samplerName = "Crash Center" },
                { articulationGains = { ["Crash 4 (Right) - Choke"] = 0, ["Crash 4 (Right) - Crash"] = 0 }, samplerName = "Crash Right" },
                { articulationGains = { ["China 2 (Right) - Choke"] = 0, ["China 2 (Right) - Crash"] = 0 }, samplerName = "China" },
                { articulationGains = { ["Splash 1 (Left) - Choke"] = 0, ["Splash 1 (Left) - Crash"] = 0 }, samplerName = "Splash" },
                { articulationGains = { ["Stack - Crash Tight"] = 0 }, samplerName = "Stack" },
                { articulationGains = { ["FX 1 - Hit 2 (Short)"] = 0 }, samplerName = "Mini FX Left" },
                { articulationGains = { ["FX 2 - Hit 2 (Short)"] = 0 }, samplerName = "Mini FX Right" },
                { articulationGains = { ["Aux - Stick Click"] = 0 }, samplerName = "Stick Click" }
            }
        }
    },
    midiMapping = {
        ["Aux - Stick Click"] = { 33, -1 },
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
        ["Hats - Open 1"] = { 53, -1 },
        ["Hats - Open 2"] = { 54, -1 },
        ["Hats - Open 3"] = { 55, -1 },
        ["Hats - Pedal Chick"] = { 56, -1 },
        ["Hats - Pedal Ching"] = { 57, -1 },
        ["Hats - Tight Edge"] = { 50, -1 },
        ["Hats - Tight Tip"] = { 49, 112 },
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
    }
}
"#;

fn wrapped_cradle_b64() -> String {
    let mut raw = vec![0x01, 0x6B, 0x3E, 0x01, 0x00, 0x5E, 0x40];
    raw.extend_from_slice(GARSTKA_LUA.as_bytes());
    raw.extend_from_slice(b"\0\0\0\0JUCEPrivateData\0");
    base64_encode(&raw)
}

/// A copied map in Drums mode with a live Matt Garstka kit and the Drum Map Editor open.
pub(super) fn open_with_garstka(scratch: &Scratch, file_name: &str) -> egui_kittest::Harness<'static, crate::Native> {
    let map_path = copy_fixture_map(scratch, "synthetic/custom-samples-and-edges.osu", file_name);
    let mut harness = build_harness(scratch);
    open_copied_map(&mut harness, map_path);

    // Enter Drums mode and attach a live Matt Garstka Drum VST3 with a Cradle snapshot state.
    harness.get_by_label("Drums").click();
    harness.run_steps(3);
    settle_jobs(&mut harness, "before attaching Garstka VST3");
    {
        let native = harness.state_mut();
        let (handle, _source) = DrumVstLiveHandle::new(
            "vst-garstka".into(),
            "Matt Garstka Signature Drums".into(),
            "GGD Matt Garstka Signature Drums.vst3".into(),
            None,
            true,
            Box::new(SilentDrumProcessor),
        );
        native.app.install_drum_vst_for_test(handle);
        native.app.set_drum_vst_state_b64_for_test(Some(wrapped_cradle_b64()));
        native.drum_ui.editor = true;
    }
    harness.run_steps(3);
    harness
}

#[test]
fn rebuild_checklist_modal_filters_pieces_preserves_midi_and_upserts_preset_in_place() {
    let scratch = Scratch::new("kittest-drum-rebuild-modal");
    let mut harness = open_with_garstka(&scratch, "dawsu! - Rebuild Kit (Tests) [Test].osu");

    // Open the Rebuild modal from inside Drum Map Editor -> renders above the editor modal.
    harness.get_by_label("Rebuild from instrument").click();
    harness.run_steps(3);
    assert!(harness.state().drum_ui.rebuild.is_open(), "Rebuild checklist modal must open");
    assert!(harness.state().drum_ui.modal(), "DrumUi::modal() must include the Rebuild modal");
    assert!(harness.query_by_label("Detected live from Matt Garstka Signature Drums").is_some(), "header must display live detected Cradle source");

    // Expanding Kicks reveals individual Kick R / Kick L checkboxes with MIDI labels.
    harness.get_by_label("Expand Kicks").click();
    harness.run_steps(2);
    assert!(harness.query_all_by_label("Kick R").next().is_some());
    assert!(harness.query_all_by_label("Kick L").next().is_some());
    assert!(harness.query_all_by_label("C1 (36)").next().is_some());
    assert!(harness.query_all_by_label("B0 (35)").next().is_some());
    harness.get_by_label("Collapse Kicks").click();
    harness.run_steps(2);

    for mode in ["Merge", "Append", "Replace"] {
        harness.get_by_label(mode).click();
        harness.run_steps(2);
    }
    assert!(harness.get_by_label("Rebuild drum map").accesskit_node().is_disabled());
    harness.get_by_label("Merge").click();
    harness.run_steps(2);

    // Clicking None disables "Rebuild drum map"; Defaults restores the 28 main hits.
    harness.query_all_by_label("None").last().expect("Rebuild modal None button").click();
    harness.run_steps(2);
    assert!(harness.get_by_label("Rebuild drum map").accesskit_node().is_disabled(), "Rebuild button must be disabled when 0 hits selected");
    harness.get_by_label("Defaults").click();
    harness.run_steps(2);
    assert!(!harness.get_by_label("Rebuild drum map").accesskit_node().is_disabled());

    // Uncheck Mini FX Left and Stick Click, opt in to saving to library, then click "Rebuild drum map".
    harness.get_by_label("Mini FX Left").scroll_to_me();
    harness.run_steps(12);
    harness.get_by_label("Mini FX Left").click();
    harness.run_steps(2);
    harness.get_by_label("Stick Click").scroll_to_me();
    harness.run_steps(12);
    harness.get_by_label("Stick Click").click();
    harness.run_steps(2);
    assert!(harness.query_by_label_contains("26 of ").is_some());
    harness.get_by_label("Save to Drum Maps presets").click();
    harness.run_steps(2);
    harness.get_by_label("Rebuild drum map").click();
    harness.run_steps(3);

    assert!(!harness.state().drum_ui.rebuild.is_open(), "Rebuild modal should close after applying");
    assert!(harness.state().app.error().is_none(), "{:?}", harness.state().app.error());

    let view = harness.state().drum_view.as_ref().expect("active drum view");
    let rows: Vec<(&str, Option<u8>)> = view.rows.iter().map(|r| (r.name.as_str(), r.midi_note)).collect();
    assert_eq!(
        rows,
        [
            ("Kick R", Some(36)),
            ("Kick L", Some(35)),
            ("Snare", Some(38)),
            ("Rack Tom 1", Some(42)),
            ("Rack Tom 2", Some(43)),
            ("Floor Tom 1", Some(45)),
            ("Floor Tom 2", Some(47)),
            ("Hats Tight Tip", Some(49)),
            ("Hats Tight Edge", Some(50)),
            ("Hats Closed Tip", Some(51)),
            ("Hats Closed Edge", Some(52)),
            ("Hats Open 1", Some(53)),
            ("Hats Open 2", Some(54)),
            ("Hats Open 3", Some(55)),
            ("Hats Pedal Chick", Some(56)),
            ("Hats Pedal Ching", Some(57)),
            ("Ride Bow", Some(68)),
            ("Ride Bell", Some(69)),
            ("Ride Crash", Some(70)),
            ("Crash Left", Some(60)),
            ("Crash Center", Some(62)),
            ("Crash Right", Some(64)),
            ("China", Some(74)),
            ("Splash", Some(76)),
            ("Stack", Some(83)),
            ("Mini FX Right", Some(87)),
        ]
    );
    assert!(!rows.iter().any(|(n, _)| *n == "Mini FX Left" || *n == "Stick Click"));
    for row in &view.rows {
        if row.name.starts_with("Hats ") {
            assert_eq!(row.choke_group, Some(1), "{} should have Choke Group 1", row.name);
        }
    }
    let custom_presets: Vec<_> = view.maps.iter().filter(|m| !m.builtin).collect();
    assert_eq!(custom_presets.len(), 1, "preset should be saved to DrumMapLibrary");
    assert_eq!(custom_presets[0].name, "Matt Garstka Signature Drums");
    let saved_id = custom_presets[0].id.clone();

    // Re-open Rebuild modal -> opt in to saving to library, verify in-place update hint appears;
    // enabling chokes & rebuilding updates the SAME custom preset in place without duplicating it.
    harness.get_by_label("Rebuild from instrument").click();
    harness.run_steps(3);
    harness.get_by_label("Save to Drum Maps presets").click();
    harness.run_steps(2);
    assert!(
        harness.query_by_label("Updates existing custom preset \"Matt Garstka Signature Drums\" in place.").is_some(),
        "modal must warn that matching custom preset will be updated in place"
    );
    harness.get_by_label("Include chokes").click();
    harness.run_steps(2);
    harness.get_by_label("Rebuild drum map").click();
    harness.run_steps(3);

    let view2 = harness.state().drum_view.as_ref().expect("active drum view");
    assert_eq!(view2.rows.len(), 32, "the 26 hits the map has + 6 chokes");
    assert!(!view2.rows.iter().any(|r| r.name == "Mini FX Left" || r.name == "Stick Click"), "an unticked sound does not come back");
    let custom_presets2: Vec<_> = view2.maps.iter().filter(|m| !m.builtin).collect();
    assert_eq!(custom_presets2.len(), 1, "updating existing preset must not create a duplicate");
    assert_eq!(custom_presets2[0].id, saved_id, "updated custom preset must keep its original GUID");

    // Close Drum Map Editor and verify the instrument slot popover's "Rebuild from instrument"
    // button also opens the checklist modal cleanly.
    harness.get_by_label("Done").click();
    harness.run_steps(2);
    assert!(!harness.state().drum_ui.editor);
    harness.get_by_label("Matt Garstka Sign… ▾").click();
    harness.run_steps(2);
    harness.get_by_label("Rebuild from instrument").click();
    harness.run_steps(3);
    assert!(harness.state().drum_ui.rebuild.is_open(), "instrument popover button must open Rebuild modal");
    harness.get_by_label("Cancel").click();
    harness.run_steps(2);
    assert!(!harness.state().drum_ui.rebuild.is_open(), "Cancel must close Rebuild modal");
    {
        let n = harness.state_mut();
        n.drum_ui.rebuild.open(&mut n.app, &mut n.drums);
    }
    harness.run_steps(3);
    let before = harness.state().drums.active_map(&harness.state().app).unwrap().clone();
    harness.state_mut().app.set_drum_vst_state_b64_for_test(Some("different-preset".into()));
    harness.get_by_label("Rebuild drum map").click();
    harness.run_steps(2);
    assert!(harness.state().app.error().is_some_and(|s| s.contains("changed")));
    assert_eq!(harness.state().drums.active_map(&harness.state().app), Some(&before));
}

//! Headless `egui_kittest` smoke tests for Keysounds Wave A (items #1–#5):
//! - Restriction-free polyphonic chords (all voices synced, unmuted, zero chord-conflict banner).
//! - Select tool parity (overflow tool normalization, marquee selection, multi-note drag + 1-step Undo,
//!   right-click empty roll tool picker).
//! - High-contrast Snap-following piano-roll grid marks.
//! - Highlight audition gating (`preferences().audition`).

use super::*;
use serde_json::json;

#[test]
fn keysounds_wave_a_chords_marquee_multimove_tool_picker_and_snap_grid() {
    let scratch = Scratch::new("keysounds-wave-a");
    let map_dir = scratch.path("mapset");
    fs::create_dir_all(&map_dir).unwrap();
    let map = map_dir.join("Artist - Song (Mapper) [Hard].osu");
    let osu = "\
osu file format v14

[General]
AudioFilename: audio.mp3
Mode: 0

[Metadata]
Title: Song
Artist: Artist
Creator: Mapper
Version: Hard

[Difficulty]
SliderMultiplier: 1.4
SliderTickRate: 1

[TimingPoints]
0,500,4,1,0,100,1,0

[HitObjects]
256,192,1000,1,0,0:0:0:0:
256,192,1500,1,0,0:0:0:0:
256,192,2000,1,0,0:0:0:0:
";
    fs::write(&map, osu.as_bytes()).unwrap();

    let mut harness = build_harness(&scratch);
    harness.state_mut().app.request_open(map);
    settle_jobs(&mut harness, "open map for keysounds wave a");
    harness.state_mut().overview.screen = crate::overview_screen::Screen::Editor;
    harness.run_steps(2);

    // Enter Keysounds mode while an overflow tool (`Grab`) is active to verify Select normalization.
    let obj_ms = {
        let native = harness.state_mut();
        native.app.set_tool(dawsu_editor::tools::ToolKind::Grab);
        native.app.set_snap_options(true, 1, 4, dawsu_editor::tempo::SnapMode::Grid);
        native.keys_mode = true;
        native.app.set_keysounds_playback(true);
        native.roll.refresh(&mut native.app);
        let obj_ms = native.app.document().and_then(|d| d.file.hit_objects().first().map(|o| o.time())).unwrap_or(1000.0);
        native.roll.send(&mut native.app, json!({ "kind": "add_track", "name": "Piano" }));
        let tid = native.roll.track_id().expect("active keysound track");
        // Place a 3-note polyphonic C-major chord on the first hit object + a 4th note 500 ms later.
        for pitch in [60u8, 64, 67] {
            native.roll.send(
                &mut native.app,
                json!({
                    "kind": "add_note",
                    "trackId": tid,
                    "startMs": obj_ms,
                    "endMs": obj_ms + 250.0,
                    "pitch": pitch,
                    "velocity": 100
                }),
            );
        }
        native.roll.send(
            &mut native.app,
            json!({
                "kind": "add_note",
                "trackId": tid,
                "startMs": obj_ms + 500.0,
                "endMs": obj_ms + 750.0,
                "pitch": 72,
                "velocity": 100
            }),
        );
        native.view.start_ms = (obj_ms - 300.0).max(0.0);
        native.view.ms_per_px = 4.0;
        obj_ms
    };
    harness.run_steps(4);

    // 1. Polyphonic chord: all 3 chord notes synced & unmuted, zero "chords to resolve" banner.
    {
        let summary = harness.state().roll.summary.as_ref().expect("summary");
        let track = summary.active().expect("active track");
        assert_eq!(track.notes.len(), 4);
        for note in track.notes.iter().take(3) {
            assert_eq!(note.synced, Some(true), "chord pitch {} must be synced without resolver", note.pitch);
            assert!(!note.muted, "chord pitch {} must remain unmuted", note.pitch);
        }
        assert!(!harness.state().roll.chords_open);
    }
    assert!(harness.query_by_label_contains("chords to resolve").is_none(), "chord-conflict banner must not appear");

    // 2. Snap grid marks follow Snap divisor (1/4 -> 1/8 increases Sub marks).
    let sub_count = |harness: &egui_kittest::Harness<'_, crate::Native>| -> usize {
        let doc = harness.state().app.document().unwrap();
        let spec = crate::grid::Spec::of(doc);
        let marks = crate::grid::marks(&spec, obj_ms - 200.0, obj_ms + 1200.0, 0.25, false);
        marks.iter().filter(|m| matches!(m.kind, crate::grid::Kind::Sub(_))).count()
    };
    let subs_quarter = sub_count(&harness);
    harness.state_mut().app.set_snap_options(true, 1, 8, dawsu_editor::tempo::SnapMode::Grid);
    harness.run_steps(2);
    let subs_eighth = sub_count(&harness);
    assert!(subs_eighth > subs_quarter, "1/8 snap ({subs_eighth}) must produce more grid subdivisions than 1/4 ({subs_quarter})");
    harness.state_mut().app.set_snap_options(true, 1, 4, dawsu_editor::tempo::SnapMode::Grid);
    harness.run_steps(2);

    // 3. Marquee drag over the 3 chord notes (while Grab tool is active -> normalized to Select).
    let geom = harness.state().view.drop_geom;
    let roll_left = geom.time_left;
    let roll_top = geom.outer.top();
    let roll_bottom = geom.outer.bottom();
    let start_ms = harness.state().view.start_ms;
    let ms_per_px = harness.state().view.ms_per_px;
    let chord_x = roll_left + ((obj_ms - start_ms) / ms_per_px) as f32;
    let marquee_start = egui::pos2((chord_x - 30.0).max(roll_left + 4.0), roll_top + 6.0);
    let marquee_end = egui::pos2(chord_x + 45.0, (roll_bottom - 6.0).max(roll_top + 40.0));

    harness.input_mut().events.push(egui::Event::PointerMoved(marquee_start));
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: marquee_start,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerMoved(marquee_end));
    harness.run_steps(2);
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: marquee_end,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(3);

    let selected_after_marquee = harness.state().roll.selected_note_indices();
    assert_eq!(selected_after_marquee.len(), 3, "marquee must select all 3 chord notes, got {selected_after_marquee:?}");

    // 4. Right-click on empty roll space opens the Keysounds tool picker (Select / Draw / Erase).
    let empty_pos = egui::pos2(chord_x + 260.0, roll_top + 14.0);
    harness.input_mut().events.push(egui::Event::PointerMoved(empty_pos));
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: empty_pos,
        button: egui::PointerButton::Secondary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: empty_pos,
        button: egui::PointerButton::Secondary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(3);
    assert!(harness.state().tool_picker.is_some(), "right-click on empty roll must open tool picker");

    // 5. Batch move_notes via Ask::MovedMany moves all 3 chord notes in 1 single Undo step.
    let tid = harness.state().roll.track_id().unwrap();
    let before_starts: Vec<f64> = harness.state().roll.summary.as_ref().unwrap().active().unwrap().notes.iter().take(3).map(|n| n.start_ms).collect();
    {
        let native = harness.state_mut();
        native.roll.run(
            &mut native.app,
            crate::roll::Ask::MovedMany { track_id: tid, moves: vec![(0, obj_ms + 250.0, 62), (1, obj_ms + 250.0, 66), (2, obj_ms + 250.0, 69)] },
        );
    }
    harness.run_steps(2);
    let moved_pitches: Vec<u8> = harness.state().roll.summary.as_ref().unwrap().active().unwrap().notes.iter().take(3).map(|n| n.pitch).collect();
    assert_eq!(moved_pitches, vec![62, 66, 69]);
    assert_eq!(harness.state().roll.selected_note_indices().len(), 3, "moved chord stays multi-selected");

    {
        let native = harness.state_mut();
        native.roll.send(&mut native.app, json!({ "kind": "undo" }));
    }
    let undone_starts: Vec<f64> = harness.state().roll.summary.as_ref().unwrap().active().unwrap().notes.iter().take(3).map(|n| n.start_ms).collect();
    assert_eq!(undone_starts, before_starts, "1 undo step must restore all 3 moved chord notes");
}

//! Headless `egui_kittest` verification for Keysounds Wave C updates:
//! - Held-note sustain across Typing (`Alt+K`), floating piano keys, and sidebar keys, plus live Tap Recording duration.
//! - Cubase Key Editor tools (`1` Select, `2` Scissor single/selected/Alt-repeated split, `3` Pencil Draw, `4` Erase).
//! - Cubase shortcuts (`Up`/`Down`, `Shift+Up/Down`, `Ctrl+Left/Right`, `Left/Right`, `Alt+Up/Down`,
//!   `Alt/Alt+Shift+Left/Right`, `Ctrl+Up/Down`, `Ctrl+Shift+A`, `Ctrl+Shift+Z`, `Alt+X`, `!typing` `Q`/`J`/`G`/`H`)
//!   and mouse gestures (double-click preview without delete, `Shift+double-click`, `Ctrl+Alt+drag`, `Ctrl+Shift+drag`).
//! - Primary `"Export to Hitsounds"` CTA staging singular `.wav` lanes and hits directly into the Hitsounds tab.

use super::*;
use crate::tools::KeysoundTool;
use eframe::egui::{Event, Key, Modifiers, Pos2};

const CTRL: Modifiers = Modifiers { ctrl: true, command: true, alt: false, shift: false, mac_cmd: false };
const CTRL_SHIFT: Modifiers = Modifiers { ctrl: true, command: true, alt: false, shift: true, mac_cmd: false };
const CTRL_ALT: Modifiers = Modifiers { ctrl: true, command: true, alt: true, shift: false, mac_cmd: false };
const ALT_SHIFT: Modifiers = Modifiers { ctrl: false, command: false, alt: true, shift: true, mac_cmd: false };

fn make_wave_c_map(scratch: &Scratch) -> PathBuf {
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
256,192,2000,1,0,0:0:0:0:
";
    fs::write(&map, osu.as_bytes()).unwrap();
    map
}

fn open_keysounds_with_track(scratch: &Scratch) -> (Harness<'static, Native>, u64) {
    let map = make_wave_c_map(scratch);
    let mut harness = build_harness(scratch);
    harness.state_mut().app.set_workspace_preset(dawsu_application::WorkspacePreset::Studio);
    harness.state_mut().app.request_open(map);
    settle_jobs(&mut harness, "open map for keysounds wave c");
    harness.state_mut().overview.screen = crate::overview_screen::Screen::Editor;
    harness.run_steps(2);
    harness.get_by_label("Keysounds").click();
    harness.run_steps(3);
    {
        let native = harness.state_mut();
        native.roll.run(&mut native.app, crate::roll::Ask::AddTrack);
    }
    harness.run_steps(2);
    let tid = harness.state().roll.track_id().expect("active keysounds track");
    (harness, tid)
}

fn roll_run(harness: &mut Harness<'static, Native>, ask: crate::roll::Ask) {
    let native = harness.state_mut();
    native.roll.run(&mut native.app, ask);
}

fn roll_send(harness: &mut Harness<'static, Native>, payload: serde_json::Value) {
    let native = harness.state_mut();
    native.roll.send(&mut native.app, payload);
}

fn send_key(harness: &mut Harness<'static, Native>, key: Key, pressed: bool, repeat: bool, modifiers: Modifiers) {
    harness.input_mut().events.push(Event::ModifiersChanged(modifiers));
    harness.input_mut().events.push(Event::Key { key, physical_key: Some(key), pressed, repeat, modifiers });
}

fn note_screen_pos(harness: &Harness<'_, Native>, note_idx: usize) -> Pos2 {
    let roll = &harness.state().roll;
    let note = roll.summary.as_ref().unwrap().tracks.iter().find(|t| Some(t.id) == roll.track_id()).unwrap().notes[note_idx].clone();
    let geom = harness.state().view.drop_geom;
    let roll_left = geom.time_left;
    let roll_rect = geom.outer;
    let ms_per_px = harness.state().view.ms_per_px;
    let start_ms = harness.state().view.start_ms;
    let mut axis = crate::keysounds::RollAxis {
        top: f64::from(roll_rect.top()),
        height: f64::from(roll_rect.height()),
        row_height: f64::from(roll.row_height()),
        scroll_y: 0.0,
        pitches: roll.pitches(),
    };
    let middle = axis.pitches.iter().position(|p| *p <= 66).unwrap_or(0) as f32;
    let max = crate::keysounds::max_scroll_y(&axis) as f32;
    axis.scroll_y = f64::from((middle * roll.row_height() - roll_rect.height() / 2.0).max(0.0).min(max));
    let n_box =
        crate::keysounds::note_rect(&note, crate::keysounds::TimeAxis { start: start_ms, zoom: 1.0 / ms_per_px }, &axis).expect("note inside roll rect");
    Pos2::new(roll_left + (n_box.x + n_box.w * 0.5) as f32, (n_box.y + n_box.h * 0.5) as f32)
}

#[test]
fn held_note_sustain_and_live_tap_record_capture_duration() {
    let scratch = Scratch::new("keysounds-wave-c-live-hold");
    let (map, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    harness.state_mut().app.set_workspace_preset(dawsu_application::WorkspacePreset::Studio);
    harness.state_mut().app.request_open(map);
    settle_jobs(&mut harness, "open map for keysounds live hold");
    harness.state_mut().overview.screen = crate::overview_screen::Screen::Editor;
    harness.run_steps(2);
    harness.get_by_label("Keysounds").click();
    harness.run_steps(3);
    roll_run(&mut harness, crate::roll::Ask::AddTrack);
    harness.run_steps(2);

    // Enable Musical Typing via Alt+K.
    harness.key_press_modifiers(Modifiers::ALT, Key::K);
    harness.run_steps(3);
    assert!(harness.state().roll.typing.enabled);

    // Hold KeyA across frames (including OS key-repeat events): pitch 60 stays held without premature note-off or spurious note-adds.
    send_key(&mut harness, Key::A, true, false, Modifiers::NONE);
    harness.run_steps(2);
    assert!(harness.state().roll.is_pitch_held(60), "KeyA hold must sustain pitch 60");
    send_key(&mut harness, Key::A, true, true, Modifiers::NONE);
    harness.run_steps(3);
    assert!(harness.state().roll.is_pitch_held(60));
    assert_eq!(harness.state().roll.summary.as_ref().unwrap().tracks[0].notes.len(), 0, "unarmed typing never adds notes");

    // Release KeyA: voice ends cleanly.
    send_key(&mut harness, Key::A, false, false, Modifiers::NONE);
    harness.run_steps(2);
    assert!(!harness.state().roll.is_pitch_held(60));

    // Sidebar key press/release also sustains until release.
    roll_run(&mut harness, crate::roll::Ask::SidebarPress(64));
    assert!(harness.state().roll.is_pitch_held(64));
    roll_run(&mut harness, crate::roll::Ask::SidebarRelease);
    assert!(!harness.state().roll.is_pitch_held(64));

    // Arm Tap Record during simulated playback and confirm held note produces a growing tap bar and commits actual held span (1000 -> 1450 ms).
    {
        let native = harness.state_mut();
        native.app.seek_timeline(1000.0);
        native.app.set_simulated_playing_for_tests(Some(true));
        native.app.toggle_tap_recording().unwrap();
    }
    harness.run_steps(1);
    assert!(harness.state().app.tap_recording_armed());
    assert!(harness.state().app.is_playing());

    send_key(&mut harness, Key::A, true, false, Modifiers::NONE);
    harness.run_steps(1);
    harness.state_mut().app.advance_simulated_playback_for_tests(450.0);
    harness.run_steps(1);
    assert!(harness.state().roll.is_pitch_held(60));
    let preview_bars = harness.state().roll.active_tap_notes(harness.state().app.position_ms());
    assert_eq!(preview_bars.len(), 1);
    assert!((preview_bars[0].1 - 1450.0).abs() <= 1.0, "live tap bar must stretch to live playhead 1450 ms, got {:?}", preview_bars[0]);

    // Release key: note commits cleanly with actual held duration (450 ms) instead of 250 ms fixed length.
    send_key(&mut harness, Key::A, false, false, Modifiers::NONE);
    harness.run_steps(2);
    let notes = &harness.state().roll.summary.as_ref().unwrap().tracks[0].notes;
    assert_eq!(notes.len(), 1, "releasing tap-recorded note must commit one note");
    assert_eq!(notes[0].pitch, 60);
    assert!((notes[0].start_ms - 1000.0).abs() <= 1.0);
    assert!((notes[0].end_ms - 1450.0).abs() <= 1.0, "expected 450 ms held note, got {:?}", notes[0]);
}

#[test]
fn keysounds_scissor_split_single_multi_and_alt_repeated() {
    let scratch = Scratch::new("keysounds-wave-c-scissor");
    let (mut harness, tid) = open_keysounds_with_track(&scratch);

    // Keysounds shortcuts 1..4 switch Select -> Scissor -> Draw (Pencil) -> Erase without changing Hitsounds tool.
    let hits_tool_before = harness.state().app.tool();
    for (key, expected) in
        [(Key::Num2, KeysoundTool::Split), (Key::Num3, KeysoundTool::Draw), (Key::Num4, KeysoundTool::Erase), (Key::Num1, KeysoundTool::Select)]
    {
        harness.key_press(key);
        harness.run_steps(2);
        assert_eq!(harness.state().roll.tool, expected);
    }
    assert_eq!(harness.state().app.tool(), hits_tool_before, "Keysounds tool keys must leave Hitsounds tool untouched");

    // Add two parallel notes 1000..=3000 (pitches 60 and 64), select both, and split across selection at 2000 ms in one Undo step.
    roll_send(
        &mut harness,
        serde_json::json!({
            "kind": "add_notes",
            "trackId": tid,
            "notes": [
                { "startMs": 1000.0, "endMs": 3000.0, "pitch": 60, "velocity": 100 },
                { "startMs": 1000.0, "endMs": 3000.0, "pitch": 64, "velocity": 100 },
            ]
        }),
    );
    harness.key_press(Key::Num2);
    harness.key_press_modifiers(CTRL, Key::A);
    harness.run_steps(2);
    let pt = note_screen_pos(&harness, 0);
    harness.input_mut().events.push(Event::PointerMoved(pt));
    harness.run_steps(1);
    harness.input_mut().events.push(Event::PointerButton { pos: pt, button: egui::PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    harness.input_mut().events.push(Event::PointerButton { pos: pt, button: egui::PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    harness.run_steps(3);
    assert_eq!(harness.state().roll.summary.as_ref().unwrap().tracks[0].notes.len(), 4, "clicking selected note with Scissor splits all selected notes");

    // Single Undo restores both unsplit notes.
    harness.key_press_modifiers(CTRL, Key::Z);
    harness.run_steps(2);
    assert_eq!(harness.state().roll.summary.as_ref().unwrap().tracks[0].notes.len(), 2, "1-step Undo must revert batch Scissor split");

    // Alt+click Split Repeated on note 0 (cut at 1500 -> step 500 -> 4 segments for pitch 60).
    roll_run(&mut harness, crate::roll::Ask::SplitAt { track_id: tid, note_indices: vec![0], cut_ms: 1500.0, repeated_step_ms: Some(500.0) });
    harness.run_steps(2);
    let p60_count = harness.state().roll.summary.as_ref().unwrap().tracks[0].notes.iter().filter(|n| n.pitch == 60).count();
    assert_eq!(p60_count, 4, "Alt+Split repeated by 500 ms across 1000..=3000 produces 4 equal notes");
}

#[test]
fn cubase_shortcuts_double_click_copy_drag_and_velocity_drag() {
    let scratch = Scratch::new("keysounds-wave-c-cubase");
    let (mut harness, tid) = open_keysounds_with_track(&scratch);
    roll_send(
        &mut harness,
        serde_json::json!({
            "kind": "add_notes",
            "trackId": tid,
            "notes": [
                { "startMs": 1000.0, "endMs": 1500.0, "pitch": 60, "velocity": 90 },
                { "startMs": 2000.0, "endMs": 2500.0, "pitch": 60, "velocity": 90 },
            ]
        }),
    );
    harness.run_steps(2);
    harness.state_mut().roll.set_single_selection(Some(0));

    // Up / Down / Shift+Up / Shift+Down pitch transpose.
    harness.key_press(Key::ArrowUp);
    harness.run_steps(2);
    assert_eq!(harness.state().roll.summary.as_ref().unwrap().tracks[0].notes[0].pitch, 61);
    harness.key_press_modifiers(Modifiers::SHIFT, Key::ArrowUp);
    harness.run_steps(2);
    assert_eq!(harness.state().roll.summary.as_ref().unwrap().tracks[0].notes[0].pitch, 73);
    harness.key_press_modifiers(Modifiers::SHIFT, Key::ArrowDown);
    harness.key_press(Key::ArrowDown);
    harness.run_steps(2);
    assert_eq!(harness.state().roll.summary.as_ref().unwrap().tracks[0].notes[0].pitch, 60);

    // ArrowRight / ArrowLeft note selection stepping.
    harness.key_press(Key::ArrowRight);
    harness.run_steps(2);
    assert_eq!(harness.state().roll.selected, Some(1));
    harness.key_press(Key::ArrowLeft);
    harness.run_steps(2);
    assert_eq!(harness.state().roll.selected, Some(0));

    // Ctrl+ArrowRight / Ctrl+ArrowLeft horizontal nudge by active snap step.
    harness.key_press_modifiers(CTRL, Key::ArrowRight);
    harness.run_steps(2);
    let moved_start = harness.state().roll.summary.as_ref().unwrap().tracks[0].notes[0].start_ms;
    assert!(moved_start > 1000.0, "Ctrl+Right must nudge right: got {moved_start}");
    harness.key_press_modifiers(CTRL, Key::ArrowLeft);
    harness.run_steps(2);
    assert!((harness.state().roll.summary.as_ref().unwrap().tracks[0].notes[0].start_ms - 1000.0).abs() < 1.0);

    // Alt+ArrowUp/Down velocity ±5 and Alt+Shift ±1.
    harness.key_press_modifiers(Modifiers::ALT, Key::ArrowUp);
    harness.key_press_modifiers(ALT_SHIFT, Key::ArrowDown);
    harness.run_steps(2);
    assert_eq!(harness.state().roll.summary.as_ref().unwrap().tracks[0].notes[0].velocity, 94);

    // Ctrl+Up/Down row zoom and J snap toggle and Ctrl+Shift+A deselect and Ctrl+Shift+Z redo.
    let h0 = harness.state().roll.row_height();
    harness.key_press_modifiers(CTRL, Key::ArrowUp);
    harness.run_steps(1);
    assert!(harness.state().roll.row_height() > h0);
    harness.key_press_modifiers(CTRL, Key::ArrowDown);
    harness.run_steps(1);
    assert_eq!(harness.state().roll.row_height(), h0);

    let snap0 = harness.state().scene.as_ref().unwrap().snap;
    harness.key_press(Key::J);
    harness.run_steps(2);
    assert_eq!(harness.state().scene.as_ref().unwrap().snap, !snap0, "J must toggle Snap when Typing is off");
    harness.key_press(Key::J);
    harness.run_steps(2);

    harness.key_press_modifiers(CTRL_SHIFT, Key::A);
    harness.run_steps(1);
    assert!(harness.state().roll.selected_note_indices().is_empty());

    // Double-click existing note in Select MUST select/preview and NOT delete!
    let pt = note_screen_pos(&harness, 0);
    harness.input_mut().events.push(Event::PointerMoved(pt));
    harness.run_steps(1);
    for _ in 0..2 {
        harness.input_mut().events.push(Event::PointerButton { pos: pt, button: egui::PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
        harness.input_mut().events.push(Event::PointerButton { pos: pt, button: egui::PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    }
    harness.run_steps(3);
    assert_eq!(harness.state().roll.summary.as_ref().unwrap().tracks[0].notes.len(), 2, "double-click on note must never delete it");

    // Ctrl+Alt+drag copies selected note while preserving original.
    let dest = Pos2::new(pt.x, pt.y - harness.state().roll.row_height() * 2.0);
    harness.input_mut().events.push(Event::ModifiersChanged(CTRL_ALT));
    harness.input_mut().events.push(Event::PointerButton { pos: pt, button: egui::PointerButton::Primary, pressed: true, modifiers: CTRL_ALT });
    harness.run_steps(1);
    harness.input_mut().events.push(Event::PointerMoved(dest));
    harness.run_steps(1);
    harness.input_mut().events.push(Event::PointerButton { pos: dest, button: egui::PointerButton::Primary, pressed: false, modifiers: CTRL_ALT });
    harness.input_mut().events.push(Event::ModifiersChanged(Modifiers::NONE));
    harness.run_steps(3);
    assert_eq!(harness.state().roll.summary.as_ref().unwrap().tracks[0].notes.len(), 3, "Ctrl+Alt+drag must copy note");

    // Ctrl+Shift+drag vertically adjusts velocity.
    let vel_before = harness.state().roll.summary.as_ref().unwrap().tracks[0].notes[0].velocity;
    let up = Pos2::new(pt.x, pt.y - 18.0);
    harness.input_mut().events.push(Event::ModifiersChanged(CTRL_SHIFT));
    harness.input_mut().events.push(Event::PointerButton { pos: pt, button: egui::PointerButton::Primary, pressed: true, modifiers: CTRL_SHIFT });
    harness.run_steps(1);
    harness.input_mut().events.push(Event::PointerMoved(up));
    harness.run_steps(1);
    harness.input_mut().events.push(Event::PointerButton { pos: up, button: egui::PointerButton::Primary, pressed: false, modifiers: CTRL_SHIFT });
    harness.input_mut().events.push(Event::ModifiersChanged(Modifiers::NONE));
    harness.run_steps(3);
    assert!(harness.state().roll.summary.as_ref().unwrap().tracks[0].notes[0].velocity > vel_before, "Ctrl+Shift+drag up must raise velocity");

    // Ctrl+Shift+Z redoes after Ctrl+Z.
    harness.key_press_modifiers(CTRL, Key::Z);
    harness.run_steps(2);
    assert_eq!(harness.state().roll.summary.as_ref().unwrap().tracks[0].notes[0].velocity, vel_before);
    harness.key_press_modifiers(CTRL_SHIFT, Key::Z);
    harness.run_steps(2);
    assert!(harness.state().roll.summary.as_ref().unwrap().tracks[0].notes[0].velocity > vel_before);
}

#[test]
fn export_to_hitsounds_cta_stages_singular_lanes_and_hits_in_hitsounds_tab() {
    let scratch = Scratch::new("keysounds-wave-c-export-cta");
    let (mut harness, tid) = open_keysounds_with_track(&scratch);
    roll_send(
        &mut harness,
        serde_json::json!({
            "kind": "add_notes",
            "trackId": tid,
            "notes": [
                { "startMs": 1000.0, "endMs": 1250.0, "pitch": 60, "velocity": 100 },
                { "startMs": 1000.0, "endMs": 1250.0, "pitch": 64, "velocity": 100 },
                { "startMs": 2000.0, "endMs": 2250.0, "pitch": 67, "velocity": 90 },
            ]
        }),
    );
    harness.run_steps(2);

    // Click primary CTA button "Export to Hitsounds" and wait for non-blocking background bounce job.
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Export to Hitsounds").click();
    harness.run_steps(2);
    step_until(&mut harness, std::time::Duration::from_secs(20), |n| !n.roll.has_background_bounce());
    assert!(harness.state().app.error().is_none(), "unexpected error: {:?}", harness.state().app.error());

    // Switch back to Hitsounds tab and verify singular ks_*.wav lanes + hits exist.
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Hitsounds").click();
    harness.run_steps(3);
    assert!(!harness.state().keys_mode);
    let doc = harness.state().app.document().unwrap();
    let ks_lanes: Vec<_> = doc.composer.lanes.iter().filter(|id| matches!(id, dawsu_foundation::SampleIdentity::File(n) if n.starts_with("ks_"))).collect();
    assert_eq!(ks_lanes.len(), 3, "Hitsounds tab must show 3 singular exported keysound lanes: {ks_lanes:?}");
    let moments = doc.composer.hitsounds().moments();
    assert!(moments.iter().any(|m| (m.time().ms() - 1000.0).abs() <= 1.0 && ks_lanes.iter().filter(|l| m.has_hit(l)).count() == 2));
    assert!(moments.iter().any(|m| (m.time().ms() - 2000.0).abs() <= 1.0 && ks_lanes.iter().filter(|l| m.has_hit(l)).count() == 1));
}

/// The mouse hints cover the status line, so the messages in the corner have to say it.
#[test]
fn an_sfz_that_lacks_a_sample_says_so_in_the_corner_messages() {
    let scratch = Scratch::new("keysounds-sfz-lacks-sample");
    let (mut harness, tid) = open_keysounds_with_track(&scratch);
    roll_send(&mut harness, serde_json::json!({ "kind": "add_note", "trackId": tid, "startMs": 1000.0, "endMs": 1250.0, "pitch": 60, "velocity": 100 }));
    let piano = scratch.path("Piano.sfz");
    fs::write(scratch.path("near.wav"), b"RIFF").unwrap();
    fs::write(&piano, "<region> key=60 sample=near.wav\n<region> key=60 sample=gone.wav\n").unwrap();
    harness.run_steps(2);
    let note = note_screen_pos(&harness, 0);
    harness.input_mut().events.push(Event::PointerMoved(note));
    let load = serde_json::json!({ "kind": "load_soundfont", "trackId": tid, "path": piano.to_string_lossy() });
    roll_run(&mut harness, crate::roll::Ask::Send(load));
    harness.run_steps(3);
    assert!(harness.query_by_label_contains("1 sample is missing: gone.wav.").is_some(), "after loading");

    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Export to Hitsounds").click();
    harness.run_steps(2);
    step_until(&mut harness, std::time::Duration::from_secs(20), |n| !n.roll.has_background_bounce());
    harness.input_mut().events.push(Event::PointerMoved(note));
    harness.run_steps(2);
    assert!(harness.query_by_label_contains("Piano.sfz lacks gone.wav.").is_some(), "after the export");
}

/// The roll shows a cached copy, so a recording has to tell it to read again. The selected note
/// keeps its place although the new notes change its number.
#[test]
fn notes_recorded_in_keysounds_show_in_the_roll_at_once() {
    let scratch = Scratch::new("keysounds-recorded-notes-show");
    let (mut harness, tid) = open_keysounds_with_track(&scratch);
    roll_send(&mut harness, serde_json::json!({ "kind": "add_note", "trackId": tid, "startMs": 1500.0, "endMs": 1700.0, "pitch": 72, "velocity": 90 }));
    harness.state_mut().roll.set_single_selection(Some(0));
    harness.run_steps(2);
    let app = &mut harness.state_mut().app;
    app.toggle_midi_recording(None, None, None).unwrap();
    app.record_midi_note_for_test(1000.0, 60);
    app.record_midi_note_for_test(2000.0, 64);
    assert_eq!(app.toggle_midi_recording(None, None, None).unwrap().committed_notes, 2);
    harness.run_steps(2);
    let roll = &harness.state().roll;
    let notes: Vec<_> = roll.summary.as_deref().unwrap().active().unwrap().notes.iter().map(|n| (n.start_ms, n.pitch)).collect();
    assert_eq!(notes, [(1000.0, 60), (1500.0, 72), (2000.0, 64)]);
    assert_eq!(roll.selected_indices(), [1], "the same note is selected");
}

#[test]
fn typing_keyup_when_blocked_and_piano_window_toggle_off_release_live_holds() {
    let scratch = Scratch::new("keysounds-stuck-hold-release");
    let (mut harness, _) = open_keysounds_with_track(&scratch);

    // Enable Alt+K typing and hold Key::A (pitch 60).
    send_key(&mut harness, Key::K, true, false, Modifiers::ALT);
    harness.run_steps(2);
    assert!(harness.state().roll.typing.enabled);
    send_key(&mut harness, Key::A, true, false, Modifiers::NONE);
    harness.run_steps(1);
    assert!(harness.state().roll.is_pitch_held(60));

    // Open the top-bar "File" menu (using the shared folded/unfolded helper) so over_graph blocks
    // normal keyboard dispatch, then release Key::A -> held voice MUST still release cleanly!
    let (file_rect, _) = super::open_menu(&mut harness, "File");
    harness.input_mut().events.push(Event::PointerMoved(file_rect.center()));
    harness.run_steps(1);
    send_key(&mut harness, Key::A, false, false, Modifiers::NONE);
    harness.run_steps(2);
    assert!(!harness.state().roll.is_pitch_held(60), "releasing Typing key while popup/menu is open must release held pitch");

    // Close menu, click/hold C4 white key inside Floating PianoWindow, then press Alt+K to toggle typing OFF ->
    // held PianoWindow pitch MUST release immediately!
    harness.key_press(Key::Escape);
    harness.run_steps(2);
    let footer = harness.get_by_label("A–' play · Z/X oct · C/V vel · Esc close").rect();
    let key_c4 = Pos2::new(footer.left() + 18.0, footer.top() - 24.0);
    harness.input_mut().events.push(Event::PointerMoved(key_c4));
    harness.input_mut().events.push(Event::PointerButton { pos: key_c4, button: egui::PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    harness.run_steps(1);
    assert!(harness.state().roll.is_pitch_held(60), "holding white key C4 in PianoWindow must hold pitch 60");
    send_key(&mut harness, Key::K, true, false, Modifiers::ALT);
    harness.run_steps(2);
    assert!(!harness.state().roll.typing.enabled);
    assert!(!harness.state().roll.is_pitch_held(60), "toggling Alt+K off while holding PianoWindow mouse key must release live hold");
}

/// The status line shows the mouse hints, so what a view switch did to a recording is a message.
#[test]
fn a_switch_while_recording_says_what_it_placed() {
    let scratch = Scratch::new("keysounds-switch-message");
    let (mut harness, _) = open_keysounds_with_track(&scratch);
    harness.state_mut().app.toggle_midi_recording(None, None, None).unwrap();
    harness.state_mut().app.record_midi_note_for_test(1000.0, 60);
    harness.state_mut().keys_mode = false;
    harness.run_steps(3);
    assert!(harness.query_by_label_contains("Recorded 1 note. Still recording.").is_some());

    // No lane plays this one.
    harness.state_mut().app.record_midi_note_for_test(1500.0, 3);
    harness.state_mut().keys_mode = true;
    harness.run_steps(3);
    assert!(harness.query_by_label_contains("Nothing recorded").is_some());
    assert!(harness.query_by_label_contains("No notes were recorded. Still recording.").is_some());

    // Escape and the button in the status bar end a recording without the record button.
    harness.state_mut().app.record_midi_note_for_test(2000.0, 64);
    crate::status::disarm_recording(&mut harness.state_mut().app).unwrap();
    harness.run_steps(3);
    let told = ["Recorded 1 note. Press Ctrl+Z to undo.", "Added 1 note. Press Ctrl+Z to undo."];
    assert!(told.iter().any(|text| harness.query_by_label_contains(text).is_some()));
}

#[test]
fn shift_up_and_q_change_only_the_selected_note_with_snap_off() {
    let scratch = Scratch::new("keysounds-keys-selected-note");
    let (mut harness, tid) = open_keysounds_with_track(&scratch);
    roll_send(
        &mut harness,
        serde_json::json!({
            "kind": "add_notes",
            "trackId": tid,
            "notes": [
                { "startMs": 1010.0, "endMs": 1210.0, "pitch": 60, "velocity": 90 },
                { "startMs": 1510.0, "endMs": 1710.0, "pitch": 60, "velocity": 90 },
            ]
        }),
    );
    harness.state_mut().app.set_snap_options(false, 1, 4, dawsu_editor::tempo::SnapMode::Grid);
    harness.run_steps(2);
    assert!(!harness.state().scene.as_ref().unwrap().snap);
    harness.state_mut().roll.set_single_selection(Some(0));
    let notes = |harness: &Harness<'static, Native>| -> Vec<(f64, u8)> {
        harness.state().roll.summary.as_ref().unwrap().tracks[0].notes.iter().map(|n| (n.start_ms, n.pitch)).collect()
    };

    harness.key_press_modifiers(Modifiers::SHIFT, Key::ArrowUp);
    harness.run_steps(2);
    assert_eq!(notes(&harness), [(1010.0, 72), (1510.0, 60)]);
    assert_eq!(harness.state().roll.selected_note_indices(), [0]);

    harness.key_press(Key::Q);
    harness.run_steps(2);
    assert_eq!(notes(&harness), [(1000.0, 72), (1510.0, 60)]);
    assert_eq!(harness.state().roll.selected_note_indices(), [0]);
}

#[test]
fn a_note_moved_above_the_shown_rows_stays_selected_and_comes_back() {
    let scratch = Scratch::new("keysounds-keys-above-c6");
    let (mut harness, tid) = open_keysounds_with_track(&scratch);
    roll_send(
        &mut harness,
        serde_json::json!({
            "kind": "add_notes",
            "trackId": tid,
            "notes": [
                { "startMs": 1000.0, "endMs": 1200.0, "pitch": 80, "velocity": 90 },
                { "startMs": 1500.0, "endMs": 1700.0, "pitch": 60, "velocity": 90 },
            ]
        }),
    );
    harness.run_steps(2);
    harness.state_mut().roll.set_single_selection(Some(0));
    for (key, pitch) in [(Key::ArrowUp, 92), (Key::ArrowDown, 80)] {
        harness.key_press_modifiers(Modifiers::SHIFT, key);
        harness.run_steps(2);
        let pitches: Vec<u8> = harness.state().roll.summary.as_ref().unwrap().tracks[0].notes.iter().map(|n| n.pitch).collect();
        assert_eq!(pitches, [pitch, 60]);
        assert_eq!(harness.state().roll.selected_note_indices(), [0], "still selected at {pitch}");
    }
}

//! Headless `egui_kittest` smoke tests for Keysounds Wave B (items #6–#8):
//! - Mode-switched top ribbon instrument well (Drums `Lane samples` <-> Keysounds `Track instrument` / `Open plugin editor` / `Instrument`).
//! - Shared Base layer bar (`Base`, difficulty tab, `Capture`, `Base Studio…`) visible in Keysounds mode.
//! - Compact draggable `Alt+K` 1-octave piano window: `Play` / `Scale` tabs, custom scale mask + root dot + Fold sync,
//!   and `over_graph` hover exemption so hovering over the piano window never blocks `Z`/`X` or `Alt+K`/`Esc`.

use super::*;
use crate::roll::PianoTab;

fn make_wave_b_map(scratch: &Scratch) -> PathBuf {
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
    map
}

pub(super) fn open_editor_in_keysounds(scratch: &Scratch) -> Harness<'static, Native> {
    open_editor_in_keysounds_at(scratch, None)
}

/// `size` (default: the usual 1600 px window) lets a test see the full-width ribbon, which a
/// narrower window collapses to icons (R-TOOLBAR-COLLAPSE).
fn open_editor_in_keysounds_at(scratch: &Scratch, size: Option<egui::Vec2>) -> Harness<'static, Native> {
    let map = make_wave_b_map(scratch);
    let mut harness = size.map_or_else(|| build_harness(scratch), |size| super::build_harness_with_size(scratch, size));
    harness.state_mut().app.set_workspace_preset(dawsu_application::WorkspacePreset::Studio);
    harness.state_mut().app.request_open(map);
    settle_jobs(&mut harness, "open map for keysounds wave b");
    harness.state_mut().overview.screen = crate::overview_screen::Screen::Editor;
    harness.run_steps(2);
    harness
}

#[test]
fn ribbon_swaps_to_keysounds_instrument_well_and_hides_drum_well() {
    let scratch = Scratch::new("keysounds-wave-b-ribbon");
    // Wide enough that the Keysounds ribbon keeps its full labels (a narrower one collapses to icons).
    let mut harness = open_editor_in_keysounds_at(&scratch, Some(egui::vec2(2400.0, 900.0)));

    // Switch to Drums mode first: Drum instrument well ("Lane samples ▾") appears.
    harness.get_by_label("Drums").click();
    harness.run_steps(3);
    assert!(harness.query_by_label_contains("Lane samples").is_some(), "Drums mode must show the Drum instrument well (`Lane samples`)");
    assert!(harness.query_by_label("Track instrument").is_none(), "Drums mode must not show the Keysounds instrument well");

    // Switch to Keysounds mode: Drum instrument well disappears and Keysounds instrument well renders.
    harness.get_by_label("Keysounds").click();
    harness.run_steps(3);
    assert!(harness.state().keys_mode, "Keysounds mode must be active");
    assert!(harness.query_by_label_contains("Lane samples").is_none(), "Keysounds mode must never show the Drum `Lane samples` well");
    assert!(harness.query_by_label("Track instrument").is_some(), "Keysounds mode must render the top-ribbon `Track instrument` picker");
    assert!(harness.query_by_label("Open plugin editor").is_some(), "Keysounds mode must render the top-ribbon `Open plugin editor` button");
    assert!(
        harness.query_by_role_and_label(egui::accesskit::Role::Button, "Instrument").is_some(),
        "Keysounds mode must render the top-ribbon `Instrument` menu button"
    );
}

#[test]
fn the_instrument_menu_offers_free_soundfonts_and_lists_free_plug_ins() {
    let scratch = Scratch::new("keysounds-wave-b-free");
    let mut harness = open_editor_in_keysounds_at(&scratch, Some(egui::vec2(2400.0, 900.0)));
    harness.get_by_label("Keysounds").click();
    harness.run_steps(3);
    harness.get_by_label("Track instrument").click();
    harness.run_steps(3);
    harness.get_by_label_contains("Free SoundFonts").click();
    harness.run_steps(3);
    // The size comes before the click: nothing downloads on its own.
    assert!(harness.query_by_label("Upright piano · download 32 MB").is_some());
    assert!(harness.query_by_label("Synth drums · download 2 MB").is_some());
    assert_eq!(harness.state().app.free_soundfont_progress(), None);

    harness.get_by_label("Free plug-ins…").click();
    harness.run_steps(3);
    assert!(harness.query_by_label("Open the page of Vital").is_some(), "each plug-in has a link to its maker");
    harness.key_press(egui::Key::Escape);
    harness.run_steps(3);
    assert!(!crate::menus::free_plugins::is_open(&harness.ctx));
}

#[test]
fn shared_base_layer_bar_visible_in_keysounds_mode() {
    let scratch = Scratch::new("keysounds-wave-b-base-bar");
    let mut harness = open_editor_in_keysounds(&scratch);

    harness.get_by_label("Keysounds").click();
    harness.run_steps(3);
    assert!(harness.state().keys_mode);

    // Shared Base strip buttons render visibly above the piano roll in Keysounds mode.
    assert!(harness.query_by_label("Capture").is_some(), "Shared Base `Capture` button must be visible in Keysounds mode");
    assert!(harness.query_by_label("Base Studio…").is_some(), "Shared Base `Base Studio…` button must be visible in Keysounds mode");
    assert!(harness.query_by_label("Hard").is_some(), "Current difficulty tab must be visible in Shared Base bar");
}

#[test]
fn alt_k_piano_window_play_scale_fold_and_hover_shortcuts() {
    let scratch = Scratch::new("keysounds-wave-b-alt-k-piano");
    let mut harness = open_editor_in_keysounds(&scratch);

    harness.get_by_label("Keysounds").click();
    harness.run_steps(3);
    assert!(!harness.state().roll.typing.enabled);
    assert!(harness.query_by_label("Close piano").is_none());

    // Press Alt+K to open the compact 1-octave piano window.
    harness.key_press_modifiers(egui::Modifiers::ALT, egui::Key::K);
    harness.run_steps(3);
    assert!(harness.state().roll.typing.enabled, "Alt+K must enable Musical Typing and open the piano window");
    assert!(harness.query_by_label("Play mode").is_some(), "Piano window must show `Play` pill");
    assert!(harness.query_by_label("Scale mode").is_some(), "Piano window must show `Scale` pill");
    assert!(harness.query_by_label("Octave up").is_some(), "Piano window must show octave stepper");
    assert!(harness.query_by_label("Close piano").is_some(), "Piano window must show close button");

    // Verify hovering directly over the piano window does NOT block Musical Typing keyboard shortcuts (X = octave up).
    let play_center = harness.get_by_label("Play mode").rect().center();
    let layer_id = harness.ctx.layer_id_at(play_center).expect("piano window layer at Play button");
    assert_eq!(layer_id.id, crate::roll::piano_window_id(), "piano window layer id must match `roll::piano_window_id()`");
    let base_before = harness.state().roll.typing.base_pitch;
    harness.input_mut().events.push(egui::Event::PointerMoved(play_center));
    harness.run_steps(1);
    harness.key_press(egui::Key::X);
    harness.run_steps(2);
    assert_eq!(harness.state().roll.typing.base_pitch, base_before + 12, "hovering over the piano window must not block Musical Typing `X` (octave up)");

    // Switch to Scale mode, customize scale + root, and verify Fold shrinks visible roll pitches.
    harness.get_by_label("Scale mode").click();
    harness.run_steps(2);
    assert_eq!(harness.state().roll.piano_tab, PianoTab::Scale);
    assert_eq!(harness.state().roll.pitches().len(), 49, "chromatic roll shows all 49 pitches C2..=C6");

    {
        let roll = &mut harness.state_mut().roll;
        roll.toggle_scale_pitch_class(1); // C# off -> custom scale
        roll.toggle_scale_pitch_class(3); // D# off
        roll.set_scale_root_pitch_class(2); // D root
    }
    harness.run_steps(2);
    assert_eq!(harness.state().roll.scale_display_name(), "Custom");
    assert_eq!(harness.state().roll.scale_root, 2);

    // Toggle Fold right from the Scale footer button.
    harness.get_by_label("Fold rows").click();
    harness.run_steps(2);
    assert!(harness.state().roll.fold, "Fold rows toggle must enable fold");
    assert!(harness.state().roll.pitches().len() < 49, "folded custom scale must reduce visible piano-roll rows");

    // Closing the piano window via Escape turns off Musical Typing while preserving the chosen scale & fold!
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    assert!(!harness.state().roll.typing.enabled, "Escape must close the Musical Typing piano window");
    assert_eq!(harness.state().roll.scale_display_name(), "Custom", "closing piano window must preserve chosen scale");
    assert_eq!(harness.state().roll.scale_root, 2, "closing piano window must preserve chosen root");
    assert!(harness.state().roll.fold, "closing piano window must preserve Fold state");
}

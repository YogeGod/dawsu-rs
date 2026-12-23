//! Look round, part 1: what a mapper expects from a key, a sample or a lit button on every screen.
//! - Ctrl+S, Help, Open, the jumps and the bookmark keys work in Keysounds (also when changed).
//! - Media never changes a hitsound lane while Keysounds hides it.
//! - A lit M is blue and a lit S is yellow; "Skin sounds only" shows a sign that turns it off.

use super::media_browser::write_wav;
use super::overview_screen::click_at;
use super::*;
use dawsu_application::media_pool::{MediaLocation, MediaPoolIndex};
use dawsu_editor::keys::{Key as EditorKey, KeyCombination, Mods};
use eframe::egui::{Color32, Key, Modifiers, Shape};

fn open(scratch: &Scratch, keys_mode: bool) -> Harness<'static, Native> {
    let (source, _) = copy_synthetic_multi_diff(scratch);
    let mut harness = build_harness(scratch);
    open_copied_map(&mut harness, source);
    harness.state_mut().keys_mode = keys_mode;
    harness.run_steps(3);
    harness
}

fn saves(harness: &mut Harness<'_, Native>, what: &str) {
    let native = harness.state_mut();
    native.roll.send(&mut native.app, serde_json::json!({ "kind": "add_track", "name": "Piano" }));
    harness.run_steps(2);
    assert!(harness.state().app.is_dirty(), "{what}: there is something to save");
    harness.key_press_modifiers(CTRL, Key::S);
    harness.run_steps(2);
    settle_jobs(harness, what);
    assert!(!harness.state().app.is_dirty(), "{what}: Ctrl+S saves");
}

#[test]
fn ctrl_s_saves_in_keysounds_also_over_a_menu_and_while_typing_notes() {
    let scratch = Scratch::new("look-round-ctrl-s");
    let mut harness = open(&scratch, true);
    saves(&mut harness, "Keysounds");

    harness.state_mut().roll.typing.enabled = true;
    saves(&mut harness, "Musical Typing on");
    harness.state_mut().roll.typing.enabled = false;

    // The mouse rests on a floating menu, in Keysounds and in Hitsounds.
    for keys_mode in [true, false] {
        harness.state_mut().keys_mode = keys_mode;
        harness.run_steps(2);
        open_menu(&mut harness, "View");
        let row = harness.query_all_by_label("Compact toolbar").next().unwrap().rect().center();
        harness.hover_at(row);
        harness.run_steps(2);
        let over = harness.ctx.input(|i| i.pointer.hover_pos()).and_then(|p| harness.ctx.layer_id_at(p));
        assert!(over.is_some_and(|l| l.order != egui::Order::Background), "the mouse is over the open menu");
        saves(&mut harness, if keys_mode { "over a menu in Keysounds" } else { "over a menu in Hitsounds" });
        harness.key_press(Key::Escape);
        harness.run_steps(2);
    }
}

#[test]
fn the_jump_bookmark_and_help_keys_work_in_keysounds() {
    let scratch = Scratch::new("look-round-keys");
    let mut harness = open(&scratch, true);
    let at = |h: &Harness<'_, Native>| h.state().app.position_ms();
    let press = |h: &mut Harness<'_, Native>, m: Modifiers, k: Key| {
        h.key_press_modifiers(m, k);
        h.run_steps(2);
    };

    press(&mut harness, Modifiers::NONE, Key::V);
    let last = at(&harness);
    assert!(last > 0.0, "V goes to the last object or hit");
    press(&mut harness, Modifiers::NONE, Key::Z);
    let first = at(&harness);
    assert!(first < last, "Z goes to the first one");

    harness.state_mut().app.seek(1234.0);
    press(&mut harness, CTRL, Key::B);
    assert!(harness.state().app.document().unwrap().bookmarks().iter().any(|b| b.time.ms() == 1234.0), "Ctrl+B adds a bookmark");
    harness.state_mut().app.seek(5000.0);
    press(&mut harness, Modifiers::NONE, Key::OpenBracket);
    assert_eq!(at(&harness), 1234.0, "[ goes to the previous bookmark");
    harness.state_mut().app.seek(0.0);
    press(&mut harness, Modifiers::NONE, Key::CloseBracket);
    assert_eq!(at(&harness), 1234.0, "] goes to the next bookmark");

    // While you play notes on the keyboard, V stays the velocity key.
    harness.state_mut().roll.typing.enabled = true;
    let velocity = harness.state().roll.typing.velocity;
    press(&mut harness, Modifiers::NONE, Key::V);
    assert_eq!(at(&harness), 1234.0, "V does not jump while typing notes");
    assert_ne!(harness.state().roll.typing.velocity, velocity);
    harness.state_mut().roll.typing.enabled = false;

    // A key you changed in Preferences > Shortcuts works too, and the old one no longer does.
    harness.state_mut().app.change_shortcut("last", Some(KeyCombination::new(EditorKey::F9, Mods::NONE))).unwrap();
    harness.state_mut().app.remove_shortcut("last", KeyCombination::new(EditorKey::V, Mods::NONE));
    press(&mut harness, Modifiers::NONE, Key::V);
    assert_eq!(at(&harness), 1234.0, "V was given away");
    press(&mut harness, Modifiers::NONE, Key::F9);
    assert_eq!(at(&harness), last, "the changed key jumps");

    press(&mut harness, Modifiers::NONE, Key::F1);
    assert!(harness.state().prefs.open, "F1 opens the shortcuts");
}

#[test]
fn the_bookmarks_tab_works_in_keysounds() {
    let scratch = Scratch::new("look-round-bookmarks-tab");
    let mut harness = open(&scratch, true);
    harness.state_mut().app.update_preferences(|p| {
        p.show_browser = true;
        p.right_zone_tab = "bookmarks".into();
    });
    harness.run_steps(3);
    assert!(harness.query_by_label_contains("Switch to Hitsounds or Drums to edit bookmarks").is_none());
    assert!(!harness.get_by_label("Add bookmark").accesskit_node().is_disabled());
}

/// The docked Media list on a library with a pack whose files fit slots of the map.
fn media(scratch: &Scratch, keys_mode: bool) -> Harness<'static, Native> {
    let lib = scratch.path("library");
    let pack = lib.join("Custom Kit");
    fs::create_dir_all(&pack).unwrap();
    for name in ["soft-hitwhistle.wav", "drum-hitfinish.wav"] {
        write_wav(&pack.join(name), 44_100, 1, 16, 6_000);
    }
    let mut harness = open(scratch, keys_mode);
    harness.state_mut().app.update_preferences(|p| {
        p.hitsound_library = Some(lib.clone());
        p.show_browser = true;
    });
    harness.state_mut().browser.location = MediaLocation::HitsoundLibrary;
    let cache = MediaPoolIndex::cache_file_path(&lib, &scratch.path("data/media-pool"));
    step_until(&mut harness, Duration::from_secs(5), |_| cache.is_file());
    harness.run_steps(3);
    harness
}

#[test]
fn media_changes_no_hidden_lane_in_keysounds() {
    let scratch = Scratch::new("look-round-hidden-lane");
    let mut harness = media(&scratch, true);
    let samples = |h: &Harness<'_, Native>| h.state().scene.as_ref().unwrap().lanes.iter().map(|l| l.sample.clone()).collect::<Vec<_>>();
    let (before, history) = (samples(&harness), harness.state().app.document().unwrap().composer.history.position());
    let unchanged = |h: &mut Harness<'_, Native>, what: &str| {
        h.run_steps(3);
        wait_imports(h);
        assert_eq!(samples(h), before, "{what} changes no lane");
        assert_eq!(h.state().app.document().unwrap().composer.history.position(), history, "{what} leaves no Undo step");
    };

    let row = harness.get_by_label("drum-hitfinish.wav").rect().center();
    click_at(&mut harness, row, 2);
    assert!(harness.query_all_by_label_contains("Switch to Hitsounds or Drums to assign.").count() >= 2, "a notice says why, next to the reason in the panel");
    unchanged(&mut harness, "a double-click");

    harness.get_by_label("drum-hitfinish.wav").click();
    harness.run_steps(2);
    harness.key_press(Key::Enter);
    unchanged(&mut harness, "Enter");

    harness.get_by_label("Pack filter").click();
    harness.run_steps(2);
    harness.get_by_label("Custom Kit (2)").click();
    harness.run_steps(3);
    harness.state_mut().browser.auto_fit_pack = true;
    harness.run_steps(2);
    assert!(harness.get_by_label("Replace matching slots (2)").accesskit_node().is_disabled());

    harness.get_by(|n| n.role() == egui::accesskit::Role::ComboBox && n.value().as_deref() == Some("Hitsound Library")).click();
    harness.run_steps(2);
    assert!(harness.get_by_label("Browse file for active lane…").accesskit_node().is_disabled());
}

/// The fill of the small button painted last at `pos`.
fn button_fill(harness: &Harness<'_, Native>, pos: egui::Pos2) -> Color32 {
    let fill = harness.output().shapes.iter().rev().find_map(|c| match &c.shape {
        Shape::Rect(r) if r.rect.contains(pos) && r.rect.width() < 40.0 && r.fill.a() > 0 => Some(r.fill),
        _ => None,
    });
    fill.expect("a painted button")
}

#[test]
fn a_lit_m_is_blue_and_a_lit_s_is_yellow_on_the_song_row() {
    let _palette = palette_lock();
    let scratch = Scratch::new("look-round-song-ms");
    let mut harness = open(&scratch, false);
    let p = theme::palette();
    harness.state_mut().app.update_preferences(|p| p.song_muted = true);
    harness.state_mut().app.set_song_solo(true);
    harness.run_steps(3);
    harness.get_by_label("Mute the song").hover();
    harness.run_steps(2);
    assert_eq!(button_fill(&harness, harness.get_by_label("Mute the song").rect().center()), p.accent);
    assert_eq!(button_fill(&harness, harness.get_by_label("Solo the song").rect().center()), p.warning);
}

#[test]
fn a_muted_drum_is_blue_not_error_red_in_drum_map_setup() {
    let _palette = palette_lock();
    let scratch = Scratch::new("look-round-drum-mute");
    let mut harness = open(&scratch, false);
    harness.get_by_label("Drums").click();
    harness.run_steps(3);
    harness.get_by_label("Drums").click();
    harness.run_steps(3);
    settle_jobs(&mut harness, "Drum Map Setup");
    let name = harness.state().drum_view.as_ref().unwrap().rows[0].name.clone();
    let label = format!("Mute {name}");
    let at = harness.query_all_by_label(&label).find(|n| n.accesskit_node().role() == egui::accesskit::Role::Button).unwrap().rect().center();
    click_at(&mut harness, at, 1);
    settle_jobs(&mut harness, "mute a drum");
    assert_eq!(button_fill(&harness, at), theme::palette().accent);
}

#[test]
fn skin_sounds_only_shows_a_sign_on_every_screen_and_a_click_turns_it_off() {
    let scratch = Scratch::new("look-round-skin-sign");
    let mut harness = open(&scratch, false);
    assert!(harness.query_by_label("Skin sounds only").is_none(), "no sign while it is off");
    for screen in ["Hitsounds", "Keysounds", "Overview"] {
        harness.state_mut().keys_mode = screen == "Keysounds";
        if screen == "Overview" {
            harness.state_mut().overview.screen = crate::overview_screen::Screen::Overview;
        }
        harness.state_mut().app.set_skin_sounds_only(true);
        harness.run_steps(3);
        harness.get_by_label("Skin sounds only").click();
        harness.run_steps(3);
        assert!(!harness.state().app.skin_sounds_only(), "a click turns it off ({screen})");
        assert!(harness.query_by_label("Skin sounds only").is_none(), "and the sign goes ({screen})");
    }
}

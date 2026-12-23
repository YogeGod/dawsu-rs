//! Look round, part 1: what a mapper expects from a key, a sample or a lit button on every screen.
//! - Ctrl+S, Help, Open, the jumps and the bookmark keys work in Keysounds (also when changed).
//! - Media never changes a hitsound lane while Keysounds hides it.
//! - A lit M is blue and a lit S is yellow; "Skin sounds only" shows a sign that turns it off.

use super::media_browser::write_wav;
use super::overview_screen::click_at;
use super::*;
use dawsu_application::media_pool::{MediaLocation, MediaPoolIndex};
use dawsu_application::sample_editor::{LayerBRecipe, SampleEditRecipe};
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

fn change_something(harness: &mut Harness<'_, Native>) {
    let native = harness.state_mut();
    native.roll.send(&mut native.app, serde_json::json!({ "kind": "add_track", "name": "Piano" }));
    harness.run_steps(2);
    assert!(harness.state().app.is_dirty(), "there is something to save");
}

fn saves(harness: &mut Harness<'_, Native>, what: &str) {
    change_something(harness);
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

/// The Media row and the Sample Editor take the keyboard, but never Ctrl+S.
#[test]
fn ctrl_s_saves_after_a_click_in_media_and_with_the_sample_editor_open() {
    for keys_mode in [true, false] {
        let scratch = Scratch::new("look-round-ctrl-s-focus");
        let mut harness = media(&scratch, keys_mode);
        harness.get_by_label("drum-hitfinish.wav").click();
        harness.run_steps(3);
        assert!(harness.ctx.egui_wants_keyboard_input(), "the row has the keyboard");
        saves(&mut harness, "after a click on a sample");

        harness.state_mut().app.open_sample_editor_for_file(&scratch.path("library/Custom Kit/drum-hitfinish.wav")).unwrap();
        harness.run_steps(5);
        harness.get_by_label("Layer B").click();
        harness.run_steps(3);
        assert!(harness.state().sample_editor_ui.has_focus_or_hover, "the Sample Editor has the keys");
        saves(&mut harness, "with the Sample Editor open");
    }
}

/// What you type into, and every window that waits for an answer, keeps Ctrl+S to itself. The
/// mouse rests on a floating layer each time, where the shortcut otherwise works.
#[test]
fn ctrl_s_waits_while_you_type_or_a_window_is_open() {
    let scratch = Scratch::new("look-round-ctrl-s-waits");
    fs::create_dir_all(scratch.path("mapset")).unwrap();
    write_wav(&scratch.path("mapset/soft-hitclap.wav"), 44_100, 1, 16, 6_000);
    let mut harness = open(&scratch, true);
    change_something(&mut harness);
    let stays = |h: &mut Harness<'_, Native>, what: &str| {
        h.run_steps(3);
        h.key_press_modifiers(CTRL, Key::S);
        h.run_steps(2);
        settle_jobs(h, what);
        assert!(h.state().app.is_dirty(), "{what} keeps Ctrl+S");
    };

    harness.state_mut().prefs.open = true;
    stays(&mut harness, "Preferences");
    harness.state_mut().prefs.open = false;

    harness.state_mut().palette.open();
    stays(&mut harness, "the Ctrl+K list");
    harness.state_mut().palette.close();
    harness.run_steps(2);

    harness.state_mut().transport.open_jump(1000.0);
    stays(&mut harness, "typing a time");
    harness.key_press(Key::Escape);
    harness.run_steps(3);
    assert!(!crate::transport::typing(&harness.state().transport));

    harness.get_by(|n| n.role() == egui::accesskit::Role::ComboBox && n.value().as_deref() == Some("Chromatic")).click();
    harness.run_steps(3);
    assert!(crate::list_filter::is_active(&harness.ctx), "the list of scales takes what you type");
    stays(&mut harness, "a list you type in");
    harness.key_press(Key::Escape);
    harness.run_steps(3);

    // The Mixer's window writes sound files: a save under it would make its Write button fail.
    harness.state_mut().keys_mode = false;
    for lane in harness.state().app.document().unwrap().composer.lanes.clone() {
        harness.state_mut().app.set_lane_gain(lane, 0.5);
    }
    harness.set_size(egui::vec2(1936.0, 1048.0));
    harness.state_mut().open_mixer();
    harness.run_steps(8);
    harness.get_by_label("Write into sounds…").click();
    harness.run_steps(3);
    assert!(harness.state().app.mixer_write().is_some(), "{:?}", harness.state().app.error());
    let button = harness.get_by_label("Cancel").rect().center();
    harness.hover_at(button);
    stays(&mut harness, "Write into sounds");
}

/// A save must not cut the Sample Editor off from the lane it edits.
#[test]
fn a_lane_can_still_be_replaced_from_the_sample_editor_after_ctrl_s() {
    let scratch = Scratch::new("look-round-save-then-bounce");
    let mut harness = edit_a_lane(&scratch);
    let lane = |h: &Harness<'_, Native>| h.state().app.document().unwrap().composer.lanes[h.state().app.active_lane()].clone();
    let before = lane(&harness);
    let row = harness.state().app.active_lane();
    assert!(harness.state_mut().app.toggle_step_hit(row, 750.0));
    harness.run_steps(2);
    assert!(harness.state().app.is_dirty());
    harness.key_press_modifiers(CTRL, Key::S);
    harness.run_steps(2);
    settle_jobs(&mut harness, "Ctrl+S");
    assert!(!harness.state().app.is_dirty(), "{:?}", harness.state().app.error());

    let recipe = SampleEditRecipe { gain_db: 3.0, ..Default::default() };
    harness.state_mut().app.sample_editor_set_recipe(recipe, true);
    settle_jobs(&mut harness, "the edit");
    harness.run_steps(3);
    harness.get_by_label("Bounce & Replace lane").click();
    harness.run_steps(3);
    settle_jobs(&mut harness, "the bounce");
    assert_eq!(harness.state().app.error(), None);
    assert_ne!(lane(&harness), before, "the lane plays the edited sound");
}

#[test]
fn a_held_key_runs_once_and_nothing_runs_during_a_drag() {
    let scratch = Scratch::new("look-round-held-key");
    let mut harness = open(&scratch, true);
    change_something(&mut harness);
    harness.key_down_modifiers(CTRL, Key::S);
    harness.run_steps(2);
    settle_jobs(&mut harness, "the first press saves");
    assert!(!harness.state().app.is_dirty());
    change_something(&mut harness);
    harness.key_down_modifiers(CTRL, Key::S);
    harness.run_steps(2);
    settle_jobs(&mut harness, "the held key");
    assert!(harness.state().app.is_dirty(), "holding Ctrl+S does not save again");
    harness.key_up_modifiers(CTRL, Key::S);
    harness.run_steps(2);

    let marks = |h: &Harness<'_, Native>| h.state().app.document().unwrap().bookmarks().len();
    let before = marks(&harness);
    for at in [1000.0, 1100.0, 1200.0] {
        harness.state_mut().app.seek(at);
        harness.key_down_modifiers(CTRL, Key::B);
        harness.run_steps(2);
    }
    harness.key_up_modifiers(CTRL, Key::B);
    harness.run_steps(2);
    assert_eq!(marks(&harness), before + 1, "holding Ctrl+B adds one bookmark");

    harness.state_mut().app.seek(1500.0);
    for key in [Key::S, Key::B] {
        // Set again for each key: a frame without the mouse button ends the drag.
        harness.state_mut().roll.drag =
            Some(crate::roll::Drag::Erase { indices: Vec::new(), last: (0.0, 0.0), right_button: true, start_pos: egui::Pos2::ZERO });
        harness.input_mut().events.push(egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: CTRL });
        harness.step();
    }
    settle_jobs(&mut harness, "keys during a drag");
    assert!(harness.state().app.is_dirty() && marks(&harness) == before + 1, "a drag keeps both keys");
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
    harness.state_mut().app.add_bookmark_at(1000.0, None).unwrap();
    harness.run_steps(3);
    harness.get_by_label("Next").hover();
    harness.run_steps(60);
    assert!(harness.query_by_label("Next bookmark (])").is_some(), "the tip names the real key");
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

/// The control for the test above: the same Enter does reach the lane in Hitsounds.
#[test]
fn enter_in_media_still_assigns_in_hitsounds() {
    let scratch = Scratch::new("look-round-enter");
    let mut harness = media(&scratch, false);
    let row = harness.state().scene.as_ref().unwrap().lanes.iter().position(|l| l.can_replace).unwrap();
    harness.state_mut().app.set_active_lane(row);
    harness.run_steps(3);
    let history = harness.state().app.document().unwrap().composer.history.position();
    harness.get_by_label("drum-hitfinish.wav").click();
    harness.run_steps(2);
    harness.key_press(Key::Enter);
    harness.run_steps(3);
    wait_imports(&mut harness);
    assert_ne!(harness.state().app.document().unwrap().composer.history.position(), history, "Enter put the sample on the lane");
}

/// Hitsounds with the Sample Editor open on a lane it can replace.
fn edit_a_lane(scratch: &Scratch) -> Harness<'static, Native> {
    fs::create_dir_all(scratch.path("mapset")).unwrap();
    write_wav(&scratch.path("mapset/normal-hitclap.wav"), 44_100, 1, 16, 6_000);
    let mut harness = open(scratch, false);
    let row = harness.state().scene.as_ref().unwrap().lanes.iter().position(|l| l.can_replace).unwrap();
    harness.state_mut().app.set_active_lane(row);
    harness.state_mut().app.open_sample_editor_for_lane(row).unwrap();
    settle_jobs(&mut harness, "open the lane's sound");
    harness.run_steps(5);
    harness
}

/// A lane of the Sample Editor is replaced in Hitsounds only. A question left open there about a
/// silent result goes away with the switch to Keysounds.
#[test]
fn keysounds_replaces_no_lane_from_the_sample_editor() {
    let scratch = Scratch::new("look-round-replace");
    let mut harness = edit_a_lane(&scratch);
    let replace = |h: &Harness<'_, Native>| !h.get_by_label("Bounce & Replace lane").accesskit_node().is_disabled();
    assert!(replace(&harness), "Hitsounds may replace the lane");
    harness.state_mut().keys_mode = true;
    harness.run_steps(3);
    assert!(!replace(&harness), "Keysounds hides the lane");
    harness.state_mut().keys_mode = false;
    harness.run_steps(3);

    harness
        .state_mut()
        .app
        .sample_editor_set_recipe(SampleEditRecipe { layer_b: LayerBRecipe { layer_a_mute: true, ..Default::default() }, ..Default::default() }, true);
    settle_jobs(&mut harness, "a silent sound");
    harness.run_steps(3);
    harness.get_by_label("Bounce & Replace lane").click();
    harness.run_steps(3);
    assert!(harness.query_by_label("Confirm silent WAV").is_some(), "{:?}", harness.state().app.error());
    let lanes = harness.state().app.document().unwrap().composer.lanes.clone();
    harness.state_mut().keys_mode = true;
    harness.run_steps(3);
    assert!(harness.query_by_label("Confirm silent WAV").is_none());
    harness.state_mut().keys_mode = false;
    harness.run_steps(3);
    assert!(harness.query_by_label("Confirm silent WAV").is_none(), "the question is gone, not hidden");
    assert_eq!(harness.state().app.document().unwrap().composer.lanes, lanes);
}

/// Deleting a file, and a bounce from the Sample Editor, would take or change a hidden lane too.
#[test]
fn keysounds_deletes_no_sample_and_bounces_into_no_lane() {
    let scratch = Scratch::new("look-round-delete");
    let mut harness = open(&scratch, true);
    write_wav(&scratch.path("mapset/normal-hitclap9.wav"), 44_100, 1, 16, 6_000);
    harness.state_mut().app.update_preferences(|p| p.show_browser = true);
    step_until(&mut harness, Duration::from_secs(5), |n| n.browser.cached_row_count() > 0);
    harness.run_steps(3);
    harness.get_by_label("normal-hitclap9.wav").click();
    harness.run_steps(3);
    harness.get_by_label("More…").click();
    harness.run_steps(3);
    assert!(harness.get_by_label("Delete").accesskit_node().is_disabled(), "More… > Delete");
    harness.key_press(Key::Escape);
    harness.run_steps(3);
    harness.get_by_label("normal-hitclap9.wav").click_secondary();
    harness.run_steps(3);
    assert!(harness.get_by_label("Delete from mapset…").accesskit_node().is_disabled(), "right-click > Delete");
    harness.key_press(Key::Escape);
    harness.run_steps(3);

    // A question that was open before the switch to Keysounds goes away unanswered.
    harness.state_mut().browser.confirm_delete_mapset = Some(vec!["normal-hitclap9.wav".into()]);
    harness.run_steps(3);
    assert!(harness.query_by_label("Yes, delete").is_none() && harness.state().browser.confirm_delete_mapset.is_none());

    harness.state_mut().app.open_sample_editor_for_file(&scratch.path("mapset/normal-hitclap9.wav")).unwrap();
    harness.run_steps(5);
    for label in ["Bounce & Replace lane", "Bounce to new lane"] {
        assert!(harness.get_by_label(label).accesskit_node().is_disabled(), "{label}");
    }
    assert!(!harness.get_by_label("Save WAV copy…").accesskit_node().is_disabled());
    harness.state_mut().keys_mode = false;
    harness.run_steps(3);
    assert!(!harness.get_by_label("Bounce to new lane").accesskit_node().is_disabled(), "Hitsounds may add the lane");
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
fn a_lit_m_is_blue_and_a_lit_s_is_yellow_in_the_sample_editor() {
    let _palette = palette_lock();
    let scratch = Scratch::new("look-round-layers");
    let mut harness = media(&scratch, false);
    harness.state_mut().app.open_sample_editor_for_file(&scratch.path("library/Custom Kit/drum-hitfinish.wav")).unwrap();
    harness.run_steps(5);
    harness.get_by_label("Layer B").click();
    harness.run_steps(3);
    let p = theme::palette();
    for (label, lit) in [("Mute Layer A", p.accent), ("Solo Layer A", p.warning)] {
        let at = harness.get_by_label(label).rect().center();
        assert_ne!(button_fill(&harness, at), lit, "{label} is off");
        click_at(&mut harness, at, 1);
        assert_eq!(button_fill(&harness, at), lit, "{label} is on");
    }
    assert!(harness.get_by_label("Mute Layer B").accesskit_node().is_disabled(), "no Layer B is loaded");
}

/// The smallest window the app allows: the sign is on the screen and covers nothing you click.
#[test]
fn the_skin_sounds_only_sign_fits_the_smallest_overview() {
    let scratch = Scratch::new("look-round-skin-small");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let long = fs::read_to_string(&source).unwrap().replace("Version:Hitsounds", "Version:Somebody's Collab Extra Hitsounds feat. Friends");
    fs::write(&source, long).unwrap();
    let mut harness = build_harness_with_size(&scratch, egui::vec2(640.0, 420.0));
    open_copied_map_to_overview(&mut harness, source);
    harness.state_mut().app.set_skin_sounds_only(true);
    step_until(&mut harness, Duration::from_secs(5), |n| !n.app.mapset_overview().rows.is_empty());
    harness.run_steps(3);
    let sign = harness.get_by_label("Skin sounds only").rect();
    assert!(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(640.0, 420.0)).contains_rect(sign), "{sign:?}");
    assert!(!sign.intersects(harness.get_by_label("Songs").rect()));
    click_at(&mut harness, sign.center(), 1);
    assert!(!harness.state().app.skin_sounds_only());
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
        step_until(&mut harness, Duration::from_secs(5), |n| n.overview.is_editor() || !n.app.mapset_overview().rows.is_empty());
        harness.run_steps(3);
        harness.get_by_label("Skin sounds only").click();
        harness.run_steps(3);
        assert!(!harness.state().app.skin_sounds_only(), "a click turns it off ({screen})");
        assert!(harness.query_by_label("Skin sounds only").is_none(), "and the sign goes ({screen})");
    }
}

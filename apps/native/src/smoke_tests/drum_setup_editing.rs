//! Headless journeys for editing rows in Drum Map Setup: Delete, "Fix double sounds", Undo and
//! Redo, and the keyboard.

use super::{harness_with_a_drum_vst_kit, settle_jobs};
use crate::Native;
use dawsu_test_support::Scratch;
use eframe::egui::{self, Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

fn rows(h: &Harness<'_, Native>) -> Vec<(String, Option<String>)> {
    h.state().drum_view.as_ref().unwrap().rows.iter().map(|r| (r.name.clone(), r.lane_key.clone())).collect()
}

fn selected(h: &Harness<'_, Native>) -> Vec<usize> {
    h.state().drum_ui.setup_ui.selected_rows.iter().copied().collect()
}

fn press(h: &mut Harness<'_, Native>, modifiers: Modifiers, key: Key) {
    h.key_press_modifiers(modifiers, key);
    h.run_steps(3);
}

#[test]
fn delete_undo_and_redo_drum_rows() {
    let scratch = Scratch::new("kittest-drum-delete-rows");
    let mut h = harness_with_a_drum_vst_kit(&scratch, "dawsu! - Drum Delete (Tests) [Test].osu");
    let before = rows(&h);
    let song = h.state().app.document().unwrap().composer.history.position();

    h.state_mut().drum_ui.setup_ui.selected_rows = [1, 3].into();
    press(&mut h, Modifiers::NONE, Key::Delete);
    let mut expected = before.clone();
    expected.remove(3);
    expected.remove(1);
    assert_eq!(rows(&h), expected);
    assert_eq!(selected(&h), [1], "the next row is selected");

    press(&mut h, Modifiers::COMMAND, Key::Z);
    assert_eq!(rows(&h), before, "Ctrl+Z brings both rows back in one step");
    press(&mut h, Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    assert_eq!(rows(&h), expected);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Undo").click();
    h.run_steps(3);
    assert_eq!(rows(&h), before);
    assert_eq!(h.state().app.document().unwrap().composer.history.position(), song, "the song's own Undo is not used");
    assert!(h.state().drum_ui.setup && h.state().app.error().is_none(), "{:?}", h.state().app.error());
}

#[test]
fn delete_waits_for_typed_names_and_stays_out_of_messages() {
    let scratch = Scratch::new("kittest-drum-delete-guards");
    let mut h = harness_with_a_drum_vst_kit(&scratch, "dawsu! - Drum Guards (Tests) [Test].osu");
    let mut expected = rows(&h);
    expected[5].0 = "Renamed".into();
    expected.drain(1..3);

    // A name still being typed belongs to row 5, not to the row that moves up into its place.
    let setup = &mut h.state_mut().drum_ui.setup_ui;
    setup.selected_rows = [1, 2].into();
    setup.rename_row = Some((5, "Renamed".into()));
    setup.rename_just_started = true;
    h.run_steps(3);
    h.get_by_label("Delete rows").click();
    h.run_steps(3);
    assert_eq!(rows(&h), expected);

    h.state_mut().app.set_error(Some("A message".into()));
    h.run_steps(3);
    press(&mut h, Modifiers::NONE, Key::Delete);
    assert_eq!(rows(&h), expected, "Delete does nothing behind a message");
}

#[test]
fn an_index_typed_before_a_sound_is_picked_counts() {
    let scratch = Scratch::new("kittest-drum-typed-index");
    let mut h = harness_with_a_drum_vst_kit(&scratch, "dawsu! - Drum Typed (Tests) [Test].osu");
    press(&mut h, Modifiers::NONE, Key::ArrowDown);
    press(&mut h, Modifiers::NONE, Key::Enter);
    // The editor behind the window has number fields too; the open list is drawn last.
    h.query_all_by_role(egui::accesskit::Role::SpinButton).last().expect("the index field").click();
    h.run_steps(3);
    press(&mut h, Modifiers::COMMAND, Key::A);
    h.event(egui::Event::Text("12".into()));
    h.run_steps(3);
    h.query_all_by_label_contains("soft-hitwhistle").next().expect("the picker offers soft-hitwhistle").click();
    h.run_steps(4);
    assert_eq!(rows(&h)[0].1.as_deref(), Some("Skin|soft-hitwhistle12"));
}

#[test]
fn fix_double_sounds_gives_each_row_its_own_index_and_undo_takes_it_back() {
    let scratch = Scratch::new("kittest-drum-fix-doubles");
    let mut h = harness_with_a_drum_vst_kit(&scratch, "dawsu! - Drum Doubles (Tests) [Test].osu");
    let lane = rows(&h)[0].1.clone();
    {
        let native = h.state_mut();
        let map = native.app.document().unwrap().path.clone();
        let lanes = vec![(1, lane.clone()), (2, lane.clone())];
        let action = dawsu_application::drum_view::DrumMapAction::AssignRows { lanes };
        native.drums.apply_action_and_sync(&mut native.app, &map, action).unwrap();
    }
    h.run_steps(3);
    let doubled = rows(&h);
    assert!(doubled[..3].iter().all(|(_, l)| *l == lane));

    h.get_by_label("Fix double sounds").click();
    h.run_steps(3);
    let fixed = rows(&h);
    let lanes: Vec<_> = fixed.iter().filter_map(|(_, l)| l.clone()).collect();
    assert_eq!(lanes.iter().collect::<std::collections::HashSet<_>>().len(), lanes.len(), "no two rows share a lane: {lanes:?}");
    assert_eq!(fixed[0].1, lane, "the first row keeps its sound");
    assert!(fixed[1..3].iter().all(|(_, l)| l.as_ref().unwrap().starts_with(lane.as_ref().unwrap())), "same sound, another index: {fixed:?}");

    press(&mut h, Modifiers::COMMAND, Key::Z);
    assert_eq!(rows(&h), doubled, "one Undo step");
    assert!(h.state().app.error().is_none(), "{:?}", h.state().app.error());
}

#[test]
fn the_arrow_keys_select_drums_and_enter_opens_the_osu_lane_picker() {
    let scratch = Scratch::new("kittest-drum-keys");
    let mut h = harness_with_a_drum_vst_kit(&scratch, "dawsu! - Drum Keys (Tests) [Test].osu");
    settle_jobs(&mut h, "before the keys");
    let before = rows(&h);
    for _ in 0..2 {
        press(&mut h, Modifiers::NONE, Key::ArrowDown);
    }
    assert_eq!(selected(&h), [1]);
    press(&mut h, Modifiers::SHIFT, Key::ArrowDown);
    press(&mut h, Modifiers::SHIFT, Key::ArrowDown);
    assert_eq!(selected(&h), [1, 2, 3]);
    press(&mut h, Modifiers::SHIFT, Key::ArrowUp);
    assert_eq!(selected(&h), [1, 2]);

    assert!(h.query_by_label("Slot (sample set × sound)").is_none());
    press(&mut h, Modifiers::NONE, Key::Enter);
    assert!(h.query_by_label("Slot (sample set × sound)").is_some(), "Enter opens the picker");
    press(&mut h, Modifiers::NONE, Key::Delete);
    assert_eq!(rows(&h), before, "the open picker keeps the keys");
    press(&mut h, Modifiers::NONE, Key::Escape);
    assert!(h.query_by_label("Slot (sample set × sound)").is_none());
    assert!(h.state().drum_ui.setup, "Escape closes only the picker");
}

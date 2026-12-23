//! Headless journeys for a drum lane that unfolds into its sounds: group from the lane menu, fold
//! with the arrow, draw on the folded lane, and take a sound out again.

use super::{CTRL, Scratch, harness_with_a_drum_vst_kit};
use crate::Native;
use crate::lanes::HeaderRow;
use dawsu_editor::tools::ToolKind;
use eframe::egui::{self, Event, Modifiers, PointerButton, Pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};

type H = Harness<'static, Native>;

fn kit(name: &str) -> (Scratch, H) {
    let scratch = Scratch::new(name);
    let mut h = harness_with_a_drum_vst_kit(&scratch, "dawsu! - Drum Pieces (Tests) [Test].osu");
    h.state_mut().drum_ui.setup = false;
    h.state_mut().app.reset_fresh_open_for_tests();
    h.state_mut().app.set_normal_protection(false);
    h.run_steps(3);
    (scratch, h)
}

fn click(h: &mut H, at: Pos2, button: PointerButton, modifiers: Modifiers) {
    h.input_mut().events.push(Event::ModifiersChanged(modifiers));
    h.input_mut().events.push(Event::PointerMoved(at));
    h.step();
    for pressed in [true, false] {
        h.input_mut().events.push(Event::PointerButton { pos: at, button, pressed, modifiers });
        h.step();
    }
    h.input_mut().events.push(Event::ModifiersChanged(Modifiers::NONE));
    h.run_steps(2);
}

/// The shown rows as (kind, name): `P` an unfolded piece, `s` a sound under it, `L` a lane.
fn shown(h: &H) -> Vec<(char, String)> {
    let lanes = &h.state().lanes;
    let row = |header: &HeaderRow| match header {
        HeaderRow::Piece(i) => Some(('P', lanes.pieces[*i].name.clone())),
        HeaderRow::Lane(i) => Some((if lanes.rows[*i].layer { 's' } else { 'L' }, lanes.rows[*i].name.clone())),
        _ => None,
    };
    lanes.header.iter().filter_map(row).collect()
}

/// The point on the header of the shown row `slot`, on its number.
fn header(h: &H, slot: usize) -> Pos2 {
    let g = h.state().view.drop_geom;
    egui::pos2(g.outer.left() + 18.0, g.rows_top + (slot as f32 + 0.5) * g.row_h)
}

fn grid(h: &H, slot: usize, ms: f64) -> Pos2 {
    let s = h.state();
    let g = s.view.drop_geom;
    egui::pos2(g.time_left + s.view.x_of(ms), g.rows_top + (slot as f32 + 0.5) * g.row_h)
}

fn menu(h: &mut H, slot: usize, item: &str) {
    let at = header(h, slot);
    click(h, at, PointerButton::Secondary, Modifiers::NONE);
    h.get_by_label(item).click();
    h.run_steps(3);
}

/// Groups the first three lanes and returns their names.
fn group(h: &mut H) -> Vec<String> {
    let names: Vec<String> = shown(h).into_iter().take(3).map(|r| r.1).collect();
    for slot in 0..3 {
        let at = header(h, slot);
        click(h, at, PointerButton::Primary, if slot == 0 { Modifiers::NONE } else { CTRL });
    }
    menu(h, 1, "Put selected drums in one lane");
    assert_eq!(h.state().app.error(), None);
    names
}

fn hits_on(h: &H, scene_row: usize) -> usize {
    let composer = &h.state().app.document().unwrap().composer;
    composer.hitsounds().moments().iter().filter(|m| m.has_hit(&composer.lanes[scene_row])).count()
}

#[test]
fn drums_group_into_one_lane_that_unfolds_and_draws_its_main_sound() {
    let (_scratch, mut h) = kit("kittest-drum-pieces");
    let before = shown(&h);
    group(&mut h);
    let folded = shown(&h);
    assert_eq!(folded.len(), before.len() - 2, "three lanes became one: {folded:?}");
    let piece = folded[0].1.clone();
    assert_eq!(folded[0].0, 'L');

    // Drawing on the folded lane adds the main sound.
    let members = h.state().lanes.rows[0].members.clone();
    let counts = |h: &H| members.iter().map(|&m| hits_on(h, m)).collect::<Vec<_>>();
    let had = counts(&h);
    h.state_mut().app.set_tool(ToolKind::Draw);
    h.run_steps(1);
    let free = (1..200).map(|i| f64::from(i) * 250.0).find(|ms| {
        let row = &h.state().lanes.rows[0];
        row.hits_ms.iter().all(|t| (t - ms).abs() > 60.0) && h.state().view.x_of(*ms) > 20.0
    });
    let at = grid(&h, 0, free.unwrap());
    click(&mut h, at, PointerButton::Primary, Modifiers::NONE);
    // One of the sounds can have several lanes, so the kit piece has at least three.
    let mut drawn = had.clone();
    drawn[0] += 1;
    assert_eq!(counts(&h), drawn, "only the main sound gets the hit");

    // The arrow unfolds it: a row for the drum, then one lane for each sound.
    let show = format!("Show the sounds of {piece}");
    h.get_by_label(&show).click();
    h.run_steps(3);
    let kinds: String = shown(&h).iter().take(5).map(|r| r.0).collect();
    assert_eq!(kinds, "PsssL", "{:?}", shown(&h));
    let head = &h.state().lanes.pieces[0];
    assert_eq!(head.hits_ms.len(), had.iter().sum::<usize>() + 1, "the drum's row still shows every hit");

    // Its row takes no drawing.
    let (at, all) = (grid(&h, 0, free.unwrap() + 125.0), counts(&h));
    click(&mut h, at, PointerButton::Primary, Modifiers::NONE);
    assert_eq!(counts(&h), all);
    h.get_by_label(&format!("Hide the sounds of {piece}")).click();
    h.run_steps(3);
    assert_eq!(shown(&h), folded);
}

#[test]
fn the_menu_picks_the_main_sound_and_takes_a_sound_out_and_undo_follows() {
    let (_scratch, mut h) = kit("kittest-drum-pieces-menu");
    let before = shown(&h);
    group(&mut h);
    let piece = shown(&h)[0].1.clone();
    h.get_by_label(&format!("Show the sounds of {piece}")).click();
    h.run_steps(3);
    let sounds = shown(&h)[1..4].to_vec();

    let at = header(&h, 1);
    click(&mut h, at, PointerButton::Secondary, Modifiers::NONE);
    assert!(h.get_by_label("Make main sound").accesskit_node().is_disabled(), "the first sound is the main one already");
    h.key_press(egui::Key::Escape);
    h.run_steps(2);

    menu(&mut h, 3, "Make main sound");
    assert_eq!(shown(&h)[1..4], [sounds[2].clone(), sounds[0].clone(), sounds[1].clone()]);
    menu(&mut h, 2, "Take out of this drum");
    assert_eq!(shown(&h).iter().filter(|r| r.0 == 's').count(), 2);
    for _ in 0..3 {
        h.key_press_modifiers(CTRL, egui::Key::Z);
        h.run_steps(3);
    }
    assert_eq!(shown(&h), before, "three steps, three Undos");
}

#[test]
fn a_group_moves_as_a_whole_and_a_color_goes_to_its_main_sound() {
    use dawsu_application::drum_view::DrumMapAction;
    let (_scratch, mut h) = kit("kittest-drum-pieces-move");
    group(&mut h);
    let folded = shown(&h);
    let state = h.state_mut();
    let picked = state.lanes.rows[0].members.clone();
    let main = state.lanes.rows[0].colour_key.clone();
    assert_eq!(crate::lane_select::picked_colour_keys(&state.lanes, &picked), std::slice::from_ref(&main), "the others are shades of it");

    let moves = |state: &Native, from: &str, to: &str, after| {
        let scene = state.scene.as_ref().unwrap();
        crate::timeline_dnd::drum_rows_moves(scene.drum_rows.as_deref().unwrap(), scene, &[from.to_owned()], to, after)
    };
    // The lane below goes above the drum, then the drum above that lane again: its sounds stay together.
    let next = state.lanes.rows[1].colour_key.clone();
    for (from, to, first) in [(&next, &main, 1), (&main, &next, 0)] {
        let moves = moves(h.state(), from, to, false);
        let state = h.state_mut();
        crate::drums::act(&mut state.app, &mut state.drums, DrumMapAction::MoveRows { moves });
        h.run_steps(3);
        assert_eq!(h.state().app.error(), None);
        assert_eq!(shown(&h)[0], folded[first]);
        assert_eq!(shown(&h).len(), folded.len());
    }
    assert_eq!(shown(&h), folded);
}

#[test]
fn a_box_does_not_start_on_the_row_of_an_unfolded_drum() {
    let (_scratch, mut h) = kit("kittest-drum-pieces-box");
    group(&mut h);
    let piece = shown(&h)[0].1.clone();
    h.get_by_label(&format!("Show the sounds of {piece}")).click();
    h.run_steps(3);
    let row = h.state().lanes.rows[0].scene_row;
    assert!(h.state_mut().app.toggle_step_hit(row, 1000.0));
    h.state_mut().app.set_tool(ToolKind::Select);
    h.run_steps(2);
    let drag = |h: &mut H, slot: usize| {
        let (from, to) = (grid(h, slot, 750.0), grid(h, 1, 1250.0));
        h.input_mut().events.push(Event::PointerMoved(from));
        h.step();
        h.input_mut().events.push(Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
        h.step();
        for t in [0.3, 0.7, 1.0] {
            h.input_mut().events.push(Event::PointerMoved(from + (to - from) * t));
            h.step();
        }
        h.input_mut().events.push(Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
        h.run_steps(2);
        h.state().app.document().unwrap().composer.selected.items().len()
    };
    assert_eq!(drag(&mut h, 0), 0, "the drum's own row takes no clicks");
    assert!(drag(&mut h, 1) > 0, "a box on the lane under it selects the hit");
}

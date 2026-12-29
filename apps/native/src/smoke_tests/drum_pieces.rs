//! Headless journeys for a drum lane that unfolds into its sounds: group from the lane menu, fold
//! with the arrow, draw on the folded lane, and take a sound out again.

use super::drums_copy_paste::grid_point;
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

/// The shown rows as (kind, name): `s` a sound under its unfolded drum, `L` any other lane.
fn shown(h: &H) -> Vec<(char, String)> {
    let lanes = &h.state().lanes;
    let row = |header: &HeaderRow| match header {
        HeaderRow::Lane(i) => Some((if lanes.rows[*i].layer { 's' } else { 'L' }, lanes.rows[*i].name.clone())),
        _ => None,
    };
    lanes.header.iter().filter_map(row).collect()
}

/// The scene rows of the first `n` shown lanes.
fn top_lanes(h: &H, n: usize) -> Vec<usize> {
    h.state().lanes.shown().into_iter().take(n).collect()
}

fn unfold(h: &mut H) {
    let piece = shown(h)[0].1.clone();
    h.get_by_label(&format!("Show the sounds of {piece}")).click();
    h.run_steps(3);
}

/// The point on the header of the shown row `slot`, on its number.
fn header(h: &H, slot: usize) -> Pos2 {
    let g = h.state().view.drop_geom;
    egui::pos2(g.outer.left() + 18.0, g.rows_top + (slot as f32 + 0.5) * g.row_h)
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
    let at = grid_point(&h, free.unwrap(), 0.0);
    click(&mut h, at, PointerButton::Primary, Modifiers::NONE);
    // One of the sounds can have several lanes, so the kit piece has at least three.
    let mut drawn = had.clone();
    drawn[0] += 1;
    assert_eq!(counts(&h), drawn, "only the main sound gets the hit");

    // The arrow unfolds it: the drum's own lane is its main sound, then one lane for each other sound.
    let show = format!("Show the sounds of {piece}");
    h.get_by_label(&show).click();
    h.run_steps(3);
    let kinds: String = shown(&h).iter().take(4).map(|r| r.0).collect();
    assert_eq!(kinds, "LssL", "{:?}", shown(&h));
    let head = &h.state().lanes.rows[0];
    assert_eq!((head.name.as_str(), head.scene_row), (piece.as_str(), members[0]), "the drum's lane is its main sound");
    assert_eq!(head.hits_ms.len(), head.members.iter().map(|&m| hits_on(&h, m)).sum::<usize>(), "with only that sound's hits");

    // Its lane and the lane under it each take their own hits.
    for slot in 0..2 {
        let row = h.state().lanes.rows[slot].clone();
        let free = (1..200).map(|i| f64::from(i) * 250.0).find(|ms| row.hits_ms.iter().all(|t| (t - ms).abs() > 60.0) && h.state().view.x_of(*ms) > 20.0);
        let before = counts(&h);
        let at = grid_point(&h, free.unwrap(), slot as f32);
        h.input_mut().time = Some(h.ctx.input(|i| i.time) + 1.0);
        click(&mut h, at, PointerButton::Primary, Modifiers::NONE);
        // A sound can have several equivalent lanes. The existing hit and timing point choose its index.
        let after = counts(&h);
        let changed: Vec<_> = (0..members.len()).filter(|&i| after[i] != before[i]).collect();
        let [i] = changed.as_slice() else { panic!("one new hit on row {slot}: {before:?} -> {after:?}") };
        assert_eq!(after[*i], before[*i] + 1);
        assert!(row.members.contains(&members[*i]), "slot {slot}: lane {} belongs to {:?}", members[*i], row.members);
        assert_eq!(h.state().lanes.rows[slot].hits_ms.len(), row.hits_ms.len() + 1);
    }
    h.get_by_label(&format!("Hide the sounds of {piece}")).click();
    h.run_steps(3);
    assert_eq!(shown(&h), folded);
}

#[test]
fn an_expanded_articulation_sits_under_the_main_sound() {
    let (_scratch, mut h) = kit("kittest-drum-piece-labels");
    group(&mut h);
    unfold(&mut h);
    let slots = |index: usize| crate::timeline::header_layout::header_slots(0., 250., &h.state().lanes.rows[index]);
    let main = slots(0);
    let ghost = slots(1);
    assert!(main.arrow.is_some() && ghost.arrow.is_none());
    assert!(ghost.name_left > main.name_left, "the articulation is indented to the right of its parent");
    assert_eq!((ghost.mute, ghost.solo), (main.mute, main.solo));
    assert!(ghost.name_right - ghost.name_left >= 54.);
}

#[test]
fn the_menu_picks_the_main_sound_and_takes_a_sound_out_and_undo_follows() {
    let (_scratch, mut h) = kit("kittest-drum-pieces-menu");
    let before = shown(&h);
    group(&mut h);
    let piece = shown(&h)[0].1.clone();
    h.get_by_label(&format!("Show the sounds of {piece}")).click();
    h.run_steps(3);
    let sounds = top_lanes(&h, 3);

    let at = header(&h, 0);
    click(&mut h, at, PointerButton::Secondary, Modifiers::NONE);
    assert!(h.get_by_label("Make main sound").accesskit_node().is_disabled(), "the first sound is the main one already");
    assert!(!h.get_by_label("Take out of this drum").accesskit_node().is_disabled(), "the main sound can leave the drum too");
    h.key_press(egui::Key::Escape);
    h.run_steps(2);

    menu(&mut h, 2, "Make main sound");
    assert_eq!(top_lanes(&h, 3), [sounds[2], sounds[0], sounds[1]]);
    menu(&mut h, 1, "Take out of this drum");
    assert_eq!(shown(&h).iter().filter(|r| r.0 == 's').count(), 1);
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
fn a_box_starts_on_the_lane_of_an_unfolded_drum() {
    let (_scratch, mut h) = kit("kittest-drum-pieces-box");
    group(&mut h);
    let piece = shown(&h)[0].1.clone();
    h.get_by_label(&format!("Show the sounds of {piece}")).click();
    h.run_steps(3);
    let row = h.state().lanes.rows[0].scene_row;
    assert!(h.state_mut().app.toggle_step_hit(row, 1000.0));
    h.state_mut().app.set_tool(ToolKind::Select);
    h.run_steps(2);
    let drag = |h: &mut H, slot: f32| {
        let (from, to) = (grid_point(h, 750.0, slot), grid_point(h, 1250.0, 1.0));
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
    assert!(drag(&mut h, 0.0) > 0, "a box from the drum's main lane selects its hit");
}

/// Folded, M mutes every sound and a dropped file goes to the main one. Unfolded, each lane has its
/// own M, S and drop target.
#[test]
fn mute_solo_and_drops_go_to_the_sound_whose_lane_it_is() {
    use crate::timeline_dnd::{DropTarget, hit_test_lane_drop};
    let (_scratch, mut h) = kit("kittest-drum-pieces-mix");
    group(&mut h);
    // M and S on a selected lane act on every selected lane, so another lane is picked.
    let other = header(&h, 1);
    click(&mut h, other, PointerButton::Primary, Modifiers::NONE);
    let press = |h: &mut H, slot: usize, solo: bool| {
        let at = {
            let (s, g) = (h.state(), h.state().view.drop_geom);
            let slots = crate::timeline::header_layout::header_slots(g.outer.left(), g.time_left, &s.lanes.rows[slot]);
            egui::pos2(if solo { slots.solo } else { slots.mute } + 8.0, g.rows_top + (slot as f32 + 0.5) * g.row_h)
        };
        click(h, at, PointerButton::Primary, Modifiers::NONE);
        h.run_steps(2);
    };
    let muted = |h: &H| h.state().lanes.rows[..3].iter().map(|r| r.muted).collect::<Vec<_>>();
    let solo = |h: &H| h.state().lanes.rows[..3].iter().map(|r| r.solo).collect::<Vec<_>>();
    let drop_row = |h: &H, slot: usize| match hit_test_lane_drop(&h.state().view.drop_geom, &h.state().lanes, header(h, slot), false) {
        Some(DropTarget::ReplaceRow { scene_row, .. }) => scene_row,
        other => panic!("slot {slot}: {other:?}"),
    };

    let main = h.state().lanes.rows[0].scene_row;
    assert_eq!(drop_row(&h, 0), main);
    press(&mut h, 0, false);
    unfold(&mut h);
    assert_eq!(muted(&h), [true; 3], "M on the folded drum mutes all of its sounds");
    press(&mut h, 0, false);
    assert_eq!(muted(&h), [false, true, true], "M on the drum's lane is its main sound's");
    press(&mut h, 1, true);
    assert_eq!(solo(&h), [false, true, false], "S on the lane under it is that sound's");
    let sounds = top_lanes(&h, 3);
    assert_eq!(sounds[0], main);
    assert_eq!([0, 1, 2].map(|slot| drop_row(&h, slot)), sounds[..]);
}

/// Used only hides the sounds without hits; the drum's own lane stays above a sound that has some.
#[test]
fn a_filtered_drum_keeps_its_lane_and_stays_unfolded() {
    let (_scratch, mut h) = kit("kittest-drum-pieces-filter");
    group(&mut h);
    unfold(&mut h);
    let sounds = top_lanes(&h, 3);
    let scene = h.state().scene.as_ref().unwrap();
    let options = crate::popovers::LaneOptions { used: Some(vec![scene.lanes[sounds[1]].key.clone()]), ..Default::default() };
    let lanes = crate::timeline::drum_rows::drum_lanes_with(scene, scene.drum_rows.as_deref().unwrap(), &options);
    assert_eq!(lanes.shown(), sounds[..2]);
    assert!(lanes.folded(scene).is_empty(), "no lane is folded away");
}

/// Every drum lane and each of its hits has the color of its row in Drum Map Setup: its own color,
/// else its kind's standard color. Rows that share a pitch and lanes with an osu! lane color do too.
#[test]
fn every_sound_has_the_color_of_its_drum_map_setup_row() {
    use dawsu_application::drum_view::DrumMapAction;
    let (_scratch, mut h) = kit("kittest-drum-pieces-colors");
    group(&mut h);
    unfold(&mut h);
    let sounds = top_lanes(&h, 3);
    let state = h.state_mut();
    let (index, keys) = {
        let scene = state.scene.as_ref().unwrap();
        let drums = scene.drum_rows.as_ref().unwrap();
        let index = |lane: usize| drums.iter().find(|d| d.row == Some(lane)).and_then(|d| d.drum_row_index).expect("a drum map row");
        (sounds.iter().map(|&lane| index(lane)).collect::<Vec<_>>(), sounds.iter().map(|&lane| scene.lanes[lane].colour_key.clone()).collect::<Vec<_>>())
    };
    state.app.set_lanes_color(&keys, Some("#010203")).unwrap();
    for &row_index in &index {
        crate::drums::act(&mut state.app, &mut state.drums, DrumMapAction::SetMidiNote { row_index, midi_note: Some(38) });
    }
    crate::drums::act(&mut state.app, &mut state.drums, DrumMapAction::SetRowColor { row_index: index[1], color: Some("#ab12cd".into()) });
    let free = (4..200).map(|i| f64::from(i) * 250.0).find(|ms| state.lanes.rows[..3].iter().all(|r| r.hits_ms.iter().all(|t| (t - ms).abs() > 60.0)));
    for &lane in &sounds {
        assert!(state.app.toggle_step_hit(lane, free.unwrap()));
    }
    h.run_steps(3);
    assert_eq!(h.state().app.error(), None);

    let check = |h: &H, folded: bool| {
        let state = h.state();
        let (scene, view) = (state.scene.as_ref().unwrap(), state.drum_view.as_ref().unwrap());
        assert_eq!(state.lanes.rows[0].is_folded_piece(), folded);
        for (place, (&lane, &index)) in sounds.iter().zip(&index).enumerate() {
            let setup = crate::drum_setup_table::row_colour(&view.rows[index], view, Some(scene)).current;
            assert_eq!(setup, if place == 1 { "#ab12cd" } else { view.rows[index].standard_color.as_str() }, "Setup row {index}");
            let row = if folded { &state.lanes.rows[0] } else { &state.lanes.rows[place] };
            if !folded || place == 0 {
                assert_eq!((row.scene_row, row.colour.as_deref()), (lane, Some(setup.as_str())), "lane {place}");
            }
            let name = scene.drum_rows.iter().flatten().find(|d| d.row == Some(lane)).unwrap().name.clone().unwrap();
            let hits: Vec<_> = (0..row.hits_ms.len()).filter(|&hit| row.hit_name(hit) == name).collect();
            assert!(!hits.is_empty(), "{name} has a hit");
            for hit in hits {
                assert_eq!(row.piece.as_ref().unwrap().sound(hit).unwrap().colour.as_deref(), Some(setup.as_str()), "a hit of {name}");
            }
        }
    };
    check(&h, false);
    let piece = shown(&h)[0].1.clone();
    h.get_by_label(&format!("Hide the sounds of {piece}")).click();
    h.run_steps(3);
    check(&h, true);
}

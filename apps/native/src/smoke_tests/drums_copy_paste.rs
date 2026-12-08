//! Headless journeys for Copy, Cut, Paste and Duplicate in the Drums tab (R-DRUMS-COPY-PASTE):
//! drum notes picked with a click or a marquee copy with Ctrl+C, and Ctrl+V pastes them at the
//! playhead on the same drum rows (the same osu! lanes), as one Undo step. A real window sends
//! Ctrl+C / Ctrl+V as egui's `Copy` and `Paste` events (or `PasteImage` when the system clipboard
//! holds only a picture), never as key presses, so the journeys send those too.

use super::{CTRL, Scratch, build_harness, copy_fixture_map, open_copied_map, open_menu, replace_focused_text, selection_count, settle_jobs};
use crate::Native;
use dawsu_editor::tools::ToolKind;
use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use std::sync::Arc;

type H = Harness<'static, Native>;

/// A copied map in the Drums tab with the Select tool, its first jobs settled.
fn drums_mode(name: &str) -> (Scratch, H) {
    let scratch = Scratch::new(name);
    let map_path = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Drum Copy (Tests) [Test].osu");
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map_path);
    harness.get_by_label("Drums").click();
    harness.run_steps(3);
    settle_jobs(&mut harness, "after entering Drums mode");
    assert!(harness.state().drum_view.as_ref().is_some_and(|v| v.enabled), "the Drums tab is on");
    assert!(harness.state().app.drum_row_groups().is_some(), "the drum rows route to osu! lanes");
    harness.state_mut().app.reset_fresh_open_for_tests();
    harness.state_mut().app.set_tool(ToolKind::Select);
    harness.run_steps(2);
    (scratch, harness)
}

/// Every hit as (time ms, lane key), sorted.
fn hits(native: &Native) -> Vec<(i64, String)> {
    let doc = native.app.document().unwrap();
    let mut out: Vec<(i64, String)> = doc
        .composer
        .hitsounds()
        .moments()
        .iter()
        .flat_map(|m| m.hits().map(move |lane| (m.time().ms().round() as i64, dawsu_application::lane_layout_key(lane))))
        .collect();
    out.sort();
    out
}

/// The selected hits as (time ms, lane key), sorted.
fn selected(native: &Native) -> Vec<(i64, String)> {
    let doc = native.app.document().unwrap();
    let moments = doc.composer.hitsounds().moments();
    let mut out: Vec<(i64, String)> =
        doc.composer.selected.items().iter().map(|k| (moments[k.moment].time().ms().round() as i64, dawsu_application::lane_layout_key(&k.lane))).collect();
    out.sort();
    out
}

/// The point over the lane grid at `ms` on display slot `slot` (0 = the top drum row).
fn grid_point(h: &H, ms: f64, slot: f32) -> egui::Pos2 {
    let s = h.state();
    let g = s.view.drop_geom;
    egui::pos2(g.time_left + s.view.x_of(ms), g.rows_top + (slot + 0.5) * g.row_h)
}

/// Sends one clipboard event as a real window does, with the pointer resting on the drum rows.
fn clipboard(h: &mut H, event: egui::Event) {
    let pt = grid_point(h, 2500.0, 2.0);
    h.input_mut().events.push(egui::Event::PointerMoved(pt));
    h.run_steps(2);
    h.input_mut().events.push(event);
    h.run_steps(2);
}

fn press(h: &mut H, pos: egui::Pos2, pressed: bool) {
    h.input_mut().events.push(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
    h.run_steps(1);
}

fn drag(h: &mut H, from: egui::Pos2, to: egui::Pos2) {
    h.input_mut().events.push(egui::Event::PointerMoved(from));
    h.run_steps(1);
    press(h, from, true);
    for i in 1..=6 {
        h.input_mut().events.push(egui::Event::PointerMoved(from + (to - from) * (i as f32 / 6.0)));
        h.run_steps(1);
    }
    press(h, to, false);
    h.run_steps(2);
}

/// A marquee from before the first note to 2200 ms over the top five drum rows, with the view
/// scrolled back to the song start (moving the playhead scrolls it). The wait keeps a press on
/// the last marquee's start point from counting as a double click.
fn marquee(h: &mut H) {
    h.state_mut().app.seek(0.0);
    h.state_mut().view.start_ms = -1000.0;
    h.run_steps(40);
    let (a, b) = (grid_point(h, -200.0, 0.0), grid_point(h, 2200.0, 4.0));
    drag(h, a, b);
}

/// Moves the playhead to `ms` and returns where it landed.
fn playhead_to(h: &mut H, ms: f64) -> i64 {
    h.state_mut().app.seek(ms);
    h.run_steps(2);
    h.state().app.position_ms().round() as i64
}

/// `before` plus `copied` shifted so its first hit lands on `at`.
fn with_paste(before: &[(i64, String)], copied: &[(i64, String)], at: i64) -> Vec<(i64, String)> {
    let shift = at - copied.iter().map(|(t, _)| *t).min().unwrap();
    let mut want = before.to_vec();
    want.extend(copied.iter().map(|(t, k)| (t + shift, k.clone())));
    want.sort();
    want.dedup();
    want
}

/// Copy, move the playhead, paste; then one Undo takes the whole paste away.
fn copy_move_paste(h: &mut H, copy: egui::Event, paste: egui::Event) {
    let before = hits(h.state());
    let copied = selected(h.state());
    assert!(!copied.is_empty(), "drum notes are selected");
    clipboard(h, copy);
    let at = playhead_to(h, 5000.0);
    assert!(at > copied.iter().map(|(t, _)| *t).max().unwrap(), "the playhead is past the copied notes");
    clipboard(h, paste);
    assert_eq!(hits(h.state()), with_paste(&before, &copied, at), "the paste lands at the playhead on the same drum rows");
    h.key_press_modifiers(CTRL, egui::Key::Z);
    h.run_steps(2);
    assert_eq!(hits(h.state()), before, "one Undo takes the whole paste away");
}

#[test]
fn drums_marquee_copy_and_paste_at_the_playhead_on_the_same_rows() {
    let (_s, mut h) = drums_mode("kittest-drums-copy-marquee");
    marquee(&mut h);
    assert!(selection_count(h.state()) > 1, "a marquee over the drum rows selects their notes");
    copy_move_paste(&mut h, egui::Event::Copy, egui::Event::Paste("text from another app".into()));
}

#[test]
fn drums_click_copy_and_paste_on_a_row_of_several_osu_lanes() {
    let (_s, mut h) = drums_mode("kittest-drums-copy-click");
    // A drum row made of several osu! lanes (`DrumRowGroups`): the paste stays on its lane.
    let (slot, ms) = {
        let s = h.state();
        let shown: Vec<usize> = s.lanes.header.iter().filter_map(|r| if let crate::lanes::HeaderRow::Lane(i) = r { Some(*i) } else { None }).collect();
        shown
            .iter()
            .enumerate()
            .find_map(|(slot, &i)| {
                let row = &s.lanes.rows[i];
                (row.members.len() > 1 && !row.hits_ms.is_empty()).then(|| (slot, row.hits_ms[0]))
            })
            .expect("a drum row of several lanes with a hit")
    };
    let at = grid_point(&h, ms, slot as f32);
    h.input_mut().events.push(egui::Event::PointerMoved(at));
    h.run_steps(1);
    press(&mut h, at, true);
    press(&mut h, at, false);
    h.run_steps(2);
    assert_eq!(selection_count(h.state()), 1, "a click picks the drum note");
    // Only a picture on the system clipboard (a screenshot): Ctrl+V comes as `PasteImage`.
    let picture = egui::Event::PasteImage(Arc::new(egui::ColorImage::filled([2, 2], egui::Color32::WHITE)));
    copy_move_paste(&mut h, egui::Event::Copy, picture);
}

#[test]
fn drums_ctrl_keys_copy_paste_cut_and_duplicate() {
    let (_s, mut h) = drums_mode("kittest-drums-copy-keys");
    let before = hits(h.state());
    marquee(&mut h);
    let copied = selected(h.state());
    assert!(copied.len() > 1);
    // Ctrl+C / Ctrl+V as key presses (other platforms and the test harness).
    h.key_press_modifiers(CTRL, egui::Key::C);
    h.run_steps(2);
    let at = playhead_to(&mut h, 5000.0);
    h.key_press_modifiers(CTRL, egui::Key::V);
    h.run_steps(2);
    assert_eq!(hits(h.state()), with_paste(&before, &copied, at));
    h.key_press_modifiers(CTRL, egui::Key::Z);
    h.run_steps(2);
    assert_eq!(hits(h.state()), before);

    // Ctrl+D duplicates the drum notes after themselves, on the same rows, as one step.
    marquee(&mut h);
    let copied = selected(h.state());
    h.key_press_modifiers(CTRL, egui::Key::D);
    h.run_steps(2);
    // A copy can merge with a note already there (one hitnormal per moment), so check each new
    // note is a copy of a selected one moved by one shift, on its own lane.
    let duplicated = hits(h.state());
    let added: Vec<(i64, String)> = duplicated.iter().filter(|x| !before.contains(x)).cloned().collect();
    assert!(added.len() > 1, "Ctrl+D adds copies");
    // The shift most new notes share with a selected note on the same lane.
    let mut shifts: Vec<i64> = added.iter().flat_map(|(ta, la)| copied.iter().filter(move |(_, lc)| lc == la).map(move |(tc, _)| ta - tc)).collect();
    shifts.sort();
    let shift = *shifts.iter().max_by_key(|s| shifts.iter().filter(|x| x == s).count()).unwrap();
    assert!(shift > 0, "the copies come after the notes");
    for (t, lane) in &added {
        assert!(copied.contains(&(t - shift, lane.clone())), "the new {lane} at {t} ms is a copy on its drum row");
    }
    h.key_press_modifiers(CTRL, egui::Key::Z);
    h.run_steps(2);
    assert_eq!(hits(h.state()), before);
    assert_eq!(h.state().app.tool(), ToolKind::Select, "Ctrl+D and Ctrl+Z leave the tool alone");

    // Cut (a real window's `Cut` event) takes the notes away and Paste puts them at the playhead.
    marquee(&mut h);
    let cut = selected(h.state());
    clipboard(&mut h, egui::Event::Cut);
    let without: Vec<(i64, String)> = before.iter().filter(|x| !cut.contains(x)).cloned().collect();
    assert_eq!(hits(h.state()), without, "Cut takes the drum notes away");
    let at = playhead_to(&mut h, 5000.0);
    clipboard(&mut h, egui::Event::Paste("x".into()));
    assert_eq!(hits(h.state()), with_paste(&without, &cut, at));
}

/// The text lines this frame put on the system clipboard after `event`.
fn copied_text(h: &mut H, event: egui::Event) -> Vec<String> {
    h.input_mut().events.push(event);
    h.step();
    let out =
        h.output().platform_output.commands.iter().filter_map(|c| if let egui::OutputCommand::CopyText(t) = c { Some(t.clone()) } else { None }).collect();
    h.run_steps(1);
    out
}

fn text_line() -> Vec<String> {
    vec![crate::input::CLIPBOARD_TEXT.to_owned()]
}

/// A real window only sends Ctrl+V when the system clipboard holds something, so Copy and Cut of
/// drum notes also put a short text line there; with nothing picked the clipboard is left alone.
#[test]
fn drums_copy_and_cut_put_a_text_line_on_the_system_clipboard() {
    let (_s, mut h) = drums_mode("kittest-drums-copy-system-clipboard");
    let pt = grid_point(&h, 2500.0, 2.0);
    h.input_mut().events.push(egui::Event::PointerMoved(pt));
    h.run_steps(2);
    assert_eq!(selection_count(h.state()), 0);
    assert!(copied_text(&mut h, egui::Event::Copy).is_empty(), "nothing picked: the system clipboard stays as it was");

    marquee(&mut h);
    let copied = selected(h.state());
    assert!(!copied.is_empty());
    h.input_mut().events.push(egui::Event::PointerMoved(pt));
    h.run_steps(2);
    assert_eq!(copied_text(&mut h, egui::Event::Copy), text_line(), "Copy");
    // The text line comes back as `Paste(text)`: the drum notes paste, not the text.
    let before = hits(h.state());
    let at = playhead_to(&mut h, 5000.0);
    clipboard(&mut h, egui::Event::Paste(crate::input::CLIPBOARD_TEXT.to_owned()));
    assert_eq!(hits(h.state()), with_paste(&before, &copied, at));

    marquee(&mut h);
    h.input_mut().events.push(egui::Event::PointerMoved(pt));
    h.run_steps(2);
    let ctrl_c = egui::Event::Key { key: egui::Key::C, physical_key: None, pressed: true, repeat: false, modifiers: CTRL };
    assert_eq!(copied_text(&mut h, ctrl_c), text_line(), "Ctrl+C as a key press");
    assert_eq!(copied_text(&mut h, egui::Event::Cut), text_line(), "Cut");
}

/// Keysounds: Copy and Cut of picked notes put the same text line on the system clipboard, and
/// that line coming back as `Paste(text)` pastes the notes.
#[test]
fn keysounds_copy_and_cut_put_a_text_line_on_the_system_clipboard() {
    let scratch = Scratch::new("kittest-keys-copy-system-clipboard");
    let map_path = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Keys Copy (Tests) [Test].osu");
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, map_path);
    h.get_by_label("Keysounds").click();
    h.run_steps(3);
    assert!(h.state().keys_mode, "Keysounds mode is on");
    {
        let native = h.state_mut();
        native.roll.run(&mut native.app, crate::roll::Ask::AddTrack);
        let tid = native.roll.track_id().expect("a keysound track");
        native
            .roll
            .send(&mut native.app, serde_json::json!({ "kind": "add_note", "trackId": tid, "startMs": 1000.0, "endMs": 1200.0, "pitch": 60, "velocity": 100 }));
    }
    h.run_steps(2);
    let notes = |h: &H| h.state().roll.summary.as_ref().unwrap().active().unwrap().notes.len();
    assert_eq!(notes(&h), 1);
    assert!(copied_text(&mut h, egui::Event::Copy).is_empty(), "nothing picked: the system clipboard stays as it was");
    h.key_press_modifiers(CTRL, egui::Key::A);
    h.run_steps(2);
    assert_eq!(copied_text(&mut h, egui::Event::Copy), text_line(), "Copy");
    assert_eq!(copied_text(&mut h, egui::Event::Cut), text_line(), "Cut");
    assert_eq!(notes(&h), 0, "Cut takes the note away");
    h.state_mut().app.seek(3000.0);
    h.run_steps(1);
    h.input_mut().events.push(egui::Event::Paste(crate::input::CLIPBOARD_TEXT.to_owned()));
    h.run_steps(2);
    assert_eq!(notes(&h), 1, "the text line coming back as Paste pastes the note");

    // Only a picture on the system clipboard (a screenshot): Ctrl+V comes as `PasteImage`, once.
    h.state_mut().app.seek(5000.0);
    h.run_steps(1);
    h.input_mut().events.push(egui::Event::PasteImage(Arc::new(egui::ColorImage::filled([2, 2], egui::Color32::WHITE))));
    h.run_steps(2);
    assert_eq!(notes(&h), 2, "Ctrl+V with only a picture on the system clipboard pastes the note once");
}

/// Steps `count` frames and returns every `CopyText` emitted across them.
fn step_collecting_copy_text(h: &mut H, count: usize) -> Vec<String> {
    let mut out = Vec::new();
    for _ in 0..count {
        h.step();
        out.extend(h.output().platform_output.commands.iter().filter_map(|c| match c {
            egui::OutputCommand::CopyText(t) => Some(t.clone()),
            _ => None,
        }));
    }
    out
}

/// Clicks `Edit › <item>` and collects any system clipboard text emitted on the click frames.
fn menu_copy_text(h: &mut H, item: &str) -> Vec<String> {
    let (menu_rect, folded) = open_menu(h, "Edit");
    let target = h
        .query_all_by_label_contains(item)
        .filter(|n| {
            n.accesskit_node().label().is_some_and(|lbl| {
                lbl == item || lbl.strip_prefix(item).is_some_and(|rest| rest.starts_with(' ') || rest.starts_with('\n') || rest.starts_with('\t'))
            })
        })
        .filter(|n| {
            if folded {
                (n.rect().left() - menu_rect.right()).abs() < 40.0
            } else {
                n.rect().top() >= menu_rect.bottom() - 2.0 && (n.rect().left() - menu_rect.left()).abs() < 120.0
            }
        })
        .min_by(|a, b| a.rect().top().total_cmp(&b.rect().top()))
        .unwrap_or_else(|| panic!("Edit › {item} not found in dropdown"));
    target.click();
    step_collecting_copy_text(h, 3)
}

/// Runs a command by exact name through the Command Palette and collects any system clipboard text.
fn palette_copy_text(h: &mut H, query: &str) -> Vec<String> {
    h.key_press_modifiers(CTRL, egui::Key::K);
    h.run_steps(3);
    assert!(h.state().palette.is_open(), "Ctrl+K opens Command Palette");
    replace_focused_text(h, query);
    h.run_steps(2);
    // Use key_down / key_up in separate steps so KeyUp does not overwrite KeyDown's CopyText output.
    h.key_down(egui::Key::Enter);
    let mut out = step_collecting_copy_text(h, 1);
    h.key_up(egui::Key::Enter);
    out.extend(step_collecting_copy_text(h, 2));
    assert!(!h.state().palette.is_open(), "Enter closes Command Palette");
    out
}

/// Edit › Copy / Cut and the Command Palette's Copy / Cut put the same text line on the system
/// clipboard as Ctrl+C / Ctrl+X (and leave it alone when nothing is selected).
#[test]
fn edit_menu_and_command_palette_copy_and_cut_put_a_text_line_on_the_system_clipboard() {
    let (_s, mut h) = drums_mode("kittest-menu-palette-copy-clipboard");
    let before = hits(h.state());
    assert_eq!(selection_count(h.state()), 0);
    assert!(palette_copy_text(&mut h, "copy").is_empty(), "palette Copy with nothing selected leaves the clipboard alone");
    assert!(palette_copy_text(&mut h, "cut").is_empty(), "palette Cut with nothing selected leaves the clipboard alone");

    // Edit › Copy
    marquee(&mut h);
    let copied = selected(h.state());
    assert!(!copied.is_empty());
    assert_eq!(menu_copy_text(&mut h, "Copy"), text_line(), "Edit › Copy");
    let at = playhead_to(&mut h, 5000.0);
    clipboard(&mut h, egui::Event::Paste(crate::input::CLIPBOARD_TEXT.to_owned()));
    assert_eq!(hits(h.state()), with_paste(&before, &copied, at));
    h.key_press_modifiers(CTRL, egui::Key::Z);
    h.run_steps(2);
    assert_eq!(hits(h.state()), before);

    // Edit › Cut
    marquee(&mut h);
    let cut = selected(h.state());
    assert_eq!(menu_copy_text(&mut h, "Cut"), text_line(), "Edit › Cut");
    let without: Vec<(i64, String)> = before.iter().filter(|x| !cut.contains(x)).cloned().collect();
    assert_eq!(hits(h.state()), without, "Edit › Cut removes the selected hits");
    h.key_press_modifiers(CTRL, egui::Key::Z);
    h.run_steps(2);
    assert_eq!(hits(h.state()), before);

    // Command Palette: Copy & Cut
    marquee(&mut h);
    let before_palette_sel = selected(h.state());
    assert!(!before_palette_sel.is_empty(), "selection before Command Palette Copy");
    assert_eq!(palette_copy_text(&mut h, "copy"), text_line(), "Command Palette Copy");
    assert_eq!(palette_copy_text(&mut h, "cut"), text_line(), "Command Palette Cut");
    assert_eq!(hits(h.state()), without, "Command Palette Cut removes the selected hits");
}

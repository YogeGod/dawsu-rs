use super::*;
use egui::{Event, Modifiers, PointerButton};
use egui_kittest::Harness;

struct Fixture {
    session: Session,
    view: Timeline,
    rect: Rect,
}

fn fixture() -> Harness<'static, Fixture> {
    let mut session = Session::silent(std::env::temp_dir().join(format!("dawsu-timeline-{}-{:?}", std::process::id(), std::thread::current().id())));
    session.demo();
    Harness::builder().with_context_setup(crate::theme::apply).build_ui_state(
        |ui, state: &mut Fixture| {
            state.rect = ui.available_rect_before_wrap();
            state.view.show(ui, &mut state.session);
        },
        Fixture { session, view: Timeline::default(), rect: Rect::NOTHING },
    )
}

fn gesture(h: &mut Harness<'_, Fixture>, a: Pos2, b: Pos2, modifiers: Modifiers) {
    for event in [
        Event::PointerMoved(a),
        Event::PointerButton { pos: a, button: PointerButton::Primary, pressed: true, modifiers },
        Event::PointerMoved(b),
        Event::PointerButton { pos: b, button: PointerButton::Primary, pressed: false, modifiers },
    ] {
        h.event_modifiers(event, modifiers);
        h.step();
    }
}

#[test]
fn overview_drag_seeks_without_editing() {
    let mut h = fixture();
    let area = Area::new(h.state().rect);
    let at = area.overview.center();
    gesture(&mut h, area.overview.left_center(), at, Modifiers::NONE);
    let doc = h.state().session.song.as_ref().unwrap();
    assert!((h.state().session.player.position_ms() - doc.duration_ms / 2.).abs() < 1.);
    assert!(!h.state().session.can_undo());
}

#[test]
fn shift_drag_selects_backwards_across_rows() {
    let mut h = fixture();
    let area = Area::new(h.state().rect);
    let a = area.lane(2).center();
    let b = area.lane(1).center();
    gesture(&mut h, a, b, Modifiers::SHIFT);
    let (lo, hi) = h.state().view.selection.unwrap();
    let grid = &h.state().view.grid;
    assert!((lo - grid.row(1).time(0.5)).abs() < 0.1);
    assert!((hi - grid.row(2).time(0.5)).abs() < 0.1);
    assert!(!h.state().session.can_undo());
}

#[test]
fn alt_drag_locks_one_beat_in_one_undo_step() {
    let mut h = fixture();
    let state = h.state();
    let area = Area::new(state.rect);
    let doc = state.session.song.as_ref().unwrap();
    let beat = doc.beats.iter().find(|beat| beat.index == 0 && beat.time_ms >= 400.).unwrap();
    let i = state.view.grid.index(beat.time_ms);
    let row = state.view.grid.row(i);
    let lane = area.lane(i - state.view.top);
    let start = pos2(x_at(lane, row, beat.time_ms), lane.center().y);
    let target = beat.time_ms + 42.;
    let end = pos2(x_at(lane, row, target), start.y);
    gesture(&mut h, start, end, Modifiers::ALT);
    let session = &mut h.state_mut().session;
    assert!(session.song.as_ref().unwrap().sheet.marks.iter().any(|m| m.locked && (m.time_ms - target).abs() < 0.1), "{}", session.message);
    session.undo();
    assert!(!session.can_undo());
}

#[test]
fn empty_space_below_song_accepts_a_drag_but_ignores_a_click() {
    let mut h = fixture();
    let state = h.state();
    let area = Area::new(state.rect);
    let last = state.view.grid.len() - 1;
    let row = state.view.grid.row(last);
    let lane = area.lane(last);
    let start = pos2(x_at(lane, row, 15300.), lane.center().y);
    let end = pos2(x_at(lane, row, 15342.), area.lane(last + 1).center().y);
    assert!(area.rows.contains(end));
    let before = state.session.player.position_ms();
    gesture(&mut h, end, end, Modifiers::NONE);
    assert_eq!(h.state().session.player.position_ms(), before);
    gesture(&mut h, start, end, Modifiers::ALT);
    let doc = h.state().session.song.as_ref().unwrap();
    assert!(doc.sheet.marks.iter().any(|m| m.locked && (m.time_ms - 15342.).abs() < 0.1));
}

#[test]
fn drag_back_across_the_tempo_join_snaps_on_the_destination_row() {
    let mut h = fixture();
    let view = &h.state().view;
    let area = Area::new(h.state().rect);
    let i = view.grid.index(8500.);
    let previous = area.lane(i - 1);
    let current = area.lane(i);
    let a = pos2(x_at(current, view.grid.row(i), 8500.), current.center().y);
    let b = pos2(x_at(previous, view.grid.row(i - 1), 8494.), previous.center().y);
    gesture(&mut h, a, b, Modifiers::NONE);
    let session = &h.state().session;
    assert!(session.song.as_ref().unwrap().sheet.marks.iter().any(|m| !m.locked && m.time_ms == 8500.), "{}", session.message);
}

#[test]
fn click_between_beats_seeks_in_the_faster_section() {
    let mut h = fixture();
    let state = h.state();
    let area = Area::new(state.rect);
    let time = 8777.5;
    let i = state.view.grid.index(time);
    let lane = area.lane(i - state.view.top);
    let point = pos2(x_at(lane, state.view.grid.row(i), time), lane.center().y);
    gesture(&mut h, point, point, Modifiers::NONE);
    assert!((h.state().session.player.position_ms() - time).abs() < 0.1);
    assert!(!h.state().session.can_undo());
}

#[test]
fn manual_scroll_survives_idle_frames_until_follow() {
    let mut h = fixture();
    for _ in 0..2 {
        h.state_mut().view.zoom_in();
        h.step();
    }
    let view = &mut h.state_mut().view;
    view.manual = true;
    view.top = 4;
    h.step();
    h.step();
    assert_eq!(h.state().view.top, 4);
    h.state_mut().view.follow();
    h.step();
    assert_eq!(h.state().view.top, 0);
}

use super::*;
use eframe::egui::{Modifiers, pos2, vec2};

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }
}

fn input(events: Vec<Event>) -> RawInput {
    RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0))), events, ..Default::default() }
}

#[test]
fn grab_takes_the_press_and_its_release_in_one_pass_and_keeps_the_pointer() {
    let mut holding = false;
    let mut raw = input(vec![Event::PointerMoved(pos2(10.0, 10.0)), button(pos2(10.0, 10.0), true), button(pos2(10.0, 10.0), false)]);
    let grab = grab(&mut raw, &mut holding, |_| false);
    assert_eq!((grab.press, grab.release), (Some(pos2(10.0, 10.0)), Some(pos2(10.0, 10.0))));
    assert!(!holding);
    assert_eq!(raw.events, vec![Event::PointerMoved(pos2(10.0, 10.0)), Event::PointerMoved(pos2(10.0, 10.0))]);
}

#[test]
fn grab_takes_a_release_that_comes_passes_later_and_leaves_other_buttons() {
    let mut holding = false;
    let mut raw = input(vec![button(pos2(5.0, 5.0), true)]);
    assert_eq!(grab(&mut raw, &mut holding, |_| false).press, Some(pos2(5.0, 5.0)));
    assert!(holding);
    let secondary = Event::PointerButton { pos: pos2(6.0, 6.0), button: PointerButton::Secondary, pressed: true, modifiers: Modifiers::NONE };
    let mut raw = input(vec![Event::PointerMoved(pos2(40.0, 40.0)), secondary.clone()]);
    let g = grab(&mut raw, &mut holding, |_| false);
    assert_eq!((g.press, g.release, g.moved), (None, None, Some(pos2(40.0, 40.0))));
    assert_eq!(raw.events, vec![Event::PointerMoved(pos2(40.0, 40.0)), secondary]);
    let mut raw = input(vec![button(pos2(40.0, 40.0), false)]);
    assert_eq!(grab(&mut raw, &mut holding, |_| false).release, Some(pos2(40.0, 40.0)));
    assert!(raw.events.is_empty() && !holding);
}

#[test]
fn grab_leaves_presses_on_the_helper_and_takes_esc() {
    let mut holding = false;
    let esc = Event::Key { key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
    let mut raw = input(vec![button(pos2(1500.0, 800.0), true), button(pos2(1500.0, 800.0), false), esc]);
    let g = grab(&mut raw, &mut holding, |p| p.x > 1400.0);
    assert_eq!((g.press, g.release, g.escape), (None, None, true));
    assert_eq!(raw.events, vec![button(pos2(1500.0, 800.0), true), button(pos2(1500.0, 800.0), false)]);
}

#[test]
fn the_box_tool_swallows_its_drag_and_clamps_the_box_to_the_window() {
    let mut tool = BoxTool::default();
    tool.arm();
    let mut holding = false;
    let mut raw = input(vec![Event::PointerMoved(pos2(1500.0, 700.0)), button(pos2(1500.0, 700.0), true)]);
    tool.input(&mut raw, &mut holding, |_| false);
    assert!(matches!(tool, BoxTool::Dragging { .. }));
    let mut raw = input(vec![Event::PointerMoved(pos2(1700.0, 950.0))]);
    tool.input(&mut raw, &mut holding, |_| false);
    assert_eq!(tool.rect(), Some(Rect::from_min_max(pos2(1500.0, 700.0), pos2(1700.0, 950.0))));
    let mut raw = input(vec![button(pos2(1700.0, 950.0), false)]);
    tool.input(&mut raw, &mut holding, |_| false);
    assert!(raw.events.iter().all(|e| !matches!(e, Event::PointerButton { .. })), "{:?}", raw.events);
    assert_eq!(tool, BoxTool::Done(Rect::from_min_max(pos2(1500.0, 700.0), pos2(1600.0, 900.0))));
    assert!(!tool.wants_pointer());
}

#[test]
fn a_click_keeps_the_box_tool_armed_and_esc_cancels_it() {
    let mut tool = BoxTool::default();
    tool.arm();
    let mut holding = false;
    let mut raw = input(vec![button(pos2(50.0, 50.0), true), button(pos2(51.0, 52.0), false)]);
    tool.input(&mut raw, &mut holding, |_| false);
    assert_eq!(tool, BoxTool::Armed, "a 1x2 box is a click");
    let mut raw = input(vec![button(pos2(50.0, 50.0), true)]);
    tool.input(&mut raw, &mut holding, |_| false);
    let esc = Event::Key { key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
    let mut raw = input(vec![esc]);
    tool.input(&mut raw, &mut holding, |_| false);
    assert_eq!(tool, BoxTool::Off);
    assert!(holding, "the release of the cancelled drag is still taken later");
}

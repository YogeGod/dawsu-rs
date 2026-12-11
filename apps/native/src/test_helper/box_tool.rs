//! The shared drag-a-box tool (plan 3.4, S3), used by "Record a bug" (S4) and UI ideas (S6), and
//! the pointer grab it shares with "Point at it". Both run in `HelperPlugin::input_hook`: they
//! take the owner's primary press and its release out of the `RawInput` before egui sees them,
//! so no app widget and no raw `primary_pressed()`/`primary_released()` reader acts on them.
//! Esc cancels. Presses over the helper's own areas are left alone, so its buttons keep working.

use eframe::egui::{Event, Key, PointerButton, Pos2, RawInput, Rect};

/// A box smaller than this (points, each side) is a click, not a box: the tool stays armed.
pub(crate) const MIN_SIDE: f32 = 4.0;

/// What the grab took out of one pass of input.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub(crate) struct Grab {
    pub(crate) press: Option<Pos2>,
    pub(crate) release: Option<Pos2>,
    /// The last pointer position seen this pass.
    pub(crate) moved: Option<Pos2>,
    pub(crate) escape: bool,
}

/// Takes one primary press (unless `free(pos)`: the press lands on the helper) and the release
/// that ends it out of `input`. `holding`: a press was taken and its release has not come yet;
/// it lives across passes, because a real mouse releases in a later pass. A taken press leaves a
/// `PointerMoved` at its place, so egui's hit test sees the pointer at the click. Esc is taken too.
pub(crate) fn grab(input: &mut RawInput, holding: &mut bool, free: impl Fn(Pos2) -> bool) -> Grab {
    let mut grab = Grab::default();
    for event in std::mem::take(&mut input.events) {
        match event {
            Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, .. } if !*holding && grab.press.is_none() && !free(pos) => {
                input.events.push(Event::PointerMoved(pos));
                grab.press = Some(pos);
                grab.moved = Some(pos);
                *holding = true;
            }
            Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, .. } if *holding => {
                grab.release = Some(pos);
                grab.moved = Some(pos);
                *holding = false;
            }
            Event::Key { key: Key::Escape, pressed, .. } => grab.escape |= pressed,
            Event::PointerMoved(pos) => {
                grab.moved = Some(pos);
                input.events.push(event);
            }
            other => input.events.push(other),
        }
    }
    grab
}

/// The box tool's state.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub(crate) enum BoxTool {
    #[default]
    Off,
    /// Waiting for the owner's press.
    Armed,
    Dragging {
        start: Pos2,
        now: Pos2,
    },
    /// The finished box, clamped to the window.
    Done(Rect),
}

impl BoxTool {
    #[cfg_attr(not(test), expect(dead_code, reason = "armed by Record a bug (S4) and UI ideas (S6)"))]
    pub(crate) fn arm(&mut self) {
        *self = BoxTool::Armed;
    }

    /// True while the tool takes the owner's pointer.
    pub(crate) fn wants_pointer(&self) -> bool {
        matches!(self, BoxTool::Armed | BoxTool::Dragging { .. })
    }

    /// One pass of input while the tool [`wants_pointer`](Self::wants_pointer) (or a taken press
    /// still waits for its release). `screen`: the window; the box is clamped to it.
    pub(crate) fn input(&mut self, input: &mut RawInput, holding: &mut bool, free: impl Fn(Pos2) -> bool) {
        let screen = input.screen_rect.unwrap_or(Rect::EVERYTHING);
        let grab = grab(input, holding, free);
        if grab.escape {
            *self = BoxTool::Off;
            return;
        }
        if let Some(pos) = grab.press
            && *self == BoxTool::Armed
        {
            *self = BoxTool::Dragging { start: pos, now: pos };
        }
        if let BoxTool::Dragging { start, now } = self {
            if let Some(pos) = grab.moved {
                *now = pos;
            }
            if let Some(end) = grab.release {
                let rect = Rect::from_two_pos(*start, end).intersect(screen);
                *self = if rect.width() >= MIN_SIDE && rect.height() >= MIN_SIDE { BoxTool::Done(rect) } else { BoxTool::Armed };
            }
        }
    }

    /// The box being dragged or the finished one.
    pub(crate) fn rect(&self) -> Option<Rect> {
        match *self {
            BoxTool::Dragging { start, now } => Some(Rect::from_two_pos(start, now)),
            BoxTool::Done(rect) => Some(rect),
            BoxTool::Off | BoxTool::Armed => None,
        }
    }
}

#[cfg(test)]
mod tests {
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
}

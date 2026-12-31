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
#[path = "../../../../tests/apps/gui/unit/test_helper/box_tool.rs"]
mod tests;

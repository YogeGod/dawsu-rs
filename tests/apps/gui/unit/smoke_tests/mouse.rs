//! What the window tests do with the mouse, frame by frame. `super` re-exports all of it.

use eframe::egui::{Event, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton, Pos2, TouchPhase, Vec2};
use egui_kittest::Harness;

/// Puts one press (`true`) or one release of a mouse button into the next frame.
pub(crate) fn mouse_button<S>(h: &mut Harness<'_, S>, pos: Pos2, button: PointerButton, pressed: bool, modifiers: Modifiers) {
    h.input_mut().events.push(Event::PointerButton { pos, button, pressed, modifiers });
}

/// The left button goes down (`true`) or up at `pos`, and one frame sees it.
pub(crate) fn press<S>(h: &mut Harness<'_, S>, pos: Pos2, pressed: bool) {
    mouse_button(h, pos, PointerButton::Primary, pressed, Modifiers::NONE);
    h.step();
}

/// Goes to `pos` and clicks there `clicks` times.
pub(crate) fn click_at<S>(h: &mut Harness<'_, S>, pos: Pos2, clicks: usize) {
    h.input_mut().events.push(Event::PointerMoved(pos));
    h.step();
    for _ in 0..clicks {
        for pressed in [true, false] {
            mouse_button(h, pos, PointerButton::Primary, pressed, Modifiers::NONE);
        }
        h.step();
    }
    h.run_steps(2);
}

/// Clicks at `pos` in the same frame that brings the mouse there.
pub(crate) fn click_now<S>(h: &mut Harness<'_, S>, pos: Pos2, modifiers: Modifiers) {
    h.input_mut().events.push(Event::PointerMoved(pos));
    for pressed in [true, false] {
        mouse_button(h, pos, PointerButton::Primary, pressed, modifiers);
    }
    h.run_steps(2);
}

/// Goes to `pos` and clicks there with the right button.
pub(crate) fn right_click<S>(h: &mut Harness<'_, S>, pos: Pos2) {
    h.input_mut().events.push(Event::PointerMoved(pos));
    h.step();
    for pressed in [true, false] {
        mouse_button(h, pos, PointerButton::Secondary, pressed, Modifiers::NONE);
        h.step();
    }
    h.run_steps(2);
}

/// Goes to `from`, holds `button` down, moves to `to` in four moves and lets go.
pub(crate) fn drag<S>(h: &mut Harness<'_, S>, button: PointerButton, from: Pos2, to: Pos2) {
    h.input_mut().events.push(Event::PointerMoved(from));
    h.step();
    mouse_button(h, from, button, true, Modifiers::NONE);
    h.step();
    for part in [0.25, 0.5, 0.75, 1.0] {
        h.input_mut().events.push(Event::PointerMoved(from + (to - from) * part));
        h.step();
    }
    mouse_button(h, to, button, false, Modifiers::NONE);
    h.run_steps(2);
}

/// Holds the left button down in the frame that brings the mouse to `from`, moves over `via` to `to` and lets go.
pub(crate) fn drag_via<S>(h: &mut Harness<'_, S>, from: Pos2, via: Pos2, to: Pos2) {
    h.input_mut().events.push(Event::PointerMoved(from));
    press(h, from, true);
    for pos in [via, to] {
        h.input_mut().events.push(Event::PointerMoved(pos));
        h.step();
    }
    press(h, to, false);
    h.run_steps(2);
}

/// Goes to `pos` and turns the wheel there once.
pub(crate) fn wheel<S>(h: &mut Harness<'_, S>, pos: Pos2, unit: MouseWheelUnit, delta: Vec2, modifiers: Modifiers) {
    h.input_mut().events.push(Event::PointerMoved(pos));
    h.step();
    h.input_mut().events.push(Event::MouseWheel { unit, delta, phase: TouchPhase::Move, source: MouseWheelSource::Unknown, modifiers });
    h.run_steps(2);
}

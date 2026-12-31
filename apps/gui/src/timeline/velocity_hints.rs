//! The Velocity lane's key hints under the Velocity | Mixer control (Keysounds): three lines when
//! the bottom panel has room, the first line alone when it is short, none when there is no room,
//! so a hint never draws cut in half. The full text is always the Velocity tab's tooltip.

use eframe::egui::{Align2, Color32, FontId, Painter, Pos2, Rect};

/// The hint lines, top to bottom.
pub(crate) const LINES: [&str; 3] = ["Shift+drag: ramp", "+Alt ease in · +Ctrl ease out", "wheel while dragging bends"];
/// The Velocity tab's tooltip: every hint, however many lines fit.
pub(crate) const TOOLTIP: &str = "Velocity lane: Shift+drag ramps; +Alt eases in, +Ctrl eases out; the wheel while dragging bends the ramp.";

/// Centre of the first line below the control, and the step between lines.
const FIRST_Y: f32 = 18.0;
const STEP_Y: f32 = 15.0;
/// Half the height of a 10.5 px line, rounded up, so a line counts only when it fits whole.
const HALF_LINE: f32 = 7.0;

/// How many lines fit between the control's bottom (`below`) and the panel's bottom: 3, 1 or 0.
pub(crate) fn lines_that_fit(below: f32, panel_bottom: f32) -> usize {
    let fits = |n: usize| below + FIRST_Y + (n - 1) as f32 * STEP_Y + HALF_LINE <= panel_bottom;
    if fits(LINES.len()) {
        LINES.len()
    } else if fits(1) {
        1
    } else {
        0
    }
}

/// Paints the lines that fit under `seg` (the Velocity | Mixer control) inside the panel.
pub(crate) fn paint(painter: &Painter, seg: Rect, panel_bottom: f32, colour: Color32) {
    for (n, line) in LINES.iter().take(lines_that_fit(seg.bottom(), panel_bottom)).enumerate() {
        painter.text(Pos2::new(seg.left() + 2.0, seg.bottom() + FIRST_Y + n as f32 * STEP_Y), Align2::LEFT_CENTER, *line, FontId::proportional(10.5), colour);
    }
}

#[cfg(test)]
#[path = "../../../../tests/apps/gui/unit/timeline/velocity_hints.rs"]
mod tests;

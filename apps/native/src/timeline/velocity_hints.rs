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
mod tests {
    use super::*;

    #[test]
    fn three_lines_then_one_then_none_as_the_panel_shrinks() {
        let below = 100.0;
        // The full panel (160 px, the control's bottom 42 px down) has room for all three.
        assert_eq!(lines_that_fit(below, below + 118.0), 3);
        // The third line's bottom edge is the limit for three.
        assert_eq!(lines_that_fit(below, below + 55.0), 3);
        assert_eq!(lines_that_fit(below, below + 54.9), 1);
        // Never two: the first line alone until it no longer fits whole.
        assert_eq!(lines_that_fit(below, below + 40.0), 1);
        assert_eq!(lines_that_fit(below, below + 25.0), 1);
        assert_eq!(lines_that_fit(below, below + 24.9), 0);
        // The control itself sticks out of a squeezed panel.
        assert_eq!(lines_that_fit(below, below - 10.0), 0);
    }

    /// Kittest: in Keysounds, on a cramped window, the Velocity tab's tooltip holds every hint.
    #[test]
    fn kittest_velocity_tab_tooltip_holds_every_hint() {
        use crate::smoke_tests::{CRAMPED_SIZE, build_harness_with_size, copy_synthetic_multi_diff, open_copied_map};
        use egui_kittest::kittest::Queryable;
        let scratch = dawsu_test_support::Scratch::new("velocity-hints-tooltip");
        let (source, _) = copy_synthetic_multi_diff(&scratch);
        let mut harness = build_harness_with_size(&scratch, CRAMPED_SIZE);
        open_copied_map(&mut harness, source);
        harness.get_by_role_and_label(eframe::egui::accesskit::Role::Button, "Keysounds").click();
        harness.run_steps(3);
        assert!(harness.state().keys_mode);
        assert!(harness.query_by_label(TOOLTIP).is_none(), "no tooltip before hovering");
        let at = harness.get_by_role_and_label(eframe::egui::accesskit::Role::Tab, "Velocity").rect().center();
        harness.input_mut().events.push(eframe::egui::Event::PointerMoved(at));
        harness.run_steps(40);
        assert!(harness.query_by_label(TOOLTIP).is_some(), "the Velocity tab's tooltip says every hint");
    }

    /// The painter draws exactly the lines that fit: three, then one, then none, never a cut line.
    #[test]
    fn paint_draws_three_then_one_then_no_line() {
        let ctx = eframe::egui::Context::default();
        let seg = Rect::from_min_size(Pos2::new(0.0, 100.0), eframe::egui::vec2(120.0, 30.0));
        for (room, expected) in [(118.0, &LINES[..]), (40.0, &LINES[..1]), (10.0, &[][..])] {
            let mut out = ctx.run_ui(eframe::egui::RawInput::default(), |ui| paint(ui.painter(), seg, seg.bottom() + room, Color32::WHITE));
            out.textures_delta.clear();
            let drawn: Vec<String> = out
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    eframe::egui::Shape::Text(t) => Some(t.galley.text().to_string()),
                    _ => None,
                })
                .collect();
            assert_eq!(drawn, expected.iter().map(|l| l.to_string()).collect::<Vec<_>>(), "room {room}");
        }
    }

    #[test]
    fn the_tooltip_says_every_hint() {
        for word in ["Shift+drag", "+Alt", "+Ctrl", "wheel"] {
            assert!(TOOLTIP.contains(word), "{word}");
        }
    }
}

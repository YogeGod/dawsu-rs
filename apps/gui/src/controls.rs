//! Shared controls and the desktop toolbar icon toggle.

use crate::theme::{self, palette};
pub(crate) use dawsu_ui::controls::*;
use eframe::egui::{self, Color32, Response, Ui};

/// A button of the toolbar with only an icon, lit like every other one while it is on.
pub fn icon_toggle(ui: &mut Ui, icon: &str, size: egui::Vec2, icon_size: f32, on: bool) -> Response {
    let p = palette();
    let (fill, edge, lit) = crate::ribbon::active_face(&p);
    let response = crate::chrome::icon_button(ui, icon, size, icon_size, Color32::TRANSPARENT, fill, on, if on { lit } else { p.secondary });
    if on && ui.is_enabled() {
        crate::chrome::squircle_stroke(ui.painter(), response.rect.shrink(2.), theme::CONTROL, edge);
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Rect, vec2};
    use egui_kittest::{Harness, kittest::Queryable};

    fn harness<'a>(add: impl FnMut(&mut Ui) + 'a) -> Harness<'a> {
        let mut harness = Harness::builder().with_size(vec2(420., 260.)).with_context_setup(theme::apply).build_ui(add);
        harness.run_steps(3);
        harness
    }

    fn shapes(harness: &Harness<'_>) -> Vec<egui::Shape> {
        fn flat(shape: &egui::Shape, out: &mut Vec<egui::Shape>) {
            match shape {
                egui::Shape::Vec(all) => all.iter().for_each(|s| flat(s, out)),
                other => out.push(other.clone()),
            }
        }
        let mut out = Vec::new();
        harness.output().shapes.iter().for_each(|c| flat(&c.shape, &mut out));
        out
    }

    /// The fills and the lines painted with their middle inside `area`.
    fn faces(harness: &Harness<'_>, area: Rect) -> (Vec<Color32>, Vec<Color32>) {
        let (mut fills, mut lines) = (Vec::new(), Vec::new());
        let mut add = |bounds: Rect, fill: Color32, line: Color32, width: f32| {
            if area.expand(1.).contains_rect(bounds) && bounds.width() > 12. {
                fills.extend((fill.a() > 0).then_some(fill));
                lines.extend((width > 0. && line.a() > 0).then_some(line));
            }
        };
        for shape in shapes(harness) {
            match &shape {
                // The panel behind a control that is alone in it.
                egui::Shape::Rect(r) if r.fill == palette().panel => {}
                egui::Shape::Rect(r) => add(r.rect, r.fill, r.stroke.color, r.stroke.width),
                egui::Shape::Path(p) => {
                    let line = if let egui::epaint::ColorMode::Solid(color) = p.stroke.color { color } else { Color32::TRANSPARENT };
                    add(Rect::from_points(&p.points), p.fill, line, p.stroke.width);
                }
                _ => {}
            }
        }
        (fills, lines)
    }

    /// The knob: its place and color. egui's own knob is there too, but invisible.
    fn knob(harness: &Harness<'_>) -> (egui::Pos2, Color32) {
        let circles = shapes(harness).into_iter().filter_map(|s| match s {
            egui::Shape::Circle(c) if c.fill.a() > 0 || c.stroke.width > 0. => Some((c.center, c.fill)),
            _ => None,
        });
        let circles: Vec<_> = circles.collect();
        assert_eq!(circles.len(), 1, "one knob: {circles:?}");
        circles[0]
    }

    /// Owner, 2026-12-23: a blue line filled up to a round knob on every slider.
    #[test]
    fn a_slider_is_filled_up_to_its_knob() {
        let p = palette();
        for layout in [egui::Layout::left_to_right(egui::Align::Center), egui::Layout::right_to_left(egui::Align::Center)] {
            for value in [5, 40, 100] {
                let mut value = value;
                let harness = harness(move |ui| {
                    ui.with_layout(layout, |ui| slider(ui, &mut value, 5..=100, |s| s.text("Volume").suffix("%")));
                });
                let area = harness.get_by_role(egui::accesskit::Role::Slider).rect();
                let (at, ink) = knob(&harness);
                assert_eq!(ink, p.accent_mark());
                assert!(area.contains(at), "the knob {at:?} sits on the slider {area:?}");
                let part = (at.x - area.left()) / area.width();
                let want = (value - 5) as f32 / 95.;
                assert!((part - want).abs() < 0.09, "{value} is at {part:.2}, not {want:.2}");
                let filled = shapes(&harness).into_iter().find_map(|s| match s {
                    egui::Shape::Rect(r) if r.fill == p.accent_mark() => Some(r.rect),
                    _ => None,
                });
                assert_eq!(filled.expect("a filled line").right(), at.x);
            }
        }
    }

    #[test]
    fn a_slider_still_follows_the_mouse_and_the_keys() {
        let value = std::cell::Cell::new(0);
        let mut harness = harness(|ui| {
            let mut v = value.get();
            slider(ui, &mut v, 0..=100, |s| s.text("Volume"));
            value.set(v);
        });
        let area = harness.get_by_role(egui::accesskit::Role::Slider).rect();
        harness.drag_at(area.center());
        harness.run_steps(2);
        harness.drop_at(area.center());
        harness.run_steps(2);
        assert_eq!(value.get(), 50);
        harness.get_by_role(egui::accesskit::Role::Slider).focus();
        harness.run_steps(2);
        harness.key_press(egui::Key::ArrowRight);
        harness.run_steps(2);
        assert!(value.get() > 50, "the arrow key moves it: {}", value.get());
    }

    /// Owner, 2026-12-23: a button you cannot click is only a thin line.
    #[test]
    fn a_button_you_cannot_click_is_only_a_line() {
        for enabled in [true, false] {
            let harness = harness(move |ui| {
                ui.vertical(|ui| {
                    crate::chrome::primary_button(ui, "Primary", enabled);
                    crate::chrome::secondary_button(ui, "Secondary", enabled);
                    crate::chrome::danger_button(ui, "Danger", true, enabled);
                    add_enabled(ui, enabled, egui::Button::new("Plain"));
                    enabled_ui(ui, enabled, |ui| list_button(ui, "List"));
                    add_enabled(ui, enabled, toggle(false, "Loop"));
                    let reason = (!enabled).then_some("No sample");
                    crate::browser_preview::button(ui, "Assign", vec2(120., 26.), crate::browser_preview::Style::Assign, reason, "");
                });
            });
            for name in ["Primary", "Secondary", "Danger", "Plain", "List ▾", "Loop", "Assign"] {
                let (fills, lines) = faces(&harness, harness.get_by_label(name).rect());
                assert_eq!(!fills.is_empty(), enabled, "{name}, enabled {enabled}: {fills:?}");
                assert!(enabled || lines.len() == 1, "{name}: one thin line, {lines:?}");
            }
        }
    }

    #[test]
    fn a_menu_row_you_cannot_click_has_no_line() {
        let mut harness = harness(|ui| {
            ui.menu_button("Menu", |ui| {
                theme::menu(ui);
                add_enabled(ui, false, egui::Button::new("Off row"));
            });
        });
        harness.get_by_label("Menu").click();
        harness.run_steps(4);
        let (fills, lines) = faces(&harness, harness.get_by_label("Off row").rect());
        assert!(fills.is_empty() && lines.is_empty(), "{fills:?} {lines:?}");
    }

    /// Owner, 2026-12-23: one frame around all choices, so the ones that are off look clickable too.
    #[test]
    fn one_frame_holds_all_choices() {
        let p = palette();
        let value = std::cell::Cell::new(1);
        let mut harness = harness(|ui| {
            let mut v = value.get();
            pick_value(ui, Pick::ROW, &mut v, &[(1, "Merge", ""), (2, "Append", ""), (3, "Replace", "")]);
            value.set(v);
        });
        let all = ["Merge", "Append", "Replace"].map(|name| harness.get_by_label(name).rect());
        let frame = shapes(&harness).into_iter().find_map(|s| match s {
            egui::Shape::Rect(r) if r.fill == p.canvas && r.stroke.color == p.border => Some(r.rect),
            _ => None,
        });
        let frame = frame.expect("a frame");
        assert!(all.iter().all(|r| frame.contains_rect(*r)), "{frame:?} holds {all:?}");
        assert_eq!(faces(&harness, all[0]).0, [p.selected]);
        assert!(faces(&harness, all[1]).0.is_empty());
        harness.get_by_label("Append").click();
        harness.run_steps(2);
        assert_eq!(value.get(), 2);
        // The keyboard shows where it is, and Space picks.
        harness.get_by_label("Replace").focus();
        harness.run_steps(2);
        assert_eq!(faces(&harness, all[2]).1, [p.focus_text()]);
        harness.key_press(egui::Key::Space);
        harness.run_steps(2);
        assert_eq!(value.get(), 3);
    }

    /// Beside a text in a row that wraps, such as the tilt of the spectrum.
    #[test]
    fn choices_that_do_not_fit_go_to_the_next_line() {
        for (room, wraps) in [(300., false), (170., true), (90., true)] {
            let harness = harness(move |ui| {
                ui.set_max_width(room);
                ui.horizontal_wrapped(|ui| {
                    ui.label("A4 440.0 Hz");
                    pick_value(ui, Pick::SMALL, &mut 0, &[(0, "Flat", ""), (3, "+3", ""), (4, "+4.5", "")]);
                });
                ui.horizontal_wrapped(|ui| pick_value(ui, Pick::SMALL, &mut 0, &[(0, "Alone", "")]));
            });
            let rect = |name: &str| harness.get_by_label(name).rect();
            assert_eq!(rect("Flat").top() > rect("A4 440.0 Hz").bottom(), wraps, "{room}");
            assert_eq!(rect("Flat").top(), rect("+4.5").top(), "the choices stay together");
            assert!(rect("Alone").top() - rect("Flat").bottom() < 16., "no empty line before it");
        }
    }

    #[test]
    fn choices_of_one_width_fill_it() {
        let harness = harness(|ui| {
            Pick::SMALL.width(300.).show(ui, &[Choice::new(1, "Soft", true), Choice::new(2, "Normal", false), Choice::new(3, "Drum", false)]);
        });
        let all = ["Soft", "Normal", "Drum"].map(|name| harness.get_by_label(name).rect());
        assert!((all[2].right() - all[0].left() - 292.).abs() < 0.5, "{all:?}");
        assert!(all.iter().all(|r| (r.width() - all[0].width()).abs() < 0.1), "{all:?}");
    }

    #[test]
    fn a_button_that_is_on_or_off_always_has_a_border() {
        for on in [false, true] {
            let harness = harness(move |ui| {
                ui.add(toggle(on, "Loop"));
            });
            let (fills, lines) = faces(&harness, harness.get_by_label("Loop").rect());
            assert_eq!((fills.len(), lines.len()), (1, 1), "on {on}: {fills:?} {lines:?}");
            assert_eq!(lines[0] == crate::ribbon::active_face(&palette()).2, on, "lit only while on");
        }
    }
}

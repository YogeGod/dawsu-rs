//! The velocity bar of Rebuild from Instrument: one MIDI note from 1 to 127, cut into sounds. Drag
//! an edge to say where a sound starts, drag its marker to pick the velocity its hits play at, and
//! click anywhere to hear that velocity.

use dawsu_application::drum_view::VelocityZones;
use eframe::egui::{self, Align2, Color32, CornerRadius, CursorIcon, FontId, Key, Pos2, Rect, Response, Sense, Stroke, Vec2};

const PARTS: f32 = 42.0;
const MARKERS: f32 = 18.0;
/// How far from an edge or a marker the pointer still grabs it.
const GRAB: f32 = 5.0;

/// The bar's height, for the rows around it.
pub const HEIGHT: f32 = PARTS + MARKERS;

/// The x of the left end of `velocity` on a bar from `left`, `width` wide.
fn x_of(left: f32, width: f32, velocity: u8) -> f32 {
    left + (f32::from(velocity) - 1.0) / 127.0 * width
}

fn velocity_at(left: f32, width: f32, x: f32) -> u8 {
    (((x - left) / width.max(1.0) * 127.0).floor() + 1.0).clamp(1.0, 127.0) as u8
}

/// What the arrow keys do to a focused edge or marker.
fn key_step(ui: &egui::Ui, handle: &Response) -> i16 {
    if !handle.has_focus() {
        return 0;
    }
    let filter = egui::EventFilter { horizontal_arrows: true, ..Default::default() };
    ui.memory_mut(|m| m.set_focus_lock_filter(handle.id, filter));
    ui.input(|i| i.num_presses(Key::ArrowRight) as i16 - i.num_presses(Key::ArrowLeft) as i16)
}

/// A handle that is dragged sideways: `(where the pointer is, or the value the keys gave)`.
fn dragged(ui: &egui::Ui, handle: &Response, bar: Rect, now: u8) -> Option<u8> {
    let step = key_step(ui, handle);
    if step != 0 {
        return Some((i16::from(now) + step).clamp(1, 127) as u8);
    }
    let pointer = handle.interact_pointer_pos().filter(|_| handle.dragged())?;
    Some(velocity_at(bar.left(), bar.width(), pointer.x))
}

fn stop_text(color: Color32) -> Color32 {
    // Dark parts take light text, light parts take dark text.
    let [r, g, b, _] = color.to_array();
    let light = 0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b);
    if light > 140.0 { Color32::from_gray(20) } else { Color32::from_gray(240) }
}

/// Draws the bar for `zones` with one color for each part, and lets the mapper change it. `play`
/// sounds the note at a velocity; `None` while the instrument is off.
pub fn show(ui: &mut egui::Ui, zones: &mut VelocityZones, colors: &[Color32], play: Option<&dyn Fn(u8)>) {
    let p = crate::theme::palette();
    let (all, _) = ui.allocate_exact_size(Vec2::new(ui.available_width().max(120.0), HEIGHT), Sense::hover());
    let bar = Rect::from_min_size(all.min, Vec2::new(all.width(), PARTS));
    let painter = ui.painter_at(all.expand(1.0));
    let base = ui.scope_id().with("velocity-bar");
    painter.rect_filled(all, CornerRadius::same(crate::theme::RADIUS_MARK), p.panel);
    let x = |velocity: u8| x_of(bar.left(), bar.width(), velocity);
    let middle = |velocity: u8| x(velocity) + bar.width() / 254.0;
    let off = "Turn the drum instrument on to hear this";
    let mut remove = None;

    for index in 0..zones.zones().len() {
        let zone = zones.zones()[index].clone();
        let part = Rect::from_min_max(Pos2::new(x(zone.low), bar.top()), Pos2::new(x(zone.high) + bar.width() / 127.0, bar.bottom()));
        let color = colors.get(index).copied().unwrap_or(p.control);
        let mut hit = ui.interact(part, base.with(("part", index)), Sense::click());
        let label = format!("Play {}, velocity {} to {}", zone.name, zone.low, zone.high);
        hit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, play.is_some(), &label));
        painter.rect_filled(part, 0.0, if hit.hovered() { color.gamma_multiply(1.15) } else { color });
        let under = hit.hover_pos().map(|pos| velocity_at(bar.left(), bar.width(), pos.x).clamp(zone.low, zone.high));
        if hit.clicked()
            && let Some(play) = play
        {
            play(under.unwrap_or(zone.velocity));
        }
        let text = painter.with_clip_rect(part.shrink2(Vec2::new(4.0, 0.0)));
        let ink = stop_text(color);
        text.text(part.left_top() + Vec2::new(6.0, 5.0), Align2::LEFT_TOP, &zone.name, FontId::proportional(12.0), ink);
        let range = format!("{}–{}", zone.low, zone.high);
        text.text(part.left_top() + Vec2::new(6.0, 23.0), Align2::LEFT_TOP, range, FontId::proportional(10.5), ink.gamma_multiply(0.8));
        hit.context_menu(|ui| {
            crate::theme::menu(ui);
            let mut name = zone.name.clone();
            let edit = ui.add(egui::TextEdit::singleline(&mut name).desired_width(150.0).char_limit(100));
            edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, format!("Name of {}", zone.name)));
            if edit.changed() {
                zones.rename(index, &name);
            }
            if edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                ui.close();
            }
            let why = if zone.has_hits { "This sound has hits in the map" } else { "A drum needs at least one sound" };
            if crate::controls::add_enabled(ui, zones.can_remove(index), egui::Button::new("Remove this sound")).on_disabled_hover_text(why).clicked() {
                remove = Some(index);
                ui.close();
            }
        });
        let tip = match (play, under) {
            (None, _) => format!("{}\n{off}\nRight-click to rename or remove", zone.name),
            (_, Some(velocity)) => format!("{}\nClick to hear velocity {velocity}\nRight-click to rename or remove", zone.name),
            _ => zone.name.clone(),
        };
        hit = hit.on_hover_text_at_pointer(tip);
        let _ = hit;
    }

    // The edges and markers lie over the parts.
    for index in 0..zones.zones().len().saturating_sub(1) {
        let (under, over) = (&zones.zones()[index], &zones.zones()[index + 1]);
        let (at, high) = (x(over.low), under.high);
        let label = format!("Edge between {} and {}", under.name, over.name);
        let area = Rect::from_min_max(Pos2::new(at - GRAB, bar.top()), Pos2::new(at + GRAB, bar.bottom()));
        let edge = ui.interact(area, base.with(("edge", index)), Sense::click_and_drag()).on_hover_cursor(CursorIcon::ResizeHorizontal);
        edge.widget_info(|| egui::WidgetInfo::slider(true, f64::from(high), &label));
        let color = if edge.has_focus() || edge.hovered() || edge.dragged() { p.text } else { p.accent };
        painter.vline(at, bar.y_range(), Stroke::new(if edge.has_focus() { 4.0 } else { 3.0 }, color));
        if let Some(to) = dragged(ui, &edge, bar, high) {
            zones.move_edge(index, to);
        }
    }
    for index in 0..zones.zones().len() {
        let zone = zones.zones()[index].clone();
        let at = middle(zone.velocity);
        let grab = ui.interact(
            Rect::from_min_max(Pos2::new(at - GRAB, bar.top()), Pos2::new(at + GRAB, bar.top() + 14.0)),
            base.with(("marker", index)),
            Sense::click_and_drag(),
        );
        let grab = grab.on_hover_cursor(CursorIcon::ResizeHorizontal).on_hover_text("Drag to set the velocity of this sound's hits");
        grab.widget_info(|| egui::WidgetInfo::slider(true, f64::from(zone.velocity), format!("Velocity of {}", zone.name)));
        let color = if grab.has_focus() || grab.hovered() || grab.dragged() { p.accent } else { stop_text(colors.get(index).copied().unwrap_or(p.control)) };
        painter.vline(at, bar.y_range(), Stroke::new(1.5, color));
        let tip = [Pos2::new(at - 5.0, bar.top()), Pos2::new(at + 5.0, bar.top()), Pos2::new(at, bar.top() + 7.0)];
        painter.add(egui::Shape::convex_polygon(tip.to_vec(), color, Stroke::NONE));
        if let Some(to) = dragged(ui, &grab, bar, zone.velocity) {
            zones.set_velocity(index, to);
        }
        // Dragging a marker ends with its sound, so the ear decides.
        if grab.drag_stopped()
            && let Some(play) = play
        {
            play(zones.zones()[index].velocity);
        }
        let size = Vec2::new(38.0, MARKERS);
        let left = (at - size.x / 2.0).clamp(all.left(), (all.right() - size.x).max(all.left()));
        let button = Rect::from_min_size(Pos2::new(left, bar.bottom()), size);
        let hear = ui.interact(button, base.with(("hear", index)), Sense::click());
        hear.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, play.is_some(), format!("Play {} at velocity {}", zone.name, zone.velocity)));
        let ink = if play.is_none() {
            p.disabled
        } else if hear.hovered() {
            p.text
        } else {
            p.accent
        };
        painter.text(button.center(), Align2::CENTER_CENTER, format!("▶ {}", zone.velocity), FontId::proportional(11.0), ink);
        if hear.clicked()
            && let Some(play) = play
        {
            play(zone.velocity);
        }
        if play.is_none() {
            hear.on_hover_text(off);
        }
    }
    painter.rect_stroke(all, CornerRadius::same(crate::theme::RADIUS_MARK), Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
    if let Some(index) = remove {
        zones.remove(index);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    #[derive(Default)]
    struct Bar {
        zones: Option<VelocityZones>,
        heard: std::cell::RefCell<Vec<u8>>,
        off: bool,
    }

    fn harness(zones: VelocityZones, off: bool) -> Harness<'static, Bar> {
        let draw = |ui: &mut egui::Ui, bar: &mut Bar| {
            let play = |velocity| bar.heard.borrow_mut().push(velocity);
            let play = (!bar.off).then_some(&play as &dyn Fn(u8));
            show(ui, bar.zones.as_mut().unwrap(), &[Color32::DARK_RED; 8], play);
        };
        Harness::builder().with_size(Vec2::new(560.0, 120.0)).allow_missing_glyphs().build_ui_state(draw, Bar { zones: Some(zones), off, ..Default::default() })
    }

    fn split() -> VelocityZones {
        let mut zones = VelocityZones::new("Snare");
        zones.split("Ghost");
        zones
    }

    fn drag(h: &mut Harness<'static, Bar>, from: Pos2, to: Pos2) {
        let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        for event in [
            egui::Event::PointerMoved(from),
            button(from, true),
            egui::Event::PointerMoved(from.lerp(to, 0.5)),
            egui::Event::PointerMoved(to),
            button(to, false),
        ] {
            h.input_mut().events.push(event);
            h.step();
        }
    }

    #[test]
    fn a_click_plays_the_velocity_under_it_and_the_button_plays_the_sounds_own() {
        let mut h = harness(split(), false);
        h.get_by_label("Play Snare Ghost at velocity 32").click();
        h.run();
        let part = h.get_by_label("Play Snare, velocity 65 to 127").rect();
        for x in [part.left() + 12.0, part.right() - 3.0] {
            let at = Pos2::new(x, part.bottom() - 4.0);
            drag(&mut h, at, at);
        }
        let heard = h.state().heard.borrow().clone();
        assert!(matches!(heard[..], [32, 66..=72, 125..=127]), "{heard:?}");
        assert!(!h.state().zones.as_ref().unwrap().zones().iter().any(|z| z.velocity == heard[1]), "listening changes nothing");
    }

    #[test]
    fn an_edge_and_a_marker_follow_the_pointer() {
        let mut h = harness(split(), false);
        let edge = h.get_by_label("Edge between Snare Ghost and Snare").rect().center();
        let part = h.get_by_label("Play Snare Ghost, velocity 1 to 64").rect();
        drag(&mut h, edge, Pos2::new(part.left() + part.width() / 2.0, edge.y));
        let high = h.state().zones.as_ref().unwrap().zones()[0].high;
        assert!((31..=33).contains(&high), "the edge is at {high}");
        let marker = h.get_by_label("Velocity of Snare").rect().center();
        drag(&mut h, marker, Pos2::new(5000.0, marker.y));
        assert_eq!(h.state().zones.as_ref().unwrap().zones()[1].velocity, 127);
        assert_eq!(h.state().heard.borrow().last(), Some(&127), "letting go plays the new velocity");
    }

    #[test]
    fn with_the_instrument_off_the_bar_can_be_edited_but_not_played() {
        let mut h = harness(split(), true);
        h.get_by_label("Play Snare Ghost at velocity 32").click();
        h.run();
        h.get_by_label("Velocity of Snare").focus();
        h.run();
        h.key_press(Key::ArrowRight);
        h.run();
        assert_eq!(h.state().zones.as_ref().unwrap().zones()[1].velocity, 101);
        assert!(h.state().heard.borrow().is_empty());
    }

    #[test]
    fn every_velocity_has_a_place_on_the_bar() {
        for width in [120.0, 508.0, 1000.0] {
            for velocity in 1..=127u8 {
                let x = x_of(20.0, width, velocity) + width / 254.0;
                assert_eq!(velocity_at(20.0, width, x), velocity, "at width {width}");
            }
            assert_eq!((velocity_at(20.0, width, 0.0), velocity_at(20.0, width, 5000.0)), (1, 127));
        }
    }
}

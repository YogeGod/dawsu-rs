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
    for event in
        [egui::Event::PointerMoved(from), button(from, true), egui::Event::PointerMoved(from.lerp(to, 0.5)), egui::Event::PointerMoved(to), button(to, false)]
    {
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

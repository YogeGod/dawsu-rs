use super::*;

fn object(time: f64, sounds: bool) -> Object {
    Object { kind: "fruit".into(), time, end: time, x: 100.0, sounds, ..Default::default() }
}

#[test]
fn an_object_falls_to_the_line_and_lights_up_when_its_sound_plays() {
    let model = Model { catch: true, ..Model::new(600.0, 0.0, 32.0, Vec::new(), vec![object(1000.0, true), object(1100.0, false)]) };
    let at = |time: f64| falling(&model, time).iter().map(|f| (f.object.time, f.y.round(), (f.light * 100.0).round())).collect::<Vec<_>>();
    // 80 playfield pixels above its top edge are 125 ms more.
    assert!(at(274.0).is_empty());
    assert_eq!(at(700.0), [(1100.0, 128.0, 0.0), (1000.0, 192.0, 0.0)]);
    assert_eq!(at(1000.0), [(1100.0, 320.0, 0.0), (1000.0, 384.0, 100.0)]);
    assert_eq!(at(1100.0), [(1000.0, 384.0, 50.0)], "one without a hitsound does not light up");
    assert!(at(1200.0).is_empty());
}

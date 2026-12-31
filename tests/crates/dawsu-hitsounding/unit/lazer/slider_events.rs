use super::*;

#[test]
fn a_two_span_slider_has_a_head_ticks_a_repeat_and_a_tail() {
    let e = generate(1000.0, 300.0, 0.5, 50.0, 150.0, 2);
    let kinds: Vec<SliderEventType> = e.iter().map(|e| e.kind).collect();
    assert_eq!(kinds.first(), Some(&SliderEventType::Head));
    assert_eq!(kinds.last(), Some(&SliderEventType::Tail));
    assert_eq!(kinds.iter().filter(|k| **k == SliderEventType::Repeat).count(), 1);
    assert_eq!(kinds.iter().filter(|k| **k == SliderEventType::Tick).count(), 4);
    assert_eq!(e.last().unwrap().time, 1600.0);
}

#[test]
fn no_ticks_with_an_infinite_tick_distance() {
    let e = generate(0.0, 100.0, 1.0, f64::INFINITY, 100.0, 1);
    assert_eq!(e.len(), 2, "an infinite tick distance is clamped to the length, which leaves no tick");
}

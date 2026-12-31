use super::*;
#[test]
fn mapper_27_partial_first_lap_is_excluded_and_disabled_limiter_is_unavailable() {
    let mut m = crate::Mixer::new(48000);
    m.playing = true;
    m.cycle = Some((0., 10.));
    m.position_ms = 5.;
    let mut pass = m.observer.history.request();
    m.arm_limiter(pass.id());
    m.render(&mut [0.; 512], 2);
    assert!(pass.ranked().unwrap().is_none());
    m.render(&mut [0.; 1024], 2);
    assert!(pass.ranked().unwrap().unwrap().is_empty());
    m.limiter_enabled = false;
    let mut pass = m.observer.history.request();
    m.arm_limiter(pass.id());
    assert!(pass.ranked().is_err());
}

#[test]
fn mapper_27_quiet_interrupted_sustained_and_overflow() {
    let mut o = Observer::new(1000);
    let mut pass = o.history.request();
    o.arm(pass.id(), 0, true);
    o.observe(0., 0.999);
    o.wrap();
    assert!(pass.ranked().unwrap().unwrap().is_empty());
    let mut pass = o.history.request();
    o.arm(pass.id(), 1, true);
    o.observe(0., 0.8);
    for i in 1..10 {
        o.observe(i as f64, 1.);
    }
    o.observe(10., 0.6);
    o.wrap();
    assert_eq!(pass.ranked().unwrap().unwrap().len(), 1);
    let mut pass = o.history.request();
    o.arm(pass.id(), 2, true);
    o.invalidate();
    assert!(pass.ranked().is_err());
    let mut pass = o.history.request();
    o.arm(pass.id(), 3, true);
    for i in 0..=CAP {
        o.observe(i as f64, 0.5);
        for _ in 0..10 {
            o.observe(0., 1.);
        }
    }
    o.wrap();
    assert!(pass.ranked().is_err());
}

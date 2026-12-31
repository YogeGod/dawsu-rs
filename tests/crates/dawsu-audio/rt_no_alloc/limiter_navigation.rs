use super::{AllocCountGuard, Arc, AudioClip, RtBenchHarness};
use dawsu_audio::LimiterPass;

fn start(at: f64) -> (RtBenchHarness, LimiterPass, Arc<AudioClip>) {
    let mut h = RtBenchHarness::new(48000, 2);
    let mut samples = vec![0.; 9600];
    samples[2400..2500].fill(2.);
    let clip = Arc::new(AudioClip { samples, channels: 1, sample_rate: 48000 });
    let load = h.prepare_load(Some(clip.clone()), vec![], 1.);
    h.push_prepared_load(load);
    h.keep_pitch(false);
    h.cycle(Some((0., 100.)));
    h.seek(at);
    h.play(true);
    let pass = h.measure_loop();
    (h, pass, clip)
}

fn render(h: &mut RtBenchHarness, buffers: usize) {
    let guard = AllocCountGuard::start();
    for _ in 0..buffers {
        h.fill(&mut [0.; 512]);
    }
    assert_eq!(guard.finish(), (0, 0));
}

fn dip(pass: &mut LimiterPass) -> (f64, f32, u64, u64) {
    let [d] = pass.ranked().unwrap().unwrap() else { panic!("expected one measured dip") };
    (d.ms, d.gain, d.lap, d.generation)
}

#[test]
fn review406_completed_dip_and_trace_survive_navigation_and_monitoring() {
    let (mut h, mut pass, clip) = start(0.);
    render(&mut h, 20);
    let measured = dip(&mut pass);
    let trace = pass.gain_trace().unwrap();
    assert!((measured.0 - 50.).abs() < 0.03);
    let mut check = |h: &mut RtBenchHarness| {
        render(h, 1);
        assert_eq!(dip(&mut pass), measured);
        assert_eq!(pass.gain_trace(), Some(trace));
    };
    h.seek(measured.0);
    check(&mut h);
    h.play(false);
    check(&mut h);
    h.audition(clip.clone(), 1.);
    check(&mut h);
    h.stop_auditions();
    check(&mut h);
    h.listen(Some(clip.clone()));
    check(&mut h);
    h.listen(None);
    check(&mut h);
    h.play(true);
    check(&mut h);
}

#[test]
fn review406_navigation_interrupts_active_and_waiting_passes() {
    for at in [0., 10.] {
        for command in 0..5 {
            let (mut h, mut pass, clip) = start(at);
            render(&mut h, 12);
            assert!(pass.ranked().unwrap().is_none());
            match command {
                0 => h.seek(0.),
                1 => h.play(false),
                2 => h.audition(clip.clone(), 1.),
                3 => h.stop_auditions(),
                _ => h.listen(Some(clip.clone())),
            }
            render(&mut h, 40);
            assert!(pass.ranked().is_err(), "start {at}, command {command}");
            assert!(pass.gain_trace().is_none());
        }
    }
}

#[test]
fn review406_changed_cycle_or_schedule_discards_completed_measurement() {
    for reload in [false, true] {
        let (mut h, mut pass, _clip) = start(0.);
        render(&mut h, 20);
        assert!(pass.gain_trace().is_some());
        if reload {
            let load = h.prepare_load(None, vec![], 1.);
            h.push_prepared_load(load);
        } else {
            h.cycle(Some((0., 80.)));
        }
        render(&mut h, 1);
        assert!(pass.ranked().is_err());
        assert!(pass.gain_trace().is_none());
    }
}

#[test]
fn review406_gain_change_after_navigation_discards_cached_dips_and_trace() {
    let (mut h, mut pass, _clip) = start(0.);
    render(&mut h, 20);
    let measured = dip(&mut pass);
    h.seek(measured.0);
    h.gains(0.25, 0.5);
    render(&mut h, 1);
    assert!(pass.ranked().is_err());
    assert!(pass.gain_trace().is_none());
}

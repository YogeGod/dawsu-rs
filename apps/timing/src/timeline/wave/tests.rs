use super::*;
use dawsu_timing_session::{AttackBand, Session};

#[test]
fn mid_strength_attacks_stand_out_without_extending_the_release() {
    let hit = [Attack { time_ms: 0., strength: 1. }];
    for (step, end) in [(0.5, 24), (1., 12), (8., 3)] {
        let mut out = [Column { max: 1., ..Default::default() }; 26];
        out[1] = Column::default();
        tint(&mut out, &hit, &[AttackColor { band: AttackBand::Low, intensity: 0.4 }], 0., step, false);
        assert!((out[0].tint.unwrap().1 - 0.784).abs() < 1e-5);
        assert_eq!(out[1], Column::default());
        assert!(out[end - 1].tint.is_some());
        assert!(out[end..].iter().all(|p| p.tint.is_none()));
        if step == 1. {
            assert!((out[6].tint.unwrap().1 - 0.784 * (1. - 6. / 11.8)).abs() < 1e-5);
        }
    }
}

#[test]
fn highlights_keep_weak_hits_subtle_and_distinguish_intermediate_peaks() {
    for overview in [false, true] {
        let [weak, mid, loud] = [0.03, 0.4, 0.6].map(|intensity| {
            let mut out = [Column { max: 1., ..Default::default() }];
            tint(&mut out, &[Attack { time_ms: 0., strength: 1. }], &[AttackColor { band: AttackBand::Low, intensity }], 0., 1., overview);
            out[0].tint.unwrap().1
        });
        assert!(weak > 0. && weak < 0.1);
        assert!(mid > 0.75 && loud > mid + 0.1 && loud < 1.);
    }
}

#[test]
fn display_boost_does_not_change_which_attack_wins() {
    let mut out = [Column { max: 1., ..Default::default() }; 12];
    let hits = [0., 11.].map(|time_ms| Attack { time_ms, strength: 1. });
    let colors = [AttackColor { band: AttackBand::High, intensity: 1. }, AttackColor { band: AttackBand::Low, intensity: 0.4 }];
    tint(&mut out, &hits, &colors, 0., 1., false);
    assert_eq!(out[11].tint, Some((theme::BRIGHT, 0.5)));
    assert!(!out[11].onset);
}

#[test]
fn decimal_boundary_has_no_early_cap_or_repeated_cap_when_panned() {
    let hit = [Attack { time_ms: 0.3, strength: 1. }];
    let color = [AttackColor { band: AttackBand::Low, intensity: 1. }];
    for (start, expected) in [(0., Some(3)), (0.4, None)] {
        let mut out = [Column { max: 1., ..Default::default() }; 10];
        tint(&mut out, &hit, &color, start, 0.1, false);
        assert_eq!(out.iter().position(|p| p.onset), expected);
        assert!(out[3].tint.is_some());
    }
}

#[test]
fn half_frames_preserve_real_points_and_stay_inside_the_clip() {
    let mut out = [Column::default(); 8];
    pcm(&mut out, (&[0.75, -0.25, -0.75], 1, 1000), -0.5, 0.5);
    assert_eq!(out.map(|p| p.min), [0., 0.75, 0.25, -0.25, -0.5, -0.75, -0.75, 0.]);
    assert!(out.iter().all(|p| p.max == p.min && p.rms == p.min.abs()));
}

#[test]
fn partial_bins_use_ceil_and_do_not_duplicate_a_peak() {
    let mut out = [Column::default(); 3];
    pcm(&mut out, (&[0.3, 0.2, 1., 0.1, 0.2], 1, 10000), 0.05, 0.15);
    assert_eq!(out.map(|p| p.max), [0.2, 1., 0.2]);
    assert_eq!(out.map(|p| p.min), [0.2, 0.1, 0.2]);
}

#[test]
fn stereo_energy_survives_phase_cancellation_and_quiet_gain() {
    for gain in [1., 0.00001] {
        let mut out = [Column::default(); 2];
        pcm(&mut out, (&[-gain, gain, f32::NAN, f32::INFINITY, 1.], 2, 48000), 0., 1000. / 48000.);
        assert_eq!((out[0].min, out[0].max, out[0].rms), (-gain, gain, gain));
        assert_eq!(out[1], Column::default());
    }
}

#[test]
fn exact_onsets_strongest_color_silence_and_release() {
    let mut out = [Column { min: -0.1, max: 0.1, rms: 0.1, ..Default::default() }; 36];
    out[8] = Column::default();
    let hits = [5., 5.9, 8., 36.].map(|time_ms| Attack { time_ms, strength: 1. });
    let weak = AttackColor { band: AttackBand::Low, intensity: 0.1 };
    let strong = AttackColor { band: AttackBand::High, intensity: 1. };
    tint(&mut out, &hits, &[weak, strong, weak, strong], 0., 1., false);
    assert!(out[..5].iter().all(|p| p.tint.is_none()));
    assert_eq!(out[5].tint, Some((theme::BRIGHT, 1.)));
    assert_eq!(out.iter().filter(|p| p.onset).count(), 1);
    assert!(out[6].tint.unwrap().1 > out[7].tint.unwrap().1);
    assert_eq!(out[8], Column::default());
    assert!(out[28..].iter().all(|p| p.tint.is_none()));
}

#[test]
fn dense_overview_keeps_most_of_the_signal_cool() {
    let mut out = [Column { max: 1., ..Default::default() }; 100];
    let hits: Vec<_> = (0..100_000).map(|i| Attack { time_ms: i as f64, strength: 1. }).collect();
    let colors = vec![AttackColor { band: AttackBand::Mid, intensity: 0.8 }; hits.len()];
    tint(&mut out, &hits, &colors, 0., 1000., true);
    assert!((1..=25).contains(&out.iter().filter(|p| p.tint.is_some()).count()));
}

#[test]
fn zoom_and_plain_mode_leave_evidence_and_wave_shape_alone() {
    let mut session = Session::silent(std::env::temp_dir().join("dawsu-wave-pixels"));
    session.demo();
    let doc = session.song.as_ref().unwrap();
    let before = doc.analysis.clone();
    for (width, overview) in [(0, false), (100, true), (200, false), (4000, false)] {
        let mut colored = columns(doc, 450., 550., width, overview, false);
        assert_eq!(colored.len(), width);
        if width > 0 {
            assert!(colored.iter().any(|p| p.tint.is_some()));
        }
        for p in &mut colored {
            p.tint = None;
            p.onset = false;
        }
        assert_eq!(colored, columns(doc, 450., 550., width, overview, true));
    }
    assert_eq!(doc.analysis, before);
}

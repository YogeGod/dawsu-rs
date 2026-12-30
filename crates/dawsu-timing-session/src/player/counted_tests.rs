use super::*;

fn cue(time_ms: f64, level: u8) -> ClickCue {
    ClickCue { time_ms, level }
}

#[test]
fn counted_levels_skip_rests_and_invalid_cues_and_preserve_time_and_routing() {
    let cues = [cue(-1., 4), cue(0., 1), cue(25., 0), cue(50.125, 2), cue(60., 5), cue(75., 3), cue(90., 4), cue(100., 2), cue(f64::NAN, 1)];
    let sounds = render::counted_clicks(&cues, 100., 0.6, [0., 1.]);
    assert_eq!(sounds.iter().map(|s| s.at_ms).collect::<Vec<_>>(), [0., 50.125, 75., 90.]);
    for s in &sounds {
        assert_eq!(s.shape.sides, [0., 1.]);
        assert!(s.gain > 0. && s.gain <= 0.6);
        assert!(s.clip.samples.last().unwrap().abs() < 0.0001);
    }
    for pair in sounds.windows(2) {
        assert!(pair[0].gain < pair[1].gain);
        assert_ne!(pair[0].clip.samples, pair[1].clip.samples);
    }
    assert!(render::counted_clicks(&cues, 100., 0., [1.; 2]).is_empty());
}

#[test]
fn dense_strong_clicks_keep_headroom_at_full_gain() {
    for spacing in [12.5, 1.] {
        let cues: Vec<_> = (0..80).map(|i| cue(i as f64 * spacing, 4)).collect();
        let sounds = render::counted_clicks(&cues, 1000., 1., [1.; 2]);
        assert_eq!(sounds.len(), cues.len());
        let mut mix = vec![0f32; 49000];
        for s in sounds {
            let start = (s.at_ms * 48.).round() as usize;
            for (dst, sample) in mix[start..].iter_mut().zip(&s.clip.samples) {
                *dst += s.gain * sample;
            }
        }
        assert!(mix.iter().all(|sample| sample.abs() < 1.));
    }
}

#[test]
fn changing_plans_is_atomic_and_map_and_load_discard_custom_clicks() {
    let mut player = Player::silent();
    let clip = Arc::new(AudioClip { samples: vec![0.; 4800], channels: 1, sample_rate: 48000 });
    let beats = [0, 1].map(|index| Beat { time_ms: index as f64 * 50., beat_ms: 50., meter: 4, bar: 1, index });
    player.load(clip.clone(), &beats);
    let original = render::clicks(&beats, 100., player.gains().1, [1.; 2]);
    player.set_counted_beats(&beats, Some(Arc::from([cue(13., 3)])));
    let old = player.state.clone();
    assert_eq!(render::schedule(&old)[0].at_ms, 13.);
    player.set_counted_beats(&beats, Some(Arc::from([cue(32., 0)])));
    assert!(player.state.clicks_changed(&old));
    assert!(render::schedule(&player.state).is_empty());
    player.set_beats(&beats);
    for reset in [false, true] {
        if reset {
            player.set_counted_beats(&beats, Some(Arc::from([cue(32., 3)])));
            player.load(clip.clone(), &beats);
        }
        let restored = render::schedule(&player.state);
        assert_eq!(restored.len(), original.len());
        for (a, b) in restored.iter().zip(&original) {
            assert_eq!(a.at_ms, b.at_ms);
            assert_eq!(a.gain, b.gain);
            assert_eq!(a.clip.samples, b.clip.samples);
        }
    }
}

#[test]
fn counted_seek_and_loop_at_half_speed_respect_rests_and_live_mute() {
    let mut rt = dawsu_audio::RtBenchHarness::new(48000, 2);
    rt.keep_pitch(false);
    let cues = [cue(150., 4), cue(250., 0)];
    let schedule = |rt: &mut dawsu_audio::RtBenchHarness, gain| {
        let sounds = render::counted_clicks(&cues, 400., gain, [1.; 2]);
        let load = rt.prepare_load(None, sounds, 0.5);
        rt.push_prepared_load(load);
    };
    let cycle = |rt: &mut dawsu_audio::RtBenchHarness| {
        let mut out = vec![0.; 19200 * 2];
        for block in out.chunks_mut(512) {
            rt.fill(block);
            rt.drain_retired();
        }
        out
    };
    schedule(&mut rt, 1.);
    rt.cycle(Some((100., 300.)));
    rt.seek(100.);
    rt.play(true);
    for _ in 0..2 {
        let out = cycle(&mut rt);
        assert!(out[4800 * 2..4810 * 2].iter().any(|s| s.abs() > 0.1));
        assert!(out[12000 * 2..].iter().all(|s| *s == 0.));
    }
    schedule(&mut rt, 0.);
    assert!(cycle(&mut rt).iter().all(|s| *s == 0.));
}

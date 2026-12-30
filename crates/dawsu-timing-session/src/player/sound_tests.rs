use super::*;
use crate::ClickKit;
use dawsu_audio::RtBenchHarness;

fn player() -> Player {
    let mut player = Player::silent();
    player.load(Arc::new(AudioClip { samples: vec![0.4; 48000], channels: 1, sample_rate: 48000 }), &[]);
    player.set_gains(1., 1.);
    player
}

#[test]
fn sound_only_edits_reschedule_identical_plan_and_load_restores_classic() {
    let mut player = player();
    let plan: Arc<[ClickCue]> = Arc::from([ClickCue { time_ms: 10., level: 2 }]);
    player.set_click_track(&[], Some(plan.clone()), ClickSetup::default());
    let old = player.state.clone();
    let mut setup = ClickSetup::preset(ClickKit::Oak);
    setup.slots[1].volume = 50;
    player.set_click_track(&[], Some(plan.clone()), setup);
    assert!(player.state.clicks_changed(&old));
    let sounds = render::schedule(&player.state);
    assert_eq!(sounds[0].gain, 0.43 * 0.5);
    assert_ne!(sounds[0].clip.samples, render::schedule(&old)[0].clip.samples);
    setup.slots[1].volume = 0;
    player.set_click_track(&[], Some(plan), setup);
    assert!(render::schedule(&player.state).is_empty());
    let beats = [0, 1].map(|index| Beat { time_ms: f64::from(index) * 500., index, meter: 4, beat_ms: 500., bar: 1 });
    player.set_click_track(&beats, None, ClickSetup::preset(ClickKit::Bell));
    let map = render::schedule(&player.state);
    assert!(map[0].gain > map[1].gain);
    assert_ne!(map[0].clip.samples, map[1].clip.samples);
    player.load(player.state.clip.clone().unwrap(), &beats);
    let restored = render::schedule(&player.state);
    for (a, b) in restored.iter().zip(render::clicks(&beats, 1000., 1., [1.; 2])) {
        assert_eq!(a.gain, b.gain);
        assert_eq!(a.clip.samples, b.clip.samples);
    }
}

#[test]
fn long_tails_bound_dense_peaks_at_device_time_and_reuse_voices() {
    let mut player = player();
    for (spacing, speed) in [(12.5, 1.), (1., 1.), (1., 0.25)] {
        let cues: Vec<_> = (0..64).map(|i| ClickCue { time_ms: f64::from(i) * spacing, level: 4 }).collect();
        player.set_speed(speed);
        player.set_click_track(&[], Some(cues.into()), ClickSetup::preset(ClickKit::Bell));
        let sounds = render::schedule(&player.state);
        assert_eq!(sounds.len(), 64);
        assert_eq!(sounds[0].gain, 1.);
        let mut mix = vec![0f32; 48000];
        for s in &sounds {
            assert!(Arc::ptr_eq(&s.clip, &sounds[0].clip));
            let start = (s.at_ms * 48. / speed).round() as usize;
            for (dst, sample) in mix[start..].iter_mut().zip(&s.clip.samples) {
                *dst += s.gain * sample;
            }
        }
        assert!(mix.iter().all(|s| s.abs() < 1.));
        let mut rt = RtBenchHarness::new(48000, 2);
        let load = rt.prepare_load(None, sounds, speed);
        rt.push_prepared_load(load);
        rt.play(true);
        let mut out = [0.; 2048];
        rt.fill(&mut out);
        assert!(out.iter().any(|s| s.abs() > 0.01));
        assert!(out.iter().all(|s| s.is_finite() && s.abs() < 1.));
    }
}

#[test]
fn paused_audition_is_replaceable_and_never_starts_the_song() {
    let mut player = player();
    player.seek(350.);
    let setup = ClickSetup::preset(ClickKit::Tom);
    player.audition_click(setup, 1);
    let first = player.state.audition_id;
    player.audition_click(setup, 4);
    assert_ne!(first, player.state.audition_id);
    let (clip, gain) = sounds::audition(player.state.audition.unwrap());
    let mut rt = RtBenchHarness::new(48000, 2);
    rt.set_live_source(Some(Box::new(render::Song(player.state.clip.clone().unwrap(), 1.))));
    rt.audition(clip, gain);
    let mut out = [0.; 512];
    rt.fill(&mut out);
    assert!(out.iter().any(|s| s.abs() > 0.01));
    rt.stop_auditions();
    rt.fill(&mut out);
    assert!(out.iter().all(|s| *s == 0.));
    assert_eq!(rt.position_ms(), 0.);
    player.audition_click(setup, 0);
    assert!(player.state.audition.is_none());
    let stopped = player.state.audition_id;
    player.stop_click_audition();
    assert_eq!(player.state.audition_id, stopped);
    assert_eq!(player.position_ms(), 350.);
    assert!(!player.is_playing());
    player.audition_click(setup, 3);
    player.load(player.state.clip.clone().unwrap(), &[]);
    assert!(player.state.audition.is_none());
}

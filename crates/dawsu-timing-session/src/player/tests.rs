use super::*;
use dawsu_audio::RtBenchHarness;

mod listen_accents;
mod listen_monitor;
mod listen_presets;

fn beat(time_ms: f64, index: u8) -> Beat {
    Beat { time_ms, beat_ms: 250., meter: 4, bar: 1, index }
}
fn fixture() -> (Arc<AudioClip>, Vec<Beat>) {
    let mut samples = vec![0.; 192000];
    let mut beats = Vec::new();
    for i in 0..8 {
        samples[24000 * i] = 0.5;
        beats.push(beat(i as f64 * 250., (i % 4) as u8));
    }
    (Arc::new(AudioClip { samples, channels: 2, sample_rate: 48000 }), beats)
}
fn schedule(rt: &mut RtBenchHarness, beats: &[Beat], speed: f64) {
    let load = rt.prepare_load(None, render::clicks(beats, 2000., 0.65, [0., 1.]), speed);
    rt.push_prepared_load(load);
}
fn start(filter: Filter, speed: f64) -> RtBenchHarness {
    let (clip, beats) = fixture();
    let mut rt = RtBenchHarness::new(48000, 2);
    let song = render::filtered(&clip, filter, &|| false).unwrap();
    rt.set_live_source(Some(Box::new(render::Song(song, 1.))));
    rt.keep_pitch(false);
    schedule(&mut rt, &beats, speed);
    rt.play(true);
    rt
}
fn frames(rt: &mut RtBenchHarness, count: usize) -> Vec<f32> {
    let mut out = vec![0.; 2 * count];
    for chunk in out.chunks_mut(2 * 257) {
        rt.fill(chunk);
        rt.drain_retired();
    }
    out
}
#[test]
fn first_drum_survives_start_and_seek() {
    let mut rt = start(Filter::All, 1.);
    for ms in [0., 250.] {
        rt.seek(ms);
        let out = frames(&mut rt, 128);
        assert!(out[0] > 0.49, "{ms} ms: {}", out[0]);
        assert!(out[1].abs() > 0.1);
    }
}
#[test]
fn drums_and_clicks_stay_together() {
    for filter in [Filter::All, Filter::High, Filter::Bass] {
        for speed in [1., 0.75, 0.5, 0.25] {
            let mut rt = start(filter, speed);
            rt.cycle(Some((250., 750.)));
            let period = (12000. / speed) as usize;
            let out = frames(&mut rt, period * 6 - 1200);
            assert_eq!(rt.cycle_wraps(), 2);
            let above = |p: &[f32; 2]| p[0] > if filter == Filter::Bass { 0.005 } else { 0.4 };
            let attacks = out.as_chunks::<2>().0.windows(2).filter(|pair| !above(&pair[0]) && above(&pair[1])).count();
            assert_eq!(attacks, 5, "{filter:?} {speed}");
            for (i, block) in out.chunks(period * 2).enumerate() {
                let peak = |ch: usize| block.as_chunks::<2>().0.iter().enumerate().max_by(|a, b| a.1[ch].abs().total_cmp(&b.1[ch].abs())).unwrap();
                let (song, left) = peak(0);
                let (click, right) = peak(1);
                assert!(left[0] > 0.002 && right[1].abs() > 0.1);
                assert!(song.abs_diff(click) as f64 * speed <= 48. && click < 48, "{filter:?} {speed} {i} {song} {click}");
                assert!(block[2400..block.len() - 2400].as_chunks::<2>().0.iter().all(|p| p[1] == 0. && p[0].abs() < 0.001));
            }
        }
    }
}
#[test]
fn live_speed_and_grid_replace_the_old_schedule() {
    let mut rt = start(Filter::All, 1.);
    frames(&mut rt, 6000);
    schedule(&mut rt, &[beat(250., 0), beat(625., 1)], 0.5);
    let out = frames(&mut rt, 55000);
    assert!(out[24000] > 0.49 && out[24001..24009].iter().step_by(2).any(|x| x.abs() > 0.1));
    assert!(out[72000] > 0.49 && out[72001] == 0.);
    assert!(out[96001..96009].iter().step_by(2).any(|x| x.abs() > 0.1));
}
#[test]
fn silent_load_resets_transport_only() {
    let mut p = Player::silent();
    let (clip, beats) = fixture();
    p.load(clip.clone(), &beats);
    p.set_speed(0.25);
    p.set_filter(Filter::Bass);
    p.set_loop(Some((100., 500.)));
    p.set_gains(0.4, 0.);
    p.play(true);
    p.seek(125.5);
    p.poll();
    assert_eq!(p.position_ms(), 125.5);
    assert!(p.is_playing());
    p.load(clip, &[]);
    assert_eq!(p.position_ms(), 0.);
    assert!(!p.is_playing());
    assert_eq!(p.state.range, None);
    assert_eq!((p.state.speed, p.state.filter, p.state.gains), (0.25, Filter::Bass, (0.4, 0.)));
}

#[test]
fn coalesces_and_ignores_stale_positions() {
    let mailbox = Arc::new(Mutex::new(Mailbox::default()));
    let mut p = Player::silent();
    p.mailbox = Some(mailbox.clone());
    let (clip, beats) = fixture();
    p.load(clip, &beats);
    p.play(true);
    for i in 1..1000 {
        p.seek(i as f64);
    }
    p.set_beats(&beats[..2]);
    p.poll();
    assert_eq!(p.position_ms(), 999.);
    assert!(p.is_playing());
    let latest = mailbox.lock().unwrap().request.take().unwrap();
    assert_eq!(latest.position, 999.);
    assert_eq!(latest.beats.len(), 2);
    mailbox.lock().unwrap().status =
        Status { position: 1000., play_id: latest.play_id, seek_id: latest.seek_id, playing: false, error: Some("Device lost".into()) };
    p.poll();
    assert_eq!(p.position_ms(), 1000.);
    assert!(!p.is_playing());
    assert_eq!(p.error(), Some("Device lost"));
}

#[test]
fn higher_bar_tick_and_muting() {
    let (_, beats) = fixture();
    let cues = render::clicks(&beats, 2000., 0.6, [1.; 2]);
    let crossings = |i: usize| cues[i].clip.samples.windows(2).filter(|s| s[0] * s[1] < 0.).count();
    assert!(crossings(0) > crossings(1));
    assert_eq!(crossings(0), crossings(4));
    assert!(render::clicks(&beats, 2000., 0., [1.; 2]).is_empty());
    assert_eq!(render::clicks(&[beat(-1., 0), beat(0.25, 1), beat(2000., 2)], 2000., 1., [1.; 2]).len(), 1);
}

#[test]
fn symmetric_filter_edges_and_cancellation() {
    let mut clip = AudioClip { samples: vec![0.; 44100], channels: 1, sample_rate: 44100 };
    for i in [0, 22050, 44099] {
        clip.samples[i] = 0.5;
    }
    let clip = Arc::new(clip);
    for filter in [Filter::High, Filter::Bass] {
        assert!(render::filtered(&clip, filter, &|| true).is_err());
        let song = render::filtered(&clip, filter, &|| false).unwrap();
        for i in 0..200 {
            assert!((song.samples[22050 - i] - song.samples[22050 + i]).abs() < 1e-6);
            assert!((song.samples[i] - song.samples[44099 - i]).abs() < 1e-6);
        }
    }
}

#[test]
fn fractional_beat_at_another_device_rate_survives_seek_and_slowdown() {
    let mut samples = vec![0.; 48000];
    samples[12012] = 0.5;
    let clip = Arc::new(AudioClip { samples, channels: 2, sample_rate: 48000 });
    for speed in [1., 0.75, 0.5, 0.25] {
        let mut rt = RtBenchHarness::new(44100, 2);
        rt.set_live_source(Some(Box::new(render::Song(clip.clone(), 0.75))));
        rt.keep_pitch(false);
        schedule(&mut rt, &[beat(125.125, 0)], speed);
        rt.seek(125.);
        rt.play(true);
        let out = frames(&mut rt, 100);
        let frames = out.as_chunks::<2>().0;
        let drum = frames.iter().position(|p| p[0] > 0.1).unwrap();
        let click = frames.iter().position(|p| p[1] > 0.1).unwrap();
        assert!(drum.abs_diff(click) as f64 * speed < 2.);
        assert!((click as f64 * speed / 44.1 - 0.125).abs() < 0.03);
    }
}

#[test]
fn monitor_preserves_original_clock_grid_and_loop_until_load() {
    let (mix, beats) = fixture();
    let mut player = Player::silent();
    player.load(mix.clone(), &beats);
    player.set_loop(Some((500., 1750.)));
    player.set_speed(0.5);
    player.seek(1250.);
    player.play(true);
    let before = player.state.clone();
    let clock = player.tap_clock();
    let short = Arc::new(AudioClip { samples: vec![0.; 44100], channels: 2, sample_rate: 44100 });
    for monitor in [Some(short.clone()), None, Some(short)] {
        player.set_monitor(monitor.clone());
        assert_eq!(player.state.monitor.is_some(), monitor.is_some());
        assert_eq!(player.tap_clock(), clock);
        assert_eq!(player.position_ms(), 1250.);
        assert_eq!(player.state.range, before.range);
        assert_eq!(player.state.duration(), 2000.);
        assert_eq!(player.state.load_id, before.load_id);
        assert!(Arc::ptr_eq(&player.state.beats, &before.beats));
        assert!(Arc::ptr_eq(player.state.clip.as_ref().unwrap(), &mix));
    }
    player.load(mix, &beats);
    assert!(player.state.monitor.is_none());
}

#[test]
fn switch_at_half_speed_blends_at_same_time_without_moving_clicks() {
    let mix = Arc::new(AudioClip { samples: vec![0.4; 48000], channels: 1, sample_rate: 48000 });
    let mut samples = vec![0.; 88200];
    for frame in samples.as_chunks_mut::<2>().0 {
        frame[0] = -0.4;
    }
    samples[22050] = 0.8; // 250 ms, left only
    let drums = Arc::new(AudioClip { samples, channels: 2, sample_rate: 44100 });
    let mut rt = RtBenchHarness::new(48000, 2);
    rt.keep_pitch(false);
    schedule(&mut rt, &[beat(250., 0)], 0.5);
    rt.set_live_source(Some(Box::new(render::Song(mix.clone(), 0.5))));
    rt.play(true);
    frames(&mut rt, 19200);
    let (fade, done) = render::crossfade(render::Song(mix.clone(), 0.5), render::Song(drums.clone(), 0.5));
    rt.set_live_source(Some(fade));
    let out = frames(&mut rt, 4900);
    assert!(done.load(std::sync::atomic::Ordering::Relaxed));
    assert!((out[0] - 0.2).abs() < 0.005);
    assert!(out[..1600].as_chunks::<2>().0.windows(2).all(|p| (p[1][0] - p[0][0]).abs() < 0.005));
    assert!((out[1600] + 0.2).abs() < 0.001);
    assert!(out[9600] > 0.39 && out[9601..9609].iter().step_by(2).any(|s| s.abs() > 0.1));
    let (back, _) = render::crossfade(render::Song(drums, 0.5), render::Song(mix, 0.5));
    rt.set_live_source(Some(back));
    let out = frames(&mut rt, 2400);
    assert!((out[4798] - 0.2).abs() < 0.001);
}

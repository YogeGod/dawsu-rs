use super::{AudioClip, RtBenchHarness, render};
use std::f32::consts::TAU;

const RATE: u32 = 48000;
const SWITCH: usize = 96 * 512;

fn song(samples: Vec<f32>) -> render::Song {
    render::Song(AudioClip { samples, channels: 1, sample_rate: RATE }.into(), 1.)
}

/// Is there a sharp pop between drum hits when Mix switches to Drums at 1.024 s?
#[test]
#[ignore = "listening test: writes synthetic monitor clips to DAWSU_LISTEN"]
fn listen_monitor_switch() {
    let dir = std::path::PathBuf::from(std::env::var_os("DAWSU_LISTEN").unwrap());
    let mut mix = Vec::new();
    let mut drums = Vec::new();
    let mut reference = Vec::new();
    for i in 0..2 * SWITCH {
        let age = ((i + 6000) % 12000) as f32 / RATE as f32;
        let hit = 0.32 * (TAU * 135. * age).sin() * (-55. * age).exp();
        // A low test tone peaks at the cut, well away from a drum attack.
        let t = (i as f32 - SWITCH as f32) / RATE as f32;
        let tone = 0.55 * (TAU * 83. * t).cos() * (i as f32 / 960.).min(1.);
        mix.push(hit + tone);
        drums.push(hit);
        reference.push(hit + tone * (1. - t / 0.005).clamp(0., 1.));
    }

    let mix = song(mix);
    let drums = song(drums);
    let render_clip = |name: &str, first: render::Song, next: Option<Box<dyn dawsu_audio::LiveAudioSource>>| {
        let mut rt = RtBenchHarness::new(RATE, 2);
        rt.keep_pitch(false);
        super::schedule(&mut rt, &[], 1.);
        rt.set_live_source(Some(Box::new(first)));
        rt.play(true);
        let mut out = vec![0.; SWITCH * 4];
        let mut next = next;
        for (i, block) in out.chunks_mut(1024).enumerate() {
            if i * 512 == SWITCH && next.is_some() {
                rt.set_live_source(next.take());
            }
            rt.fill(block);
            rt.drain_retired();
        }
        let (left, right): (Vec<_>, Vec<_>) = out.as_chunks::<2>().0.iter().map(|&[l, r]| (l, r)).unzip();
        dawsu_stems::write_stereo_wav_atomic(&dir.join(name), &left, &right, RATE).unwrap();
        left
    };
    let expected = render_clip("reference.wav", song(reference), None);
    let (fade, _) = render::crossfade(mix.clone(), drums.clone());
    let actual = render_clip("new.wav", mix.clone(), Some(fade));
    let broken = render_clip("broken.wav", mix, Some(Box::new(drums)));
    assert!((broken[SWITCH] - broken[SWITCH - 1]).abs() > 0.5);
    assert!((broken[SWITCH] - expected[SWITCH]).abs() > 0.5);
    assert!(actual.iter().zip(expected).all(|(a, b)| (a - b).abs() < 0.0001));
}

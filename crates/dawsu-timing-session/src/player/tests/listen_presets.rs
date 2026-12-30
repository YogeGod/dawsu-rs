use super::{AudioClip, Player, RtBenchHarness, render};
use crate::{ClickKit, ClickSetup, ClickSlot, click_sound};
use dawsu_audio::{STRIP_HITSOUNDS, ScheduledSound, Shape};
use dawsu_timing::meter::ClickCue;
use std::{f32::consts::TAU, sync::Arc};

const RATE: u32 = 48_000;
const BLOCK: usize = 512;
const FRAMES: usize = 192 * BLOCK;
const GAIN: f32 = 0.8;

fn track(bed: &Arc<AudioClip>, setup: ClickSetup, cues: &[ClickCue]) -> Vec<ScheduledSound> {
    let mut player = Player::silent();
    player.load(bed.clone(), &[]);
    player.set_gains(1., GAIN);
    player.set_click_track(&[], Some(cues.into()), setup);
    render::schedule(&player.state)
}

fn mix(bed: &Arc<AudioClip>, sounds: Vec<ScheduledSound>) -> Vec<f32> {
    mix_with_switch(bed, sounds, None)
}

const SWITCH: usize = 96 * BLOCK;

fn mix_with_switch(bed: &Arc<AudioClip>, sounds: Vec<ScheduledSound>, mut next: Option<Box<dyn dawsu_audio::LiveAudioSource>>) -> Vec<f32> {
    let mut rt = RtBenchHarness::new(RATE, 2);
    rt.keep_pitch(false);
    rt.set_live_source(Some(Box::new(render::Song(bed.clone(), 1.))));
    let load = rt.prepare_load(None, sounds, 1.);
    rt.push_prepared_load(load);
    rt.play(true);
    let mut out = vec![0.; bed.samples.len() * 2];
    for (i, block) in out.as_chunks_mut::<{ BLOCK * 2 }>().0.iter_mut().enumerate() {
        if i * BLOCK == SWITCH && next.is_some() {
            rt.set_live_source(next.take());
        }
        rt.fill(block);
        rt.drain_retired();
    }
    out
}

fn passage() -> [Vec<f32>; 3] {
    let samples = (0..FRAMES)
        .map(|i| {
            let t = (i % 12_000) as f32 / RATE as f32;
            0.15 * (TAU * 115. * t).sin() * (-55. * t).exp()
        })
        .collect();
    let bed = Arc::new(AudioClip { samples, channels: 1, sample_rate: RATE });
    let mut setup = ClickSetup::preset(ClickKit::Block);
    setup.slots[1] = ClickSlot { kit: ClickKit::Clave, pitch: -2, volume: 75 };
    setup.slots[3].pitch = 2;
    let cues = [2, 4, 1, 3, 2, 4, 1].into_iter().enumerate().map(|(i, level)| ClickCue { time_ms: (i + 1) as f64 * 250., level }).collect::<Vec<_>>();
    // Place each dry one-shot once, independently of the player's cue scheduler.
    let mut dry = cues
        .iter()
        .map(|cue| {
            let index = usize::from(cue.level - 1);
            let slot = setup.slots[index];
            ScheduledSound {
                at_ms: cue.time_ms,
                end_ms: None,
                clip: click_sound::sample(slot, cue.level),
                gain: GAIN * [0.24, 0.43, 0.67, 1.][index] * (slot.volume as f32 / 100.),
                strip_id: STRIP_HITSOUNDS,
                shape: Shape { sides: [1.; 2], cut_ms: None },
            }
        })
        .collect::<Vec<_>>();
    let reference = mix(&bed, dry.clone());
    let new = mix(&bed, track(&bed, setup, &cues));
    let mut double = dry[5].clone();
    double.at_ms += 40.;
    double.gain *= 0.45;
    dry.insert(6, double);
    [reference, new, mix(&bed, dry)]
}

#[test]
fn custom_woodblock_has_one_attack() {
    let [reference, new, broken] = passage();
    assert!(new.iter().zip(&reference).all(|(a, b)| (a - b).abs() < 1e-5));
    let ms = 2 * RATE as usize / 1000;
    assert!(new[1500 * ms..1510 * ms].iter().any(|s| s.abs() > 0.2));
    // Only the decaying bass pulse should remain when the planted repeat arrives.
    assert!(new[1540 * ms..1550 * ms].iter().all(|s| s.abs() < 0.03));
    assert!(broken[..1540 * ms] == reference[..1540 * ms]);
    assert!(broken[1540 * ms..1550 * ms].iter().zip(&reference[1540 * ms..]).any(|(a, b)| (a - b).abs() > 0.1));
    assert!(broken[1700 * ms..] == reference[1700 * ms..]);
}

fn write_clip(name: &str, out: Vec<f32>) {
    let dir = std::path::PathBuf::from(std::env::var_os("DAWSU_LISTEN").expect("set DAWSU_LISTEN to a scratch folder"));
    std::fs::create_dir_all(&dir).unwrap();
    let (left, right): (Vec<_>, Vec<_>) = out.as_chunks::<2>().0.iter().map(|&[l, r]| (l, r)).unzip();
    dawsu_stems::write_stereo_wav_atomic(&dir.join(name), &left, &right, RATE).unwrap();
}

fn write_passage(clips: [Vec<f32>; 3]) {
    for (name, out) in ["reference.wav", "new.wav", "broken.wav"].into_iter().zip(clips) {
        write_clip(name, out);
    }
}

/// Is there a second clack 40 ms after the strong woodblock at 1.500 s?
#[test]
#[ignore = "listening test: makes sound files, checks nothing"]
fn listen_preset_click() {
    write_passage(passage());
    let silence = Arc::new(AudioClip { samples: vec![0.; 120 * BLOCK], channels: 1, sample_rate: RATE });
    let cues = [4, 3, 2, 1].into_iter().enumerate().map(|(i, level)| ClickCue { time_ms: 100. + i as f64 * 300., level }).collect::<Vec<_>>();
    for (i, kit) in ClickKit::ALL.into_iter().enumerate() {
        let sounds = track(&silence, ClickSetup::preset(kit), &cues);
        write_clip(&format!("preset-{i:02}.wav"), mix(&silence, sounds));
    }
}

fn solo_transition() -> [Vec<f32>; 3] {
    // Peak halfway between clicks. Pre-fade the reference independently over 5 ms.
    let tone = |pre_fade: bool| {
        let samples = (0..FRAMES)
            .map(|i| {
                let t = (i as f32 - SWITCH as f32) / RATE as f32;
                let gain = if pre_fade { (1. - t / 0.005).clamp(0., 1.) } else { 1. };
                0.6 * (TAU * 80. * t).cos() * (i as f32 / 960.).min(1.) * gain
            })
            .collect();
        Arc::new(AudioClip { samples, channels: 1, sample_rate: RATE })
    };
    let bed = tone(false);
    let cues = (0..8).map(|i| ClickCue { time_ms: 149. + 250. * i as f64, level: 2 }).collect::<Vec<_>>();
    let sounds = track(&bed, ClickSetup::preset(ClickKit::Block), &cues);
    let muted = render::Song(bed.clone(), 0.);
    let (fade, _) = render::crossfade(render::Song(bed.clone(), 1.), muted.clone());
    [mix(&tone(true), sounds.clone()), mix_with_switch(&bed, sounds.clone(), Some(fade)), mix_with_switch(&bed, sounds, Some(Box::new(muted)))]
}

#[test]
fn solo_gain_crossfade_preserves_clicks_without_a_step() {
    let [reference, new, broken] = solo_transition();
    assert!(new.iter().zip(&reference).all(|(a, b)| (a - b).abs() < 1e-4));
    let cut = SWITCH * 2;
    assert!((broken[cut] - broken[cut - 2]).abs() > 0.5);
    assert!((new[cut] - new[cut - 2]).abs() < 0.01);
    let ms = 2 * RATE as usize / 1000;
    assert!(new[1030 * ms..1149 * ms].iter().all(|s| s.abs() < 1e-5));
    assert!(new[1149 * ms..1160 * ms].iter().any(|s| s.abs() > 0.05));
}

/// Is there a pop when Click only mutes the tone at 1.024 s?
#[test]
#[ignore = "listening test: makes sound files, checks nothing"]
fn listen_solo_transition() {
    write_passage(solo_transition());
}

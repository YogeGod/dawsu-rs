use crate::{AudioClip, RtBenchHarness, STRIP_DRY, ScheduledSound};
use std::{f64::consts::TAU, path::PathBuf, sync::Arc};

const RATE: usize = 48_000;

fn mono(samples: Vec<f32>) -> Arc<AudioClip> {
    Arc::new(AudioClip { samples, channels: 1, sample_rate: RATE as u32 })
}

// Evaluate the reference directly at the intended rate, independent of the sample resampler.
fn bell(rate: f64) -> Arc<AudioClip> {
    mono(
        (0..(0.4 * RATE as f64 / rate) as usize)
            .map(|i| {
                let t = i as f64 * rate / RATE as f64;
                let phase = TAU * 660. * t;
                ((0.4 * phase.sin() + 0.12 * (2.43 * phase).sin()) * (-16. * t).exp()) as f32
            })
            .collect(),
    )
}

/// Does the bell at 0.500 s ring at the wrong pitch (330 Hz at half speed or
/// 990 Hz at 1.5x with matching on, 660 Hz with matching off)?
#[test]
#[ignore = "listening test: makes sound files, checks nothing"]
fn scheduled_bell() {
    let root = PathBuf::from(std::env::var_os("DAWSU_LISTEN").unwrap());
    let song = mono(
        (0..RATE * 3)
            .map(|i| {
                let t = (i % (RATE / 3)) as f64 / RATE as f64;
                (0.12 * (TAU * 96. * t).sin() * (-42. * t).exp()) as f32
            })
            .collect(),
    );
    for (case, speed, matching) in [("half-on", 0.5, true), ("half-off", 0.5, false), ("fast-on", 1.5, true), ("fast-off", 1.5, false)] {
        let dir = root.join(case);
        std::fs::create_dir_all(&dir).unwrap();
        let expected = if matching { speed } else { 1. };
        let wrong = if matching { 1. } else { speed };
        for (name, rate) in [("reference", expected), ("new", 1.), ("broken", wrong)] {
            let cue = ScheduledSound { at_ms: 500. * speed, clip: bell(rate), gain: 1., shape: Default::default(), end_ms: None, strip_id: STRIP_DRY };
            let mut h = RtBenchHarness::new(RATE as u32, 2);
            let load = if name == "new" {
                h.prepare_load_with_sample_speed(Some(song.clone()), vec![cue], speed, matching)
            } else {
                h.prepare_load(Some(song.clone()), vec![cue], speed)
            };
            h.push_prepared_load(load);
            // Give the song and the bell opposite pitch behaviour.
            h.keep_pitch(matching);
            h.gains(1., 1.);
            h.play(true);
            let mut out = vec![0.; 132 * 1024];
            for block in out.as_chunks_mut::<1024>().0 {
                h.fill(block);
            }
            let pcm: Vec<_> = out.iter().map(|x| (x * 32767.) as i16).collect();
            std::fs::write(dir.join(format!("{name}.wav")), dawsu_test_support::wav16(RATE as u32, 2, &pcm)).unwrap();
        }
    }
}

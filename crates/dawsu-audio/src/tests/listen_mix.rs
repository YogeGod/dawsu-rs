use crate::{AudioClip, Passage, RtBenchHarness, STRIP_DRY, ScheduledSound};
use std::{
    f32::consts::TAU,
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool},
};

const RATE: usize = 48_000;

fn mono(samples: Vec<f32>) -> Arc<AudioClip> {
    Arc::new(AudioClip { samples, channels: 1, sample_rate: RATE as u32 })
}

fn cue(at_ms: f64, clip: Arc<AudioClip>) -> ScheduledSound {
    ScheduledSound { at_ms, clip, gain: 1., shape: Default::default(), end_ms: None, strip_id: STRIP_DRY }
}

fn snare() -> Arc<AudioClip> {
    let mut seed = 41_u32;
    mono(
        (0..RATE / 25)
            .map(|i| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let t = i as f32 / RATE as f32;
                let noise = seed as i32 as f32 / i32::MAX as f32;
                (0.48 * noise + 0.4 * (TAU * 204. * t).sin()) * (-85. * t).exp()
            })
            .collect(),
    )
}

fn write(case: &str, name: &str, h: &mut RtBenchHarness, blocks: usize) {
    let dir = PathBuf::from(std::env::var_os("DAWSU_LISTEN").unwrap()).join(case);
    std::fs::create_dir_all(&dir).unwrap();
    let mut out = vec![0.; blocks * 1024];
    for block in out.as_chunks_mut::<1024>().0 {
        h.fill(block);
    }
    let pcm: Vec<_> = out.iter().map(|x| (x * 32767.) as i16).collect();
    std::fs::write(dir.join(format!("{name}.wav")), dawsu_test_support::wav16(RATE as u32, 2, &pcm)).unwrap();
}

/// Is there a gap or a double strike at the 1.000 s loop wrap?
#[test]
#[ignore = "listening test: makes sound files, checks nothing"]
fn captured_wrap() {
    let song = mono(
        (0..RATE)
            .map(|i| {
                let t = (i % (RATE / 4)) as f32 / RATE as f32;
                1.35 * (TAU * 90. * t).sin() * (-32. * t).exp()
            })
            .collect(),
    );
    for name in ["reference", "new", "broken"] {
        let mut h = RtBenchHarness::new(RATE as u32, 2);
        let mut cues = vec![cue(0., snare()), cue(500., snare())];
        if name == "broken" {
            cues.push(cue(964., snare()));
        }
        let load = h.prepare_load(Some(song.clone()), cues, 1.);
        h.push_prepared_load(load);
        h.gains(1., 1.);
        h.cycle(Some((0., 1000.)));
        h.play(true);
        let pass = (name == "new").then(|| h.measure_loop());
        write("wrap", name, &mut h, 165);
        if let Some(mut pass) = pass {
            assert!(!pass.ranked().unwrap().unwrap().is_empty());
        }
    }
}

/// Does another source bleed into the isolated snare during its first 40 ms?
#[test]
#[ignore = "listening test: makes sound files, checks nothing"]
fn isolated_snare() {
    let ring = mono(
        (0..RATE / 5)
            .map(|i| {
                let t = i as f32 / RATE as f32;
                0.32 * (TAU * 1560. * t).sin() * (-15. * t).exp()
            })
            .collect(),
    );
    let input =
        Passage { song: Some(ring.clone()), offset_ms: 0., song_gain: 1., hits_gain: 1., sounds: vec![cue(80., ring), cue(100., snare())], selected: 1 };
    let [hit, _, tail] = input.render(&AtomicBool::new(false)).unwrap();
    let mut leak = hit.clone();
    for (x, y) in leak.samples.iter_mut().zip(tail.samples) {
        *x += 0.4 * y;
    }
    for (name, clip) in [("reference", snare()), ("new", Arc::new(hit)), ("broken", Arc::new(leak))] {
        let mut h = RtBenchHarness::new(RATE as u32, 2);
        h.audition(clip, 1.);
        write("snare", name, &mut h, 32);
    }
}

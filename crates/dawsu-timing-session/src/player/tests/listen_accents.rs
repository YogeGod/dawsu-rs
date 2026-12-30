use super::{RtBenchHarness, render};
use dawsu_timing::meter::ClickCue;

const RATE: u32 = 48_000;
const BLOCK: usize = 512;
const FRAMES: usize = 192 * BLOCK;

fn passage(sixth: Option<u8>) -> Vec<f32> {
    // One 7/8 bar at 120 BPM after a 250 ms lead-in. Group starts are 1, 3 and 5.
    let levels = [Some(4), Some(2), Some(3), Some(2), Some(3), sixth, Some(2)];
    let cues: Vec<_> = levels.into_iter().enumerate().filter_map(|(i, level)| Some(ClickCue { time_ms: (i + 1) as f64 * 250., level: level? })).collect();
    let mut rt = RtBenchHarness::new(RATE, 2);
    rt.keep_pitch(false);
    let sounds = render::counted_clicks(&cues, FRAMES as f64 * 1000. / RATE as f64, 0.6, [1.; 2]);
    let load = rt.prepare_load(None, sounds, 1.);
    rt.push_prepared_load(load);
    rt.play(true);
    let mut out = vec![0.; FRAMES * 2];
    for block in out.as_chunks_mut::<{ BLOCK * 2 }>().0 {
        rt.fill(block);
        rt.drain_retired();
    }
    out
}

#[test]
fn muted_sixth_eighth_matches_omission() {
    let reference = passage(None);
    let new = passage(Some(0));
    let broken = passage(Some(2));
    assert!(new == reference);
    let step = RATE as usize / 4 * 2; // Interleaved stereo samples per eighth.
    for i in 1..=7 {
        let attack = i * step..i * step + 96;
        assert!(broken[attack.clone()].iter().any(|s| s.abs() > 0.05), "missing click {i}");
        assert_eq!(reference[attack].iter().any(|s| s.abs() > 0.05), i != 6);
    }
    let gap = 6 * step..7 * step;
    assert!(reference[gap.clone()].iter().all(|&s| s == 0.));
    assert!(broken[..gap.start] == reference[..gap.start]);
    assert!(broken[gap.end..] == reference[gap.end..]);
}

/// Is there a stray click at 1.500 s, halfway between the clicks at 1.250 and 1.750 s?
#[test]
#[ignore = "listening test: makes sound files, checks nothing"]
fn listen_muted_sixth_eighth() {
    let dir = std::path::PathBuf::from(std::env::var_os("DAWSU_LISTEN").expect("set DAWSU_LISTEN to a scratch folder"));
    std::fs::create_dir_all(&dir).unwrap();
    for (name, sixth) in [("reference.wav", None), ("new.wav", Some(0)), ("broken.wav", Some(2))] {
        let out = passage(sixth);
        let (left, right): (Vec<_>, Vec<_>) = out.as_chunks::<2>().0.iter().map(|&[l, r]| (l, r)).unzip();
        dawsu_stems::write_stereo_wav_atomic(&dir.join(name), &left, &right, RATE).unwrap();
    }
}

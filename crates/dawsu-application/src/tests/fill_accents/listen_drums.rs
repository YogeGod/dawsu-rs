use super::{Draft, Gesture, ROWS, Scratch, TIMES, build_cues, choose, file, fixture, fs, wav16};
use crate::{
    desktop_services::attack::{AttackCache, AttackQuery},
    media_pool::{AudioCodec, MediaSampleEntry},
    media_pool_query::MediaQueryRow,
};
use dawsu_audio::{AudioClip, RtBenchHarness, ScheduledSound};
use std::{path::PathBuf, sync::Arc};

fn clip(samples: Vec<f32>) -> Arc<AudioClip> {
    Arc::new(AudioClip { samples, channels: 1, sample_rate: 48000 })
}

fn strike(hz: f32, ms: usize) -> Arc<AudioClip> {
    clip(
        (0..ms * 48)
            .map(|i| {
                let t = i as f32 / 48000.;
                let phase = std::f32::consts::TAU * hz * t;
                let edge = ((ms * 48 - 1 - i) as f32 / 240.).min(1.);
                edge * (0.53 * phase.sin() + 0.21 * (phase * 2.71).sin()) * (-24. * t).exp()
            })
            .collect(),
    )
}

fn cue(at_ms: f64, clip: Arc<AudioClip>, gain: f32) -> ScheduledSound {
    ScheduledSound { at_ms, clip, gain, end_ms: None, strip_id: 0, shape: Default::default() }
}

fn render(case: &str, role: &str, sounds: Vec<ScheduledSound>, blocks: usize) {
    let dir = PathBuf::from(std::env::var_os("DAWSU_LISTEN").unwrap()).join(case);
    fs::create_dir_all(&dir).unwrap();
    let mut h = RtBenchHarness::new(48000, 2);
    let load = h.prepare_load(Some(clip(vec![0.; blocks * 512])), sounds, 1.);
    h.push_prepared_load(load);
    h.play(true);
    let mut pcm = Vec::new();
    for _ in 0..blocks {
        let mut out = [0.; 1024];
        h.fill(&mut out);
        pcm.extend(out.as_chunks::<2>().0.iter().map(|x| ((x[0] + x[1]) * 16383.) as i16));
    }
    fs::write(dir.join(format!("{role}.wav")), wav16(48000, 1, &pcm)).unwrap();
}

/// Does the crash starting at 100 ms click at 420 ms after writing the shortened WAV?
#[test]
#[ignore = "listening test: makes sound files, checks nothing"]
fn crash() {
    let n = 320 * 48;
    let source = clip(
        (0..48000)
            .map(|i| {
                let t = i as f32 / 48000.;
                [718.75, 1518.75, 2343.75, 3693.75, 5218.75].iter().map(|hz| (t * std::f32::consts::TAU * hz).cos()).sum::<f32>() * 0.16 * (-2. * t).exp()
            })
            .collect(),
    );
    let cut = dawsu_sample_editor::hit_tail::cut(&source, n).unwrap();
    let bytes = dawsu_export::mixdown::encode_sample_wav32f(&cut.samples, 48000, 1).unwrap();
    let new = dawsu_audio::decode_bytes(bytes, Some("wav")).unwrap();
    let raw = &source.samples[..n];
    let reference = clip(raw.iter().enumerate().map(|(i, x)| x * ((n - 1 - i) as f32 / 575.).min(1.)).collect());
    for (role, sound) in [("reference", reference), ("new", new), ("broken", clip(raw.to_vec()))] {
        render("crash", role, vec![cue(100., sound, 1.)], 60);
    }
}

/// Is the second attack at 450 ms unlike the first at 100 ms?
#[test]
#[ignore = "listening test: makes sound files, checks nothing"]
fn attack() {
    let files = ["anchor", "different", "short"].map(|name| MediaSampleEntry {
        rel_path: name.into(),
        file_name: name.into(),
        size_bytes: 0,
        mtime_ms: 0,
        sample_rate: 48000,
        channels: 1,
        bit_depth: None,
        title: None,
        codec: AudioCodec::Wav,
        duration_ms: 0.,
    });
    let short = strike(305., 85);
    let mut padded = vec![0.; 41 * 48];
    padded.extend_from_slice(&short.samples);
    let kit = [strike(305., 215), strike(1650., 85), clip(padded)];
    let lanes = files.iter().zip(&kit).map(|(e, c)| (e.rel_path.clone(), c.clone())).collect();
    let query = AttackQuery { root: "kit".into(), anchor: "anchor".into(), window_ms: 25, limit_ms: 100 };
    let (_guard, work) = AttackCache::default().prepare(query, 1, lanes);
    let mut rows = (0..3).map(|entry_index| MediaQueryRow { entry_index, tag: String::new(), similarity: None }).collect();
    work.rank(&files, &mut rows);
    let best = rows[0].entry_index;
    for (role, sound, lead) in [("reference", short, 0.), ("new", kit[best].clone(), if best == 2 { 41. } else { 0. }), ("broken", kit[1].clone(), 0.)] {
        render("attack", role, vec![cue(100., kit[0].clone(), 1.), cue(450. - lead, sound, 1.)], 70);
    }
}

/// Is hit three missing at 725 ms, or is hit five too quiet at 1100 ms after rotating accents?
#[test]
#[ignore = "listening test: makes sound files, checks nothing"]
fn sequence() {
    let s = Scratch::new("listen-drums");
    let (mut app, drums) = fixture(&s);
    let mut accents = Draft::start(&app, &drums, Gesture::Accents).unwrap();
    accents.toggle(0);
    accents.turn(1);
    accents.apply(&mut app, &drums).unwrap();
    let kit = [530., 245., 122., 1630.].map(|hz| strike(hz, 110));
    for case in ["accents", "fill"] {
        let rows = if case == "fill" {
            choose(&app, &drums).apply(&mut app, &drums).unwrap();
            [1, 1, 0, 2, 2, 3]
        } else {
            [0; 6]
        };
        let hits = app.document().unwrap().composer.hitsounds();
        let (mut sounds, _) = build_cues(&app, hits, &[], |id| (0..ROWS.len()).find(|&i| file(i) == *id).map(|i| kit[i].clone()));
        sounds.retain(|c| c.at_ms < 44000.);
        for c in &mut sounds {
            c.at_ms -= 41900.;
        }
        let reference: Vec<_> = (0..6).map(|i| cue(f64::from(TIMES[i] - 41900), kit[rows[i]].clone(), [0.80, 0.85, 0.55, 0.72, 0.48, 0.66][i])).collect();
        let mut broken = reference.clone();
        if case == "fill" {
            broken.remove(2);
        } else {
            broken[4].gain = 0.10;
        }
        render(case, "reference", reference, 165);
        render(case, "new", sounds, 165);
        render(case, "broken", broken, 165);
    }
}

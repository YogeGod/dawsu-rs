use super::*;
use crate::app_playback::cue_schedule::build_cues;
use dawsu_audio::{AudioClip, RtBenchHarness, ScheduledSound};
use dawsu_foundation::digest::sha256_hex;
use dawsu_hitsounding::choke::{Rule, Rules};
use dawsu_test_support::wav16;
use std::{f32::consts::TAU, fs, sync::Arc};

fn strike(ms: usize, hz: f32, decay: f32) -> Vec<u8> {
    let n = ms * 48;
    let pcm = (0..n)
        .map(|i| {
            let t = i as f32 / 48000.;
            let edge = ((n - 1 - i) as f32 / 480.).min(1.);
            let ring = [1., 1.43, 1.71, 2.38, 2.63].iter().map(|f| (TAU * t * hz * f).sin()).sum::<f32>();
            (ring * 4200. * edge * (-decay * t).exp()) as i16
        })
        .collect::<Vec<_>>();
    wav16(48000, 1, &pcm)
}

fn schedule(app: &Application, doc: &Document, s: &Scratch) -> Vec<ScheduledSound> {
    build_cues(app, doc.composer.hitsounds(), &[], |id| {
        let SampleIdentity::File(name) = id else { return None };
        Some(dawsu_audio::decode(&s.path(name)).unwrap())
    })
    .0
}

fn render(dir: &Path, role: &str, cues: Vec<ScheduledSound>) {
    let mut rt = RtBenchHarness::new(48000, 2);
    let bed = Arc::new(AudioClip {
        sample_rate: 48000,
        channels: 1,
        samples: (0..300 * 512)
            .map(|i| {
                let t = (i % 12000) as f32 / 48000.;
                0.045 * (TAU * 104. * t).sin() * (-23. * t).exp()
            })
            .collect(),
    });
    let load = rt.prepare_load(Some(bed), cues, 1.);
    rt.push_prepared_load(load);
    rt.play(true);
    let mut pcm = Vec::new();
    for _ in 0..300 {
        let mut block = [0.; 1024];
        rt.fill(&mut block);
        pcm.extend(block.as_chunks::<2>().0.iter().map(|x| ((x[0] + x[1]) * 16383.) as i16));
    }
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join(format!("{role}.wav")), wav16(48000, 1, &pcm)).unwrap();
}

// Independent source edits, without the rule index or the production envelope.
fn control(mut cues: Vec<ScheduledSound>, broken: bool) -> Vec<ScheduledSound> {
    for cue in &mut cues {
        let ms = match (cue.at_ms as usize, broken) {
            (100, false) => 500,
            (1050, false) => 300,
            (100, true) => 680,
            (1050, true) => 480,
            (2000, true) => 270,
            (600, true) if cue.clip.samples.len() == 480 * 48 => 55,
            _ => continue,
        };
        let end = ms * 48;
        let samples = cue.clip.samples[..end].iter().enumerate().map(|(i, x)| x * ((end - 1 - i) as f32 / 575.).min(1.)).collect();
        cue.clip = Arc::new(AudioClip { sample_rate: 48000, channels: 1, samples });
    }
    cues
}

/// Does the high ring leak past the pedal at 600 ms or the closed hat at 1350 ms?
/// Does the lower layer at 600 ms die early? Does the unrelated tap at 2270 ms
/// silence the open hat? Is its natural tail missing around 2650 ms?
#[test]
#[ignore = "listening test: makes sound files, checks nothing"]
fn directed_hats() {
    let root = PathBuf::from(std::env::var_os("DAWSU_LISTEN").unwrap());
    let s = Scratch::new("listen-directed-hats");
    let open = strike(950, 1733., 1.6);
    fs::write(s.path("open.wav"), &open).unwrap();
    for (name, ms, hz, decay) in
        [("normal-hitnormal2.wav", 95, 2720., 38.), ("normal-hitclap2.wav", 480, 330., 5.), ("closed.wav", 75, 3150., 52.), ("tap.wav", 100, 580., 37.)]
    {
        fs::write(s.path(name), strike(ms, hz, decay)).unwrap();
    }
    let map = sample_osu(
        "Directed",
        &[
            "256,192,100,1,0,0:0:0:85:open.wav",
            "256,192,600,1,8,1:1:2:85:",
            "256,192,1050,1,0,0:0:0:85:open.wav",
            "256,192,1350,1,0,0:0:0:85:closed.wav",
            "256,192,2000,1,0,0:0:0:85:open.wav",
            "256,192,2270,1,0,0:0:0:85:tap.wav",
        ],
    );
    let (mut app, path) = open_text(&s, "directed.osu", &map);
    let dry = schedule(&app, app.document().unwrap(), &s);
    let triggers = [standard(SampleSet::Normal, Hitsound::Normal, 2), SampleIdentity::File("closed.wav".into())].into();
    let rules = Rules::from([("open.wav".into(), Rule { digest: sha256_hex(&open), triggers })]);
    app.doc_session.document.as_mut().unwrap().composer.set_choke_rules(rules);
    let live = schedule(&app, app.document().unwrap(), &s);
    save_through_summary(&mut app, s.path("backups"));
    let written = schedule(&app, &Document::read(&path).unwrap(), &s);
    for (case, cues) in [("callback", live), ("saved", written)] {
        let dir = root.join(case);
        render(&dir, "reference", control(dry.clone(), false));
        render(&dir, "broken", control(dry.clone(), true));
        render(&dir, "new", cues);
    }
}

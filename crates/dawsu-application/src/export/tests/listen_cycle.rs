//! A one-second scratch map. Both circles play custom hitnormals at 70%.
use super::left_out_tests::{SKIN, Set, difficulty};
use super::{CopyOptions, ExportOptions, Scratch, opened};
use crate::{pending, sample_checks::encode_pcm16_wav};
use dawsu_foundation::safe_write::write_new;
use dawsu_hitsounding::{Decompiled, LaneSource, decompile};
use std::{
    fs,
    path::{Path, PathBuf},
};

const RATE: usize = 44_100;
const RIGHT: usize = RATE * 7 / 10;
const GAIN: f32 = 0.7 * 0.8; // osu! attenuates hitnormals.

fn drum(hz: f32) -> Vec<u8> {
    let samples: Vec<_> = (0..RATE / 8)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            0.8 * (std::f32::consts::TAU * hz * t).sin() * (-55.0 * t).exp()
        })
        .collect();
    encode_pcm16_wav(&samples, RATE as u32, 1).unwrap()
}

fn add(out: &mut [f32], at: usize, wav: Vec<u8>, gain: f32) {
    let clip = dawsu_audio::decode_bytes(wav, Some("wav")).unwrap();
    assert_eq!(clip.sample_rate, RATE as u32);
    for (dst, frame) in out[at..].iter_mut().zip(clip.samples.chunks_exact(clip.channels)) {
        *dst += frame[0] * gain;
    }
}

fn exported(map: &Path, mut out: Vec<f32>) -> Vec<f32> {
    let dir = map.parent().unwrap();
    let file = dawsu_osu_format::OsuFile::read(fs::read(map).unwrap()).file;
    let folder = pending::listing(dir, &pending::Pending::default()).unwrap();
    let Decompiled::Done(hits) = decompile(&file, &folder, &|| false, &mut |_, _| {}) else { panic!("decompile") };
    for moment in hits.moments() {
        let at = (moment.time().ms() * RATE as f64 / 1000.0).round() as usize;
        for id in moment.hits() {
            let LaneSource::File(name) = &hits.lane(id).unwrap().source else { panic!("expected custom drum") };
            let gain = moment.hit_volume(id) as f32 / 100.0 * 0.8;
            add(&mut out, at, fs::read(dir.join(name)).unwrap(), gain);
        }
    }
    out
}

/// At 0.700 s, did the higher source tap replace the target's low thump at the excluded right marker?
#[test]
#[ignore = "listening test: makes sound files, checks nothing"]
fn excluded_right_marker() {
    let dir = PathBuf::from(std::env::var_os("DAWSU_LISTEN").unwrap()).join("cycle");
    let scratch = Scratch::new("listen-cycle");
    let tap = drum(940.0);
    let thump = drum(175.0);
    write_new(&scratch.path("soft-hitnormal2.wav"), &tap).unwrap();
    write_new(&scratch.path("soft-hitnormal3.wav"), &thump).unwrap();
    let source = difficulty(0, "HS", SKIN, &["256,192,200,1,0,2:0:2:70:", "256,192,700,1,0,2:0:2:70:"]);
    let target = difficulty(0, "Hard", SKIN, &["100,100,200,1,0,2:0:3:70:", "100,100,700,1,0,2:0:3:70:"]);
    write_new(&scratch.path("source.osu"), source.as_bytes()).unwrap();
    write_new(&scratch.path("hard.osu"), target.as_bytes()).unwrap();
    let app = opened(&scratch.path("source.osu").canonicalize().unwrap());
    let targets = vec![scratch.path("hard.osu").canonicalize().unwrap()];
    let mut set = Set { scratch, app, targets };
    set.app.set_locators(200.0, 700.0, false);
    let id = set.preview_with(ExportOptions {
        targets: set.targets.clone(),
        copy: CopyOptions { range: Some((200.0, 700.0)), ..Default::default() },
        ..Default::default()
    });
    set.plan();
    set.write(id);

    // Keep the original sample bytes for both controls, independent of the written files.
    let mut backing = vec![0.0; RATE];
    add(&mut backing, RATE * 45 / 100, drum(320.0), 0.08);
    let new = exported(&set.targets[0], backing.clone());
    let mut reference = backing;
    add(&mut reference, RATE / 5, tap.clone(), GAIN);
    let mut broken = reference.clone();
    add(&mut reference, RIGHT, thump, GAIN);
    add(&mut broken, RIGHT, tap, GAIN);
    let peak = reference[RIGHT..RIGHT + RATE / 10].iter().zip(&broken[RIGHT..]).map(|(a, b)| (a - b).abs()).fold(0.0_f32, f32::max);
    assert!(peak > 0.1, "inaudible control difference at 700 ms: {peak}");
    eprintln!("Control peak difference at 700–800 ms: {peak}");
    fs::create_dir_all(&dir).unwrap();
    for (name, samples) in [("reference", reference), ("new", new), ("broken", broken)] {
        write_new(&dir.join(format!("{name}.wav")), &encode_pcm16_wav(&samples, RATE as u32, 1).unwrap()).unwrap();
    }
}

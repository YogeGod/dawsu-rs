//! Read the written circles without the editor's session, using a low test tone as the skin normal.
use super::sample_remix::tone;
use super::*;
use dawsu_hitsounding::{Decompiled, LaneSource, decompile};
use std::fs;

pub(super) const NORMAL: f32 = 180.0;
const RATE: usize = 44_100;

pub(super) fn passage() -> Vec<f32> {
    // Quiet synthetic backing under both hits, identical for all three versions.
    (0..RATE).map(|i| 0.012 * (std::f32::consts::TAU * 90.0 * i as f32 / RATE as f32).sin()).collect()
}

fn add(out: &mut [f32], ms: usize, bytes: Vec<u8>, gain: f32) {
    if bytes == crate::STANDARD_SILENT_WAV {
        return;
    }
    let clip = dawsu_audio::decode_bytes(bytes, Some("wav")).unwrap();
    let frames = clip.samples.len() / clip.channels;
    for (i, dst) in out[ms * RATE / 1000..].iter_mut().enumerate() {
        let pos = i as f64 * f64::from(clip.sample_rate) / RATE as f64;
        let frame = pos as usize;
        if frame >= frames {
            break;
        }
        let sample = |f: usize| clip.samples[f * clip.channels];
        let a = sample(frame);
        let b = sample((frame + 1).min(frames - 1));
        *dst += gain * (a + (b - a) * pos.fract() as f32);
    }
}

pub(super) fn signal(out: &mut [f32], ms: usize, hz: f32, gain: f32) {
    add(out, ms, tone(hz), gain);
}

pub(super) fn saved(map: &Path, times: [i64; 2]) -> Vec<f32> {
    let dir = map.parent().unwrap();
    let file = dawsu_osu_format::OsuFile::read(fs::read(map).unwrap()).file;
    let folder = pending::listing(dir, &pending::Pending::default()).unwrap();
    let Decompiled::Done(hits) = decompile(&file, &folder, &|| false, &mut |_, _| {}) else { panic!("decompile") };
    let mut out = passage();
    for (ms, at) in times.into_iter().zip([200, 700]) {
        for moment in hits.moments().iter().filter(|m| m.time().ms() as i64 == ms) {
            for id in moment.hits() {
                let bytes = match &hits.lane(id).unwrap().source {
                    LaneSource::File(name) => fs::read(dir.join(name)).unwrap(),
                    LaneSource::Skin => tone(NORMAL),
                };
                let normal = matches!(id, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Normal), .. });
                let gain = moment.hit_volume(id) as f32 / 100.0;
                add(&mut out, at, bytes, if normal { gain * 0.8 } else { gain });
            }
        }
    }
    out
}

pub(super) fn write(case: &str, reference: &[f32], new: &[f32], broken: &[f32]) {
    let dir = PathBuf::from(std::env::var_os("DAWSU_LISTEN").unwrap()).join(case);
    fs::create_dir_all(&dir).unwrap();
    for (name, samples) in [("reference", reference), ("new", new), ("broken", broken)] {
        let wav = crate::sample_checks::encode_pcm16_wav(samples, RATE as u32, 1).unwrap();
        fs::write(dir.join(format!("{name}.wav")), wav).unwrap();
    }
}

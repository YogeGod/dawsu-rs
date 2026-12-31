use super::*;
use dawsu_foundation::{SongTime, digest::sha256_hex};
use dawsu_hitsounding::choke::Rule;
use std::{fs, path::Path};

fn fixture(scratch: &Scratch, rate: u32) -> (Application, SampleIdentity, String) {
    let source = dawsu_test_support::wav16(rate, 1, &[8192; 4800]);
    fs::write(scratch.path("open.wav"), &source).unwrap();
    fs::write(scratch.path("pedal.wav"), wave(1000)).unwrap();
    let map = sample_osu("Short", &["256,192,1000,1,0,0:0:0:65:open.wav", "256,192,1200,1,0,0:0:0:85:pedal.wav"]);
    let (app, _) = open_text(scratch, "short.osu", &map);
    (app, SampleIdentity::File("open.wav".into()), sha256_hex(&source))
}

fn check_cut(path: &Path, rate: u32, frames: usize) {
    let clip = dawsu_audio::decode(path).unwrap();
    assert_eq!((clip.sample_rate, clip.channels, clip.samples.len()), (rate, 1, frames));
    assert_eq!(clip.samples[0], 0.25);
    assert_eq!(clip.samples[frames - 1], 0.);
    assert!(clip.samples.windows(2).all(|pair| pair[0] > pair[1]));
    let bytes = fs::read(path).unwrap();
    assert_eq!(u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize + 8, bytes.len());
    assert!(bytes.len() >= dawsu_export::rc_master::MIN_FILE_BYTES, "only {} bytes", bytes.len());
}

fn check_trigger(after_ms: f64, check: impl FnOnce(&Path)) {
    let scratch = Scratch::new("review406-trigger");
    let (app, lane, digest) = fixture(&scratch, 48_000);
    let doc = app.document().unwrap();
    let mut hits = doc.composer.hitsounds().clone();
    let pedal = SampleIdentity::File("pedal.wav".into());
    let id = hits.add_moment(SongTime::from_ms(1000. + after_ms), 85);
    hits.add_hit(id, pedal.clone());
    hits.set_choke_rules([("open.wav".into(), Rule { digest, triggers: [pedal].into() })].into());
    let baked = crate::choke_bake::prepare(&hits, &doc.pending, scratch.dir(), &|| false).unwrap().unwrap();
    let SampleIdentity::File(name) = &baked.remaps[&(0, lane)] else { panic!("expected a file cut") };
    check(&baked.pending.get(name).unwrap().path);
}

#[test]
fn review406_five_ms_mono_keeps_240_frames_and_meets_file_minimum() {
    check_trigger(5., |path| check_cut(path, 48_000, 240));
}

#[test]
fn review406_subframe_trigger_decodes_as_silence() {
    check_trigger(0.01, |path| {
        let clip = dawsu_audio::decode(path).unwrap();
        assert_eq!((clip.sample_rate, clip.channels), (48_000, 1));
        assert_eq!(clip.samples.as_slice(), &[0.]);
    });
}

#[test]
fn review406_manual_twelve_ms_at_eight_khz_keeps_96_frames() {
    let scratch = Scratch::new("review406-manual");
    let (mut app, lane, _) = fixture(&scratch, 8000);
    app.select_hit(HitKey { moment: 0, lane }, false);
    app.open_hit_tail().unwrap();
    until(&mut app, "load manual cut", |app| {
        app.poll_hit_tail().unwrap();
        app.hit_tail().is_some_and(|tail| !tail.loading())
    });
    let name = app.hit_tail().unwrap().name().to_owned();
    app.set_hit_tail_end(96);
    app.render_hit_tail(true).unwrap();
    until(&mut app, "apply manual cut", |app| {
        app.poll_hit_tail().unwrap();
        app.hit_tail().is_none()
    });
    check_cut(&app.document().unwrap().pending.get(&name).unwrap().path, 8000, 96);
}

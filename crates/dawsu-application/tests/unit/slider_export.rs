use super::*;
use crate::{Document, output};
use dawsu_test_support::Scratch;
use std::fs;

#[test]
fn opt_in_stages_finite_slide_whistle_and_tick_audio_beside_native_hits() {
    let scratch = Scratch::new("generate-slider-audio");
    let root = scratch.path(".");
    let path = root.join("Example [Hard].osu");
    let original = concat!(
        "osu file format v14\r\n\r\n[General]\r\nMode:0\r\n\r\n",
        "[Metadata]\r\nVersion:Hard\r\nBeatmapID:7\r\nSource:fixture\r\n\r\n",
        "[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n",
        "[TimingPoints]\r\n0,500,4,0,1,100,1,0\r\n1300,-100,4,0,3,50,0,0\r\n\r\n[HitObjects]\r\n",
        "100,100,1000,2,2,L|300:100,1,200,0|0,0:0|0:0,0:0:0:0:\r\n",
    );
    fs::write(&path, original).unwrap();
    let wav = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0";
    for (name, amplitude) in [("soft-sliderslide.wav", 4096i16), ("soft-sliderwhistle.wav", 8192), ("soft-slidertick3.wav", 16384)] {
        let mut bytes = wav.to_vec();
        bytes.extend(amplitude.to_le_bytes());
        fs::write(root.join(name), bytes).unwrap();
    }

    let source = Source::from_document(&Document::read(&path).unwrap());
    let plan = output::generate(&source, &|| false).unwrap();
    assert_eq!(plan.mix_paths().count(), 0);
    let plain = &plan.files[0].file;
    let native = plain.hit_objects().iter().map(|object| plain.line_text(object.line()).unwrap()).collect::<Vec<_>>();
    assert_eq!(native.len(), 2);
    let mut file = plain.clone();
    let defaults = scratch.path("defaults");
    let (assets, _) = stage(
        &StageInput { source: &source, root: &root, defaults: &defaults, previous: &[], already_staged: &[], format: mixes::MixFormat::Wav16 },
        &mut file,
        &|| false,
    )
    .unwrap();
    assert_eq!(assets.len(), 2);
    assert!(assets.iter().all(|asset| !asset.path.exists()));
    let body = &source.hits.bodies()[0];
    assert_eq!(body.ticks().len(), 1);
    let loop_clip = assets[0].clip();
    let frames = ((body.end().ms() - body.start().ms()) * 48.0).ceil() as usize;
    assert_eq!(loop_clip.samples.len(), frames * 2);
    assert!(loop_clip.samples.iter().all(|&sample| sample == 0.375));
    // The one-frame tick, padded with silence to 25 ms (osu! ranking, 2026-12-10).
    let tick = assets[1].clip().samples.to_vec();
    assert_eq!(tick[..2], [0.25, 0.25]);
    assert!(tick.len() == 2 * 1200 && tick[2..].iter().all(|&sample| sample == 0.0), "{}", tick.len());

    let reopened = OsuFile::read(file.to_bytes()).file;
    let objects = reopened.hit_objects();
    assert_eq!(objects.len(), 4);
    assert_eq!(objects[0].time(), objects[1].time());
    assert_eq!(objects[0].hit_sample().unwrap().filename.as_deref(), assets[0].path.file_name().unwrap().to_str());
    assert_eq!(objects[2].hit_sample().unwrap().filename.as_deref(), assets[1].path.file_name().unwrap().to_str());
    assert_eq!(reopened.line_text(objects[1].line()).unwrap(), native[0]);
    assert_eq!(reopened.line_text(objects[3].line()).unwrap(), native[1]);

    let unchanged_sections = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap().split("[HitObjects]").next().unwrap().to_owned();
    assert_eq!(unchanged_sections(reopened.to_bytes()), unchanged_sections(plain.to_bytes()));
    assert_eq!(fs::read(&path).unwrap(), original.as_bytes());
    mixes::publish(&assets, None, &|| false).unwrap().keep();
    let mut repeat = plain.clone();
    let prev_bytes = file.to_bytes();
    let (reused, _) = stage(
        &StageInput { source: &source, root: &root, defaults: &defaults, previous: &prev_bytes, already_staged: &[], format: mixes::MixFormat::Wav16 },
        &mut repeat,
        &|| false,
    )
    .unwrap();
    assert_eq!(repeat.to_bytes(), file.to_bytes());
    assert_eq!(reused[0].path, assets[0].path);
    mixes::publish(&reused, None, &|| false).unwrap().keep();
}

/// Owner Q11 (2026-12-11): a repeat Generate keeps an older dawsu!'s tiny unpadded tick mix
/// under its own name and bytes.
#[test]
fn a_repeat_keeps_an_earlier_tiny_tick_mix() {
    let scratch = Scratch::new("generate-slider-audio-keep");
    let root = scratch.path(".");
    let path = root.join("Example [Hard].osu");
    let original = concat!(
        "osu file format v14\n[General]\nMode:0\n[Metadata]\nVersion:Hard\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n",
        "[TimingPoints]\n0,500,4,2,1,100,1,0\n[HitObjects]\n100,100,1000,2,2,L|300:100,1,200,0|0,0:0|0:0,0:0:0:0:\n",
    );
    fs::write(&path, original).unwrap();
    for (name, level) in [("soft-sliderslide.wav", 0.125), ("soft-sliderwhistle.wav", 0.25), ("soft-slidertick.wav", 0.5)] {
        fs::write(root.join(name), dawsu_export::mixdown::encode_wav16(&[level; 2]).unwrap()).unwrap();
    }
    let source = Source::from_document(&Document::read(&path).unwrap());
    let plain = output::generate(&source, &|| false).unwrap().files[0].file.clone();
    let defaults = scratch.path("defaults");
    let stage_after = |previous: &[u8]| {
        let mut file = plain.clone();
        let input = StageInput { source: &source, root: &root, defaults: &defaults, previous, already_staged: &[], format: mixes::MixFormat::Wav16 };
        let (assets, _) = stage(&input, &mut file, &|| false).unwrap();
        (file, assets)
    };
    let (file, assets) = stage_after(&[]);
    let tick = assets[1].path.file_name().unwrap().to_string_lossy().into_owned();
    assert_eq!(assets[1].clip().samples[..2], [0.5, 0.5]);
    // An older dawsu! wrote the one tick frame unpadded, under its own digest's name.
    let old = dawsu_export::mixdown::encode_wav16(&[0.5, 0.5]).unwrap();
    assert!(old.len() < 1024 && old != assets[1].wav_bytes());
    let old_name = format!("dawsu-mix-{}-1.wav", dawsu_foundation::digest::sha256_hex(&old));
    fs::write(root.join(&old_name), &old).unwrap();
    let previous = String::from_utf8(file.to_bytes()).unwrap().replace(&tick, &old_name);

    let (repeat, kept) = stage_after(previous.as_bytes());
    assert_eq!(String::from_utf8(repeat.to_bytes()).unwrap(), previous);
    let kept = kept.iter().find(|mix| mix.path.ends_with(&old_name)).expect("the earlier tick is kept");
    assert!(kept.is_reused() && kept.wav_bytes() == old.as_slice());
}

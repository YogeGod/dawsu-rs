use super::*;
use crate::compile::{Compiled, Placement, compile};
use crate::model::MomentId;
use crate::test_hits::skin;

const SAMPLE_MAP: &str = "\
osu file format v14\r\n\
\r\n\
[General]\r\n\
SampleSet: Normal\r\n\
\r\n\
[Difficulty]\r\n\
SliderMultiplier:1.4\r\n\
SliderTickRate:1\r\n\
\r\n\
[TimingPoints]\r\n\
0,500,4,1,0,70,1,0\r\n\
\r\n\
[HitObjects]\r\n\
256,192,1000,1,0,0:0:0:0:\r\n\
100,100,2000,2,0,L|200:100,1,140\r\n";

fn decompile_ok(file: &OsuFile, folder: &[String]) -> Hitsounds {
    match decompile(file, folder, &|| false, &mut |_, _| {}) {
        Decompiled::Done(h) => h,
        other => panic!("unexpected decompile outcome: {other:?}"),
    }
}

fn compile_ok(file: &OsuFile, hits: &Hitsounds, placement: Placement) -> OsuFile {
    match compile(file, hits, placement, &|| false, &mut |_, _| {}) {
        Compiled::Done { file, problems } => {
            assert!(problems.is_empty(), "unexpected compile problems: {problems:?}");
            file
        }
        Compiled::Cancelled => panic!("compile cancelled"),
    }
}

#[test]
fn valid_compiled_osu_passes_verification() {
    let base = OsuFile::read(SAMPLE_MAP.as_bytes().to_vec()).file;
    let mut hits = decompile_ok(&base, &[]);
    hits.add_hit(MomentId(0), skin(SampleSet::Soft, Hitsound::Clap));
    hits.set_volume(MomentId(0), 55);
    hits.set_body_set(0, SampleSet::Drum);
    hits.set_body_whistle(0, true);
    let compiled = compile_ok(&base, &hits, Placement::GreenLines);
    assert_eq!(verify_compiled_osu(&compiled.to_bytes(), &hits, &[]), Ok(()));
}

#[test]
fn valid_edit_below_five_percent_respects_saved_volume_floor() {
    let base = OsuFile::read(SAMPLE_MAP.as_bytes().to_vec()).file;
    let mut hits = decompile_ok(&base, &[]);
    hits.set_volume(MomentId(0), 2);
    let compiled = compile_ok(&base, &hits, Placement::GreenLines);
    assert_eq!(verify_compiled_osu(&compiled.to_bytes(), &hits, &[]), Ok(()));
}

#[test]
fn tampered_hitsound_sample_is_caught_with_timestamp() {
    let base = OsuFile::read(SAMPLE_MAP.as_bytes().to_vec()).file;
    let mut hits = decompile_ok(&base, &[]);
    hits.add_hit(MomentId(0), skin(SampleSet::Normal, Hitsound::Clap));
    let compiled = compile_ok(&base, &hits, Placement::GreenLines);
    let text = String::from_utf8(compiled.to_bytes()).unwrap();
    // Tamper the circle at 1000 ms so its clap bit (8) becomes finish (4).
    let tampered = text.replace("256,192,1000,1,8,", "256,192,1000,1,4,");
    assert_ne!(text, tampered);

    let err = verify_compiled_osu(tampered.as_bytes(), &hits, &[]).unwrap_err();
    assert_eq!(err.time_ms, Some(1000.0));
    let msg = err.to_string();
    assert!(msg.contains("1000 ms"), "error should mention timestamp: {msg}");
    assert!(msg.contains("normal-hitclap"), "error should mention expected sample: {msg}");
    assert!(msg.contains("normal-hitfinish"), "error should mention actual sample: {msg}");
}

#[test]
fn tampered_volume_is_caught_with_timestamp() {
    let base = OsuFile::read(SAMPLE_MAP.as_bytes().to_vec()).file;
    let mut hits = decompile_ok(&base, &[]);
    hits.set_volume(MomentId(0), 55);
    let compiled = compile_ok(&base, &hits, Placement::GreenLines);
    let text = String::from_utf8(compiled.to_bytes()).unwrap();
    let tampered = text.replace("1:0:0:55:", "1:0:0:35:");
    assert_ne!(text, tampered);

    let err = verify_compiled_osu(tampered.as_bytes(), &hits, &[]).unwrap_err();
    assert_eq!(err.time_ms, Some(1000.0));
    let msg = err.to_string();
    assert!(msg.contains("1000 ms"), "error should mention timestamp: {msg}");
    assert!(msg.contains("55%"), "error should mention expected volume: {msg}");
    assert!(msg.contains("35%"), "error should mention actual volume: {msg}");
}

#[test]
fn missing_osu_header_is_caught() {
    let base = OsuFile::read(SAMPLE_MAP.as_bytes().to_vec()).file;
    let hits = decompile_ok(&base, &[]);
    let err = verify_compiled_osu(b"not an osu file", &hits, &[]).unwrap_err();
    assert_eq!(err.time_ms, None);
    assert!(err.to_string().contains("format header"));
}

#[test]
fn envelope_preservation_accepts_scaled_volumes_and_untouched_low_object_volume() {
    let raw = "\
osu file format v14\r\n\
[General]\r\nSampleSet: Normal\r\n\
[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\
[TimingPoints]\r\n0,500,4,1,0,70,1,0\r\n1000,-100,4,1,0,35,0,0\r\n\
[HitObjects]\r\n256,192,1000,1,4,0:0:0:2:\r\n256,192,2000,1,8,0:0:0:50:\r\n";
    let pre_file = OsuFile::read(raw.as_bytes().to_vec()).file;
    let pre_hits = decompile_ok(&pre_file, &[]);
    let env = crate::volume_envelope::VolumeEnvelope::new(vec![crate::volume_envelope::VolumePoint {
        time_ms: 1000,
        volume: 50,
        curve: crate::volume_envelope::CurveKind::Step,
    }]);
    let (post_file, changed) = crate::volume_envelope::apply_envelope_to_osu(&pre_file, &env);
    assert!(changed > 0);
    let post_hits = decompile_ok(&post_file, &[]);
    assert_eq!(verify_envelope_preserved(&pre_hits, &post_hits), Ok(()));
}

#[test]
fn envelope_preservation_catches_changed_sample_with_timestamp() {
    let base = OsuFile::read(SAMPLE_MAP.as_bytes().to_vec()).file;
    let mut pre_hits = decompile_ok(&base, &[]);
    pre_hits.add_hit(MomentId(0), skin(SampleSet::Normal, Hitsound::Clap));
    let mut post_hits = pre_hits.clone();
    post_hits.remove_hit(MomentId(0), &skin(SampleSet::Normal, Hitsound::Clap));
    post_hits.add_hit(MomentId(0), skin(SampleSet::Normal, Hitsound::Finish));

    let err = verify_envelope_preserved(&pre_hits, &post_hits).unwrap_err();
    assert_eq!(err.time_ms, Some(1000.0));
    assert!(err.detail.contains("normal-hitclap"));
    assert!(err.detail.contains("normal-hitfinish"));
}

#[test]
fn envelope_preservation_rejects_below_5_percent_and_simultaneous_sample_change() {
    let raw_bad_vol = "\
osu file format v14\r\n\
[General]\r\nSampleSet: Normal\r\n\
[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\
[TimingPoints]\r\n0,500,4,1,0,70,1,0\r\n\
[HitObjects]\r\n256,192,1000,1,4,0:0:0:50:\r\n";
    let pre_hits = decompile_ok(&OsuFile::read(raw_bad_vol.as_bytes().to_vec()).file, &[]);
    let raw_lt5 = "\
osu file format v14\r\n\
[General]\r\nSampleSet: Normal\r\n\
[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\
[TimingPoints]\r\n0,500,4,1,0,70,1,0\r\n\
[HitObjects]\r\n256,192,1000,1,4,0:0:0:3:\r\n";
    let bad_vol_hits = decompile_ok(&OsuFile::read(raw_lt5.as_bytes().to_vec()).file, &[]);
    let vol_err = verify_envelope_preserved(&pre_hits, &bad_vol_hits).unwrap_err();
    assert_eq!(vol_err.time_ms, Some(1000.0));
    assert!(vol_err.detail.contains("5..=100%"));

    // Simultaneous valid envelope scaling (70 -> 80) AND altered slider whistle sound must still fail.
    let raw_slider = "\
osu file format v14\r\n\
[General]\r\nSampleSet: Normal\r\n\
[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\
[TimingPoints]\r\n0,500,4,1,0,70,1,0\r\n\
[HitObjects]\r\n256,192,1000,2,4,B|356:192,1,70\r\n";
    let pre_slider = decompile_ok(&OsuFile::read(raw_slider.as_bytes().to_vec()).file, &[]);
    let raw_slider_mut = "\
osu file format v14\r\n\
[General]\r\nSampleSet: Normal\r\n\
[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\
[TimingPoints]\r\n0,500,4,1,0,80,1,0\r\n\
[HitObjects]\r\n256,192,1000,2,2,B|356:192,1,70\r\n";
    let post_slider = decompile_ok(&OsuFile::read(raw_slider_mut.as_bytes().to_vec()).file, &[]);
    let sim_err = verify_envelope_preserved(&pre_slider, &post_slider).unwrap_err();
    assert_eq!(sim_err.time_ms, Some(1000.0));
}

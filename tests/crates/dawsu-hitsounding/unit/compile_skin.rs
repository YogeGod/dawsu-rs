use crate::compile::{Compiled, Placement, compile};
use crate::decompile::{Decompiled, decompile};
use crate::model::MomentId;
use crate::test_hits::std;
use crate::verify::verify_compiled_osu;
use dawsu_foundation::{Hitsound, SampleSet};
use dawsu_osu_format::OsuFile;

/// One circle on a red line with custom index 1.
const ONE_CIRCLE: &str = concat!(
    "osu file format v14\r\n",
    "[General]\r\nMode:0\r\n",
    "[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n",
    "[TimingPoints]\r\n0,500,4,1,1,60,1,0\r\n",
    "[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n",
);

#[test]
fn skin_index_0_and_index_1_compile_natively_with_zero_mixes() {
    let file = OsuFile::read(ONE_CIRCLE.as_bytes().to_vec()).file;
    let Decompiled::Done(mut hits) = decompile(&file, &[], &|| false, &mut |_, _| {}) else {
        panic!("decompile");
    };
    hits.add_hit(MomentId(0), std(SampleSet::Soft, Hitsound::Clap, 0));
    let Compiled::Done { file: out, problems } = compile(&file, &hits, Placement::GreenLines, &|| false, &mut |_, _| {}) else {
        panic!("compile");
    };
    assert!(problems.is_empty(), "expected native skin encoding with 0 mixes: {problems:?}");
    assert_eq!(out.timing_points().len(), 1, "must not add unnecessary green lines when point index=1 plays skin");
    verify_compiled_osu(&out.to_bytes(), &hits, &[]).unwrap();
}

#[test]
fn skin_fallback_uses_index_0_when_folder_shadows_index_1() {
    let folder = vec!["soft-hitclap.wav".to_string()];
    let file = OsuFile::read(ONE_CIRCLE.as_bytes().to_vec()).file;
    let Decompiled::Done(mut hits) = decompile(&file, &folder, &|| false, &mut |_, _| {}) else {
        panic!("decompile");
    };
    // Normal comes from Skin at index 1 (no normal-hitnormal.wav), clap added from Skin index 0.
    hits.add_hit(MomentId(0), std(SampleSet::Soft, Hitsound::Clap, 0));
    let Compiled::Done { file: out, problems } = compile(&file, &hits, Placement::GreenLines, &|| false, &mut |_, _| {}) else {
        panic!("compile");
    };
    assert!(problems.is_empty(), "expected green-line index 0 fallback without mix: {problems:?}");
    verify_compiled_osu(&out.to_bytes(), &hits, &folder).unwrap();
}

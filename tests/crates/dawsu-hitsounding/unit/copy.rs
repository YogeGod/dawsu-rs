use super::*;

fn test_map(objects: &str) -> OsuFile {
    let text = format!(
        "osu file format v14\r\n\r\n[General]\r\nMode:0\r\nSampleSet: Normal\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[TimingPoints]\r\n0,500,4,2,1,60,1,0\r\n\r\n[HitObjects]\r\n{objects}\r\n"
    );
    OsuFile::read(text.into_bytes()).file
}

fn dec(file: &OsuFile) -> Hitsounds {
    match decompile(file, &[], &|| false, &mut |_, _| {}) {
        Decompiled::Done(h) => h,
        _ => panic!("decompile failed"),
    }
}

fn run_plan(source: &OsuFile, target: &OsuFile, options: &CopyOptions) -> TargetPlan {
    match copy_hitsounds(&dec(source), source, std::slice::from_ref(target), &[], options, &|| false, &mut |_, _| {}) {
        CopyOutcome::Targets(mut list) => match list.remove(0) {
            TargetOutcome::Planned(plan) => *plan,
            other => panic!("unexpected target outcome: {other:?}"),
        },
        other => panic!("unexpected copy outcome: {other:?}"),
    }
}

fn moment_volumes(file: &OsuFile) -> Vec<(f64, Place, i32, Vec<SampleIdentity>)> {
    let parsed = OsuFile::read(file.to_bytes()).file;
    dec(&parsed).moments().iter().map(|m| (m.time().ms(), m.place(), m.volume(), m.hits().cloned().collect())).collect()
}

#[test]
fn slider_end_mute_mutes_unhit_slider_ends_above_min_beats_and_preserves_matched_ends() {
    // Source has a hit at 1000 (slider 1 head), a hit at 2500 (slider 2 tail with clap), and nothing at 1375 (slider 1 tail) or 3125 (short slider 3 tail).
    let source = test_map(concat!("256,192,1000,1,0,0:0:0:0:\r\n", "256,192,2500,1,8,0:0:0:80:",));
    let len_075 = 1.4 * 100.0 * 0.75; // 0.75 beats (>= 0.5) -> 1000..1375 (un-hit)
    let len_100 = 1.4 * 100.0 * 1.0; // 1.00 beats (>= 0.5) -> 2000..2500 (HIT by source at 2500!)
    let len_025 = 1.4 * 100.0 * 0.25; // 0.25 beats (< 0.5)  -> 3000..3125 (too short)
    let target = test_map(&format!(
        "100,100,1000,2,0,L|300:100,1,{len_075},0|0,0:0|0:0,0:0:0:0:\r\n\
             100,100,2000,2,0,L|300:100,1,{len_100},0|0,0:0|0:0,0:0:0:0:\r\n\
             100,100,3000,2,0,L|300:100,1,{len_025},0|0,0:0|0:0,0:0:0:0:"
    ));
    let options = CopyOptions {
        slider_end_mute: SliderEndMuteOptions { enabled: true, min_beats: 0.5, mute_spinner_ends: false, only_unhit: true, divisors: Vec::new() },
        ..CopyOptions::default()
    };
    let plan = run_plan(&source, &target, &options);
    assert_eq!(plan.muted, 1, "only the un-hit slider >= 0.5 beats should be muted");
    let moments = moment_volumes(&plan.file);
    // Slider 1 tail at 1375 ms -> muted to 5% (never < 5%)
    let tail1 = moments.iter().find(|m| (m.0 - 1375.0).abs() < 1.0).unwrap();
    assert_eq!(tail1.2, MINIMUM_PLAYED_VOLUME);
    assert!(tail1.2 >= 5);
    // Slider 2 tail at 2500 ms -> matched source clap at 80%, NEVER muted!
    let tail2 = moments.iter().find(|m| (m.0 - 2500.0).abs() < 1.0).unwrap();
    assert_eq!(tail2.2, 80, "matched slider end keeps its 80% volume");
    assert!(tail2.3.iter().any(|l| matches!(l, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Clap), .. })));
    // Slider 3 tail at 3125 ms -> shorter than min_beats (0.25 < 0.5), untouched at 60%
    let tail3 = moments.iter().find(|m| (m.0 - 3125.0).abs() < 1.0).unwrap();
    assert_eq!(tail3.2, 60, "slider shorter than min_beats is never muted");

    // Without asking for it, no slider end is muted.
    let source = test_map("256,192,1000,1,0,0:0:0:0:");
    let len = 1.4 * 100.0 * 0.75; // 0.75 beats -> ends at 1375 ms
    let target = test_map(&format!("100,100,1000,2,0,L|300:100,1,{len},0|0,0:0|0:0,0:0:0:0:"));
    let options = CopyOptions::default();
    assert!(!options.slider_end_mute.enabled);
    let plan = run_plan(&source, &target, &options);
    assert_eq!(plan.muted, 0);
    let moments = moment_volumes(&plan.file);
    assert_eq!(moments.last().unwrap().2, 60, "unmuted slider end stays at 60%");
}

#[test]
fn slider_end_mute_divisors_filters_by_beat_snap() {
    let source = test_map("256,192,1000,1,0,0:0:0:0:");
    let len_quarter = 1.4 * 100.0 * 0.75; // 1000..1375 (1/4 beat)
    let len_whole = 1.4 * 100.0 * 1.0; // 2000..2500 (1/1 beat)
    let target = test_map(&format!(
        "100,100,1000,2,0,L|300:100,1,{len_quarter},0|0,0:0|0:0,0:0:0:0:\r\n\
             100,100,2000,2,0,L|300:100,1,{len_whole},0|0,0:0|0:0,0:0:0:0:"
    ));
    let options = CopyOptions {
        slider_end_mute: SliderEndMuteOptions { enabled: true, min_beats: 0.5, mute_spinner_ends: false, only_unhit: true, divisors: vec![4] },
        ..CopyOptions::default()
    };
    let plan = run_plan(&source, &target, &options);
    assert_eq!(plan.muted, 1, "only the 1/4 slider end is muted; 1/1 end is untouched");
    let moments = moment_volumes(&plan.file);
    assert_eq!(moments.iter().find(|m| (m.0 - 1375.0).abs() < 1.0).unwrap().2, 5);
    assert_eq!(moments.iter().find(|m| (m.0 - 2500.0).abs() < 1.0).unwrap().2, 60);
}

#[test]
fn slider_end_mute_spinner_ends_respects_toggle_and_preserves_hit_spinner_ends() {
    // Source hits spinner 2's end at 4000 ms (with finish at 90%), does NOT hit spinner 1's end at 2000 ms.
    let source = test_map("256,192,4000,1,4,0:0:0:90:");
    let target = test_map(concat!("256,192,1000,8,0,2000,0:0:0:0:\r\n", "256,192,3000,8,0,4000,0:0:0:0:",));

    // With mute_spinner_ends: false (default), neither spinner end is muted.
    let off = CopyOptions {
        slider_end_mute: SliderEndMuteOptions { enabled: true, min_beats: 0.5, mute_spinner_ends: false, only_unhit: true, divisors: Vec::new() },
        ..CopyOptions::default()
    };
    let plan_off = run_plan(&source, &target, &off);
    assert_eq!(plan_off.muted, 0);
    let m_off = moment_volumes(&plan_off.file);
    assert_eq!(m_off.iter().find(|m| (m.0 - 2000.0).abs() < 1.0).unwrap().2, 60);

    // With mute_spinner_ends: true, un-hit spinner 1 end (2000 ms) is muted to 5%,
    // while hit spinner 2 end (4000 ms) keeps its matched finish at 90%.
    let on = CopyOptions {
        slider_end_mute: SliderEndMuteOptions { enabled: true, min_beats: 0.5, mute_spinner_ends: true, only_unhit: true, divisors: Vec::new() },
        ..CopyOptions::default()
    };
    let plan_on = run_plan(&source, &target, &on);
    assert_eq!(plan_on.muted, 1);
    let m_on = moment_volumes(&plan_on.file);
    let spin1 = m_on.iter().find(|m| (m.0 - 2000.0).abs() < 1.0).unwrap();
    assert_eq!(spin1.2, 5);
    let spin2 = m_on.iter().find(|m| (m.0 - 4000.0).abs() < 1.0).unwrap();
    assert_eq!(spin2.2, 90);
    assert!(spin2.3.iter().any(|l| matches!(l, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Finish), .. })));
}

#[test]
fn fallback_sound_applies_only_to_unmatched_objects_and_clamps_volume() {
    let source_bytes =
        concat!("osu file format v14\n", "[General]\nMode:0\n", "[TimingPoints]\n0,500,4,1,0,100,1,0\n", "[HitObjects]\n", "256,192,1000,1,8,3:3:0:85:\n",);
    let target_bytes = concat!(
        "osu file format v14\n",
        "[General]\nMode:0\n",
        "[TimingPoints]\n0,500,4,1,0,100,1,0\n",
        "[HitObjects]\n",
        "256,192,1000,1,0,0:0:0:90:\n",
        "256,192,2000,1,0,1:0:0:90:\n",
    );
    let source_file = OsuFile::read(source_bytes.as_bytes().to_vec()).file;
    let target_file = OsuFile::read(target_bytes.as_bytes().to_vec()).file;

    // With fallback_sound: Some(Soft Normal @ 60%), matched object at 1000ms keeps Drum Clap @ 85%,
    // while unmatched object at 2000ms gets Soft Normal @ 60%.
    let opts_with_fallback = CopyOptions {
        mode: CopyMode::OverwriteEverything,
        fallback_sound: Some(FallbackSound::new(SampleSet::Soft, Hitsound::Normal, 60)),
        ..CopyOptions::default()
    };
    let plan = run_plan(&source_file, &target_file, &opts_with_fallback);
    assert_eq!(plan.matched, 1);
    assert_eq!(plan.fallback_applied, 1);
    let result_hits = dec(&plan.file);
    let m0 = &result_hits.moments()[0];
    assert_eq!(m0.volume(), 85);
    assert!(m0.hits().any(|h| matches!(h, SampleIdentity::Standard { set: SampleSet::Drum, sound: Sound::Hit(Hitsound::Clap), .. })));
    let m1 = &result_hits.moments()[1];
    assert_eq!(m1.volume(), 60);
    let m1_hits: Vec<_> = m1.hits().cloned().collect();
    assert_eq!(m1_hits, vec![hitnormal(SampleSet::Soft, 0)]);

    // With fallback_sound: None, unmatched object at 2000ms stays untouched (Normal @ 90%).
    let opts_no_fallback = CopyOptions { mode: CopyMode::OverwriteOnlyDefined, fallback_sound: None, ..CopyOptions::default() };
    let plan_none = run_plan(&source_file, &target_file, &opts_no_fallback);
    assert_eq!(plan_none.fallback_applied, 0);
    let result_none = dec(&plan_none.file);
    let m1_none = &result_none.moments()[1];
    assert_eq!(m1_none.volume(), 90);
    let m1_none_hits: Vec<_> = m1_none.hits().cloned().collect();
    assert_eq!(m1_none_hits, vec![hitnormal(SampleSet::Normal, 0)]);

    // Volume clamps to 5..=100 (respecting dawsu!'s 5% floor) both via new() and serde.
    assert_eq!(FallbackSound::new(SampleSet::Drum, Hitsound::Normal, 0).volume, MINIMUM_PLAYED_VOLUME);
    assert_eq!(FallbackSound::new(SampleSet::Drum, Hitsound::Normal, 150).volume, 100);
    let low: FallbackSound = serde_json::from_str(r#"{"set":"soft","sound":"normal","volume":1}"#).unwrap();
    assert_eq!(low.volume, MINIMUM_PLAYED_VOLUME);
    let high: FallbackSound = serde_json::from_str(r#"{"set":"soft","sound":"normal","volume":200}"#).unwrap();
    assert_eq!(high.volume, 100);
}

#[test]
fn never_silent_hitnormals_preserves_additions_when_paired_with_silent_normal() {
    // Source moment at 1000ms has normal-hitnormal2 (silent) + normal-hitclap2 (audible).
    let source_bytes = concat!(
        "osu file format v14\r\n",
        "[General]\r\nMode:0\r\n",
        "[TimingPoints]\r\n0,500,4,1,2,80,1,0\r\n",
        "[HitObjects]\r\n256,192,1000,1,8,1:1:2:80:\r\n",
    );
    let target = test_map("256,192,1000,1,0,0:0:0:60:");
    let source_file = OsuFile::read(source_bytes.as_bytes().to_vec()).file;
    let folder = vec!["normal-hitnormal2.wav".to_string(), "normal-hitclap2.wav".to_string()];
    let Decompiled::Done(source_hits) = decompile(&source_file, &folder, &|| false, &mut |_, _| {}) else {
        panic!("decompile source");
    };
    let options = CopyOptions { never_silent_hitnormals: true, ..CopyOptions::default() };
    let CopyOutcome::Targets(mut outcomes) = copy_hitsounds_with_silence(
        &source_hits,
        &source_file,
        std::slice::from_ref(&target),
        &folder,
        &options,
        &mut |file| file.eq_ignore_ascii_case("normal-hitnormal2.wav"),
        &|| false,
        &mut |_, _| {},
    ) else {
        panic!("copy outcome");
    };
    let TargetOutcome::Planned(plan) = outcomes.remove(0) else {
        panic!("target planned");
    };
    assert_eq!(plan.kept_from_silent, 0, "moment with audible clap must not be dropped as silent");
    let Decompiled::Done(result_hits) = decompile(&plan.file, &folder, &|| false, &mut |_, _| {}) else {
        panic!("decompile result");
    };
    assert!(
        result_hits.moments()[0].hits().any(|h| matches!(h, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Clap), .. })),
        "clap addition must be preserved when paired with a silent hitnormal"
    );
}

#[test]
fn addition_only_normal_preserves_gain_override_alignment() {
    // Source moment has whistle (vol 50) + clap (vol 90), no hitnormal.
    let source_file = test_map("256,192,1000,1,10,0:0:0:70:");
    let target = test_map("256,192,1000,1,0,0:0:0:60:");
    let Decompiled::Done(mut source_hits) = decompile(&source_file, &[], &|| false, &mut |_, _| {}) else {
        panic!("decompile source");
    };
    let whistle = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Whistle), index: CustomIndex::new(1) };
    let clap = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(1) };
    let id = MomentId(0);
    set_moment(&mut source_hits, id, &[whistle.clone(), clap.clone()], 70);
    source_hits.set_hit_volume(id, &whistle, 50);
    source_hits.set_hit_volume(id, &clap, 90);

    let options = CopyOptions { addition_only_normal: AdditionOnlyNormal::AdditionsSet, ..CopyOptions::default() };
    let CopyOutcome::Targets(mut outcomes) =
        copy_hitsounds(&source_hits, &source_file, std::slice::from_ref(&target), &[], &options, &|| false, &mut |_, _| {})
    else {
        panic!("copy outcome");
    };
    let TargetOutcome::Planned(plan) = outcomes.remove(0) else {
        panic!("target planned");
    };
    // Different volumes on same moment should produce a mix problem whose layers carry the exact aligned gains.
    let mix_layers = plan.problems.iter().find_map(|p| match &p.kind {
        crate::ProblemKind::NeedsSampleMix(layers) => Some(layers),
        _ => None,
    });
    let layers = mix_layers.expect("expected mix problem for differing per-hit volumes");
    let whistle_vol = layers.iter().find(|(l, _)| matches!(l, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Whistle), .. })).map(|(_, v)| *v);
    let clap_vol = layers.iter().find(|(l, _)| matches!(l, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Clap), .. })).map(|(_, v)| *v);
    assert_eq!(whistle_vol, Some(50), "whistle volume override must stay 50");
    assert_eq!(clap_vol, Some(90), "clap volume override must stay 90");
}

#[test]
fn the_sound_for_objects_without_a_hit_leaves_kept_objects_and_the_5_percent_alone() {
    let source = test_map("256,192,1000,1,8,0:0:0:0:");
    let target = test_map("100,100,1000,1,0,0:0:0:0:\r\n100,100,2000,1,4,0:0:0:80:\r\n100,100,3000,1,0,0:0:0:5:");
    let options = |mode| CopyOptions {
        mode,
        fallback_sound: Some(FallbackSound::new(SampleSet::Soft, Hitsound::Normal, 60)),
        always_preserve_5_volume: true,
        ..CopyOptions::default()
    };
    let keep = run_plan(&source, &target, &options(CopyMode::OverwriteOnlyDefined));
    let (before, after) = (moment_volumes(&target), moment_volumes(&keep.file));
    assert_eq!((keep.fallback_applied, &after[1..]), (0, &before[1..]), "objects without a hit keep their own sound");

    let overwrite = moment_volumes(&run_plan(&source, &target, &options(CopyMode::OverwriteEverything)).file);
    assert_eq!((overwrite[1].2, &overwrite[1].3), (60, &vec![hitnormal(SampleSet::Soft, 0)]));
    assert_eq!(overwrite[2].2, 5, "the mapper made this one silent");
}

#[test]
fn muting_without_copying_hitsounds_takes_no_sound_away() {
    let source = test_map("256,192,5000,1,0,0:0:0:0:");
    let length = 1.4 * 100.0 * 0.75;
    let target = test_map(&format!("100,100,1000,2,0,L|300:100,1,{length},0|4,0:0|0:0,0:0:0:0:\r\n100,100,2000,2,0,L|300:100,1,{length},0|0,0:0|0:0,0:0:0:0:"));
    for mode in [CopyMode::OverwriteEverything, CopyMode::OverwriteOnlyDefined] {
        let options = CopyOptions {
            mode,
            copy_hitsounds: false,
            slider_end_mute: SliderEndMuteOptions { enabled: true, min_beats: 0.5, mute_spinner_ends: false, only_unhit: false, divisors: Vec::new() },
            ..CopyOptions::default()
        };
        let plan = run_plan(&source, &target, &options);
        let (before, after) = (moment_volumes(&target), moment_volumes(&plan.file));
        assert_eq!(after[1].3, before[1].3, "the finish on the first end");
        assert_eq!((plan.muted, after[1].2, after[3].2), (1, 60, 5));
    }
}

use super::*;

#[test]
fn index_2_looks_only_for_the_numbered_file_then_the_bare_name() {
    let s = LegacySample::legacy(HIT_CLAP, Some("soft"), 50, false, 2, false);
    assert_eq!(s.legacy_lookup_names(true), vec!["Gameplay/soft-hitclap2", "soft-hitclap2", "hitclap"]);
    assert_eq!(s.legacy_lookup_names(false), vec!["Gameplay/soft-hitclap", "soft-hitclap", "Gameplay/hitclap", "hitclap", "hitclap"]);
}

#[test]
fn a_file_sample_tries_the_file_then_its_name_without_extension() {
    let s = LegacySample::file("dir/sub sample.ogg", 40);
    assert_eq!(&s.lookup_names()[..2], &["dir/sub sample.ogg".to_string(), "dir/sub sample".to_string()]);
}

#[test]
fn additions_without_a_normal_flag_make_a_layered_hitnormal() {
    let bank = SampleBankInfo::default();
    let samples = convert_sound_type(CLAP, &bank);
    assert_eq!(samples.len(), 2);
    assert!(samples[0].is_layered);
    assert_eq!(samples[1].name, HIT_CLAP);
    assert!(!convert_sound_type(0, &bank)[0].is_layered);
}

#[test]
fn applying_a_point_fills_what_the_object_left_open() {
    let s = LegacySample::legacy(HIT_NORMAL, None, 0, true, 0, false);
    let p = SamplePointData { time: 0.0, raw_bank: Some(2), bank: "soft".into(), volume: 60, custom_sample_bank: 3 };
    let a = s.apply(Some(&p));
    assert_eq!((a.bank.as_str(), a.volume, a.suffix.as_deref(), a.bank_specified), ("soft", 60, Some("3"), true));
}

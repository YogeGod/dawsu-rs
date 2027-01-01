use super::*;

#[test]
fn a_hit_asks_for_its_files_in_the_order_of_lazer() {
    let s = LegacySample::legacy(HIT_CLAP, Some("soft"), 50, false, 2, false);
    assert_eq!(s.legacy_lookup_names(true), vec!["Gameplay/soft-hitclap2", "soft-hitclap2", "hitclap"]);
    assert_eq!(s.legacy_lookup_names(false), vec!["Gameplay/soft-hitclap", "soft-hitclap", "Gameplay/hitclap", "hitclap", "hitclap"]);

    // A named file, then its name without the extension.
    let s = LegacySample::file("dir/sub sample.ogg", 40);
    assert_eq!(&s.lookup_names()[..2], &["dir/sub sample.ogg".to_string(), "dir/sub sample".to_string()]);

    // An addition alone brings a layered hitnormal.
    let bank = SampleBankInfo::default();
    let samples = convert_sound_type(CLAP, &bank);
    assert_eq!(samples.len(), 2);
    assert!(samples[0].is_layered);
    assert_eq!(samples[1].name, HIT_CLAP);
    assert!(!convert_sound_type(0, &bank)[0].is_layered);

    // The timing line fills what the object left open.
    let s = LegacySample::legacy(HIT_NORMAL, None, 0, true, 0, false);
    let p = SamplePointData { time: 0.0, raw_bank: Some(2), bank: "soft".into(), volume: 60, custom_sample_bank: 3 };
    let a = s.apply(Some(&p));
    assert_eq!((a.bank.as_str(), a.volume, a.suffix.as_deref(), a.bank_specified), ("soft", 60, Some("3"), true));
}

use super::*;

#[test]
fn exported_combination_keys_match_csharp_default_json_encoding() {
    let labels = [r#"abc+def \"sna"re é"#.to_string()];
    let encoded = legacy_key(&labels);
    assert_eq!(encoded, r#"["abc\u002Bdef \\\u0022sna\u0022re \u00E9"]"#);
    assert_eq!(serde_json::from_str::<Vec<String>>(&encoded).unwrap(), labels);
}

/// Pins Export's paired samples byte for byte, so Save's merge per role sharing the renderer
/// cannot change them (hash taken on e97f6b5, before the change). Retaken 2026-11-20: the
/// 2000 ms moment has no hitnormal, so its silent soft-hitnormal6.wav is no longer written
/// (Yoge's rule, as Save), and its circle keeps its own normal set, so the skin's hitnormal
/// plays as normal (line `2:0:6` became `0:2:6`). Retaken 2026-12-09: generated hitsound
/// diffs now set `StackLeniency: 0` in `[General]`; all 5 paired WAV digests and every other
/// `.osu` line remain byte-identical.
#[test]
fn export_pair_samples_output_is_unchanged() {
    use dawsu_foundation::{CustomIndex, digest::sha256_hex};
    let scratch = dawsu_test_support::Scratch::new("export-pair-golden");
    let map = scratch.path("Artist - Song (Mapper) [Hard].osu");
    std::fs::write(&map, b"osu file format v14\n[General]\nMode:0\n[Metadata]\nVersion:Hard\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,1:0:2:50:\n256,192,2000,1,0,1:0:2:50:\n").unwrap();
    for (name, frames) in [("normal-hitnormal2.wav", [8192_i16, -4096]), ("soft-hitclap3.wav", [4096, 2048]), ("drum-hitfinish4.wav", [16384, -16384])] {
        let mut wav = b"RIFF\x28\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x04\0\0\0".to_vec();
        wav.extend(frames.iter().flat_map(|v| v.to_le_bytes()));
        std::fs::write(scratch.path(name), wav).unwrap();
    }
    let lane = |set, sound, index| SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: CustomIndex::new(index) };
    let mut d = crate::Document::read(&map).unwrap();
    d.composer.apply("Hits", |h| {
        h.set_moment_state(
            dawsu_hitsounding::MomentId(0),
            50,
            [
                (lane(SampleSet::Normal, Hitsound::Normal, 2), 50),
                (lane(SampleSet::Soft, Hitsound::Clap, 3), 30),
                (lane(SampleSet::Drum, Hitsound::Finish, 4), 80),
            ],
        );
        h.set_moment_state(
            dawsu_hitsounding::MomentId(1),
            50,
            [(lane(SampleSet::Soft, Hitsound::Clap, 3), 50), (lane(SampleSet::Drum, Hitsound::Finish, 4), 50)],
        );
    });
    let settings = ExportSettings { pair_samples: true, ..ExportSettings::default() };
    let plan = crate::output::generate_report_with_options_and_format(
        &crate::output::Source::from_document(&d),
        std::path::Path::new(""),
        Some(&settings),
        None,
        false,
        false,
        crate::MixFormat::Wav16,
        Some(&[]),
        &|| false,
        &mut Vec::new(),
        &mut |_, _| {},
    )
    .unwrap();
    let listing: String = plan.mixes.iter().map(|mix| format!("{}={}\n", mix.path.file_name().unwrap().to_string_lossy(), mix.digest())).collect();
    let target = String::from_utf8(plan.files[0].file.to_bytes()).unwrap();
    // The second circle now has a blank. Keep the original golden for all five other files.
    let blank = format!("normal-hitnormal6.wav={}\n", sha256_hex(&crate::STANDARD_SILENT_WAV));
    assert!(listing.contains(&blank));
    let digest = sha256_hex(format!("{}{target}", listing.replacen(&blank, "", 1)).as_bytes());
    eprintln!("{listing}{target}\n{digest}");
    // Changed 2026-12-11 only by padding the two-frame mixes to 25 ms (checked by turning the
    // padding off, which gives the earlier 564b0643… again); the .osu text is unchanged.
    // Explicit Normal on both generated circles. Replacing just 1:2 with 0:2 on these
    // lines reproduces the previous 775bea5d… digest, including all five WAVs.
    assert!(target.ends_with("[HitObjects]\n256,192,1000,1,12,1:2:5:0:\n256,192,2000,1,12,1:2:6:50:\n"), "{target}");
    assert_eq!(digest, "c76349d440a3256039efcdc41b84f5a563e75652407a76aa99cd45660a297e99");
}

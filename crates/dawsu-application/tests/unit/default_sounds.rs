use super::*;

const SETS: [&str; 3] = ["normal", "soft", "drum"];
const SOUNDS: [&str; 7] = ["hitnormal", "hitwhistle", "hitfinish", "hitclap", "sliderslide", "slidertick", "sliderwhistle"];

#[test]
fn every_set_has_its_hit_and_slider_sounds() {
    for set in SETS {
        for sound in SOUNDS {
            let name = format!("{set}-{sound}.wav");
            let path = path(&name).unwrap_or_else(|| panic!("{name} is shipped"));
            assert_eq!(path.file_name().unwrap(), name.as_str());
            let (_, bytes) = find_sound(&name).unwrap();
            assert_eq!(std::fs::read(&path).unwrap(), bytes, "{name} on disk");
            let clip = dawsu_audio::decode(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(!clip.samples.is_empty() && clip.samples.iter().any(|s| s.abs() > 0.01), "{name} is not silent");
        }
    }
}

#[cfg(feature = "bundle-osu-defaults")]
#[test]
fn the_files_are_the_unchanged_osu_resources_files() {
    // Sizes from `git ls-tree -l 2026.1021.0 osu.Game.Resources/Skins/Legacy/` in ppy/osu-resources.
    let upstream = [
        ("normal-hitnormal.wav", 201_380),
        ("normal-hitwhistle.wav", 213_964),
        ("normal-hitfinish.wav", 300_336),
        ("normal-hitclap.wav", 18_368),
        ("normal-sliderslide.wav", 223_744),
        ("normal-slidertick.wav", 94_284),
        ("normal-sliderwhistle.wav", 67_256),
        ("soft-hitnormal.wav", 145_508),
        ("soft-hitwhistle.wav", 145_548),
        ("soft-hitfinish.wav", 402_392),
        ("soft-hitclap.wav", 19_476),
        ("soft-sliderslide.wav", 103_760),
        ("soft-slidertick.wav", 117_804),
        ("soft-sliderwhistle.wav", 47_580),
        ("drum-hitnormal.wav", 145_508),
        ("drum-hitwhistle.wav", 70_492),
        ("drum-hitfinish.wav", 115_100),
        ("drum-hitclap.wav", 115_528),
        ("drum-sliderslide.wav", 103_760),
        ("drum-slidertick.wav", 68_364),
        ("drum-sliderwhistle.wav", 67_256),
    ];
    for ((name, bytes), (expected, size)) in DEFAULT_SOUNDS.iter().zip(upstream) {
        assert_eq!((*name, bytes.len()), (expected, size));
        assert_eq!(&bytes[..4], b"RIFF", "{name}");
        assert_eq!(&bytes[8..12], b"WAVE", "{name}");
    }
}

#[cfg(not(feature = "bundle-osu-defaults"))]
#[test]
fn synthetic_fallbacks_are_lightweight_valid_wavs() {
    let sounds = fallback_sounds();
    assert_eq!(sounds.len(), 21);
    for (name, bytes) in sounds {
        assert_eq!(&bytes[..4], b"RIFF", "{name}");
        assert_eq!(&bytes[8..12], b"WAVE", "{name}");
        assert!(bytes.len() < 8_192, "{name} should stay lightweight ({} bytes)", bytes.len());
    }
}

#[test]
fn names_match_in_any_letter_case_and_other_names_are_not_shipped() {
    assert_eq!(path("Soft-SliderSlide.WAV").unwrap().file_name().unwrap(), "soft-sliderslide.wav");
    for name in ["soft-hitclap2.wav", "soft-sliderslide2.wav", "taiko-soft-hitnormal.wav", "combobreak.wav", "soft-sliderslide.ogg", "sliderslide.wav", ""] {
        assert_eq!(path(name), None, "{name}");
    }
}

#[test]
fn a_missing_or_changed_file_is_written_again() {
    let (_, drum_tick) = find_sound("drum-slidertick.wav").unwrap();
    let scratch = dawsu_test_support::Scratch::new("default-sounds");
    let folder = scratch.path("sounds");
    let path = path_in(&folder, "drum-slidertick.wav").unwrap();
    assert_eq!(path, folder.join("drum-slidertick.wav"));
    assert_eq!(std::fs::read(&path).unwrap(), drum_tick);
    std::fs::write(&path, b"changed").unwrap();
    assert_eq!(path_in(&folder, "drum-slidertick.wav").unwrap(), path);
    assert_eq!(std::fs::read(&path).unwrap(), drum_tick, "a changed file is written again");
    std::fs::remove_file(&path).unwrap();
    path_in(&folder, "drum-slidertick.wav").unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), drum_tick, "a missing file is written again");
    let left: Vec<_> = std::fs::read_dir(&folder).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(left, ["drum-slidertick.wav"], "no part file is left");
}

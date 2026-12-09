//! osu!'s default hit and slider sounds, optionally shipped inside dawsu!.
//!
//! The default sounds folder from the Preferences comes first, as a player's skin comes before
//! osu!'s own sounds. A sound that folder lacks plays from the fallback copy dawsu! provides, so
//! no default hitnormal, whistle, finish, clap, slide, slider whistle or tick is "Sample
//! unavailable".
//!
//! When compiled with the default `bundle-osu-defaults` feature, the 21 files are unchanged copies
//! of osu!'s classic skin sounds, `Skins/Legacy/` in ppy/osu-resources at tag 2026.1021.0 (commit
//! 46d344264e5938e168cfbbd2c8fab5f572ebeda4): the resources package osu!lazer 131fe72 uses
//! (osu.Game/osu.Game.csproj:42), and the folder its default classic skin reads
//! (osu.Game/Skinning/DefaultLegacySkin.cs:42). They are licensed CC BY-NC 4.0 by ppy Pty Ltd:
//! see `assets/osu-defaults-cc-by-nc/README.md`, `assets/osu-defaults-cc-by-nc/LICENSE.txt`, and
//! `THIRD-PARTY-NOTICES.md`.
//!
//! When compiled without `bundle-osu-defaults` (`--no-default-features`), no CC BY-NC audio assets
//! are embedded; lightweight synthesized in-memory PCM WAV buffers are generated on demand instead.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

#[cfg(feature = "bundle-osu-defaults")]
macro_rules! sound {
    ($name:literal) => {
        ($name, include_bytes!(concat!("../../../assets/osu-defaults-cc-by-nc/", $name)) as &[u8])
    };
}

/// The shipped osu! default sounds by file name: the four hit sounds and the three slider sounds of each set.
#[cfg(feature = "bundle-osu-defaults")]
pub(crate) const DEFAULT_SOUNDS: [(&str, &[u8]); 21] = [
    sound!("normal-hitnormal.wav"),
    sound!("normal-hitwhistle.wav"),
    sound!("normal-hitfinish.wav"),
    sound!("normal-hitclap.wav"),
    sound!("normal-sliderslide.wav"),
    sound!("normal-slidertick.wav"),
    sound!("normal-sliderwhistle.wav"),
    sound!("soft-hitnormal.wav"),
    sound!("soft-hitwhistle.wav"),
    sound!("soft-hitfinish.wav"),
    sound!("soft-hitclap.wav"),
    sound!("soft-sliderslide.wav"),
    sound!("soft-slidertick.wav"),
    sound!("soft-sliderwhistle.wav"),
    sound!("drum-hitnormal.wav"),
    sound!("drum-hitwhistle.wav"),
    sound!("drum-hitfinish.wav"),
    sound!("drum-hitclap.wav"),
    sound!("drum-sliderslide.wav"),
    sound!("drum-slidertick.wav"),
    sound!("drum-sliderwhistle.wav"),
];

#[cfg(not(feature = "bundle-osu-defaults"))]
#[derive(Clone, Copy)]
enum FallbackKind {
    Tone(f32, u32),
    Clap(f32, u32),
}

#[cfg(not(feature = "bundle-osu-defaults"))]
const FALLBACK_SPECS: [(&str, FallbackKind); 21] = [
    ("normal-hitnormal.wav", FallbackKind::Tone(68.0, 36)),
    ("normal-hitwhistle.wav", FallbackKind::Tone(2800.0, 32)),
    ("normal-hitfinish.wav", FallbackKind::Tone(440.0, 48)),
    ("normal-hitclap.wav", FallbackKind::Clap(2400.0, 42)),
    ("normal-sliderslide.wav", FallbackKind::Tone(330.0, 40)),
    ("normal-slidertick.wav", FallbackKind::Tone(1100.0, 18)),
    ("normal-sliderwhistle.wav", FallbackKind::Tone(990.0, 36)),
    ("soft-hitnormal.wav", FallbackKind::Tone(62.0, 36)),
    ("soft-hitwhistle.wav", FallbackKind::Tone(2500.0, 32)),
    ("soft-hitfinish.wav", FallbackKind::Tone(392.0, 48)),
    ("soft-hitclap.wav", FallbackKind::Clap(2100.0, 42)),
    ("soft-sliderslide.wav", FallbackKind::Tone(294.0, 40)),
    ("soft-slidertick.wav", FallbackKind::Tone(988.0, 18)),
    ("soft-sliderwhistle.wav", FallbackKind::Tone(880.0, 36)),
    ("drum-hitnormal.wav", FallbackKind::Tone(56.0, 36)),
    ("drum-hitwhistle.wav", FallbackKind::Tone(3200.0, 32)),
    ("drum-hitfinish.wav", FallbackKind::Tone(330.0, 48)),
    ("drum-hitclap.wav", FallbackKind::Clap(2700.0, 42)),
    ("drum-sliderslide.wav", FallbackKind::Tone(260.0, 40)),
    ("drum-slidertick.wav", FallbackKind::Tone(1040.0, 18)),
    ("drum-sliderwhistle.wav", FallbackKind::Tone(820.0, 36)),
];

#[cfg(not(feature = "bundle-osu-defaults"))]
fn synthesize_pcm_wav(kind: FallbackKind) -> Vec<u8> {
    const SAMPLE_RATE: u32 = 44_100;
    let duration_ms = match kind {
        FallbackKind::Tone(_, ms) | FallbackKind::Clap(_, ms) => ms,
    };
    let frames = (SAMPLE_RATE * duration_ms) / 1000;
    let data_bytes = frames * 2;
    let mut wav = Vec::with_capacity(44 + data_bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes()); // PCM chunk size
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM format
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    wav.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes()); // byte rate
    wav.extend_from_slice(&2u16.to_le_bytes()); // block align
    wav.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    for i in 0..frames {
        let t = i as f32 / SAMPLE_RATE as f32;
        let sample = match kind {
            FallbackKind::Tone(freq_hz, _) => {
                let env = (1.0 - (i as f32 / frames as f32)).powi(2);
                (2.0 * std::f32::consts::PI * freq_hz * t).sin() * env * 14_000.0
            }
            FallbackKind::Clap(freq_hz, _) => {
                // Three spaced transient bursts inside 42 ms so acoustic drum detection hears a clap.
                let ms = t * 1000.0;
                let burst = [2.0_f32, 15.0, 28.0]
                    .iter()
                    .map(|&center| {
                        let d = (ms - center) / 2.2;
                        (-d * d).exp()
                    })
                    .fold(0.0_f32, f32::max);
                let carrier = 0.6 * (2.0 * std::f32::consts::PI * freq_hz * t).sin() + 0.4 * (2.0 * std::f32::consts::PI * (freq_hz * 1.47) * t).sin();
                carrier * burst * 14_000.0
            }
        };
        wav.extend_from_slice(&(sample as i16).to_le_bytes());
    }
    wav
}

#[cfg(not(feature = "bundle-osu-defaults"))]
fn fallback_sounds() -> &'static [(&'static str, Vec<u8>)] {
    static FALLBACKS: OnceLock<Vec<(&'static str, Vec<u8>)>> = OnceLock::new();
    FALLBACKS.get_or_init(|| FALLBACK_SPECS.iter().map(|&(name, kind)| (name, synthesize_pcm_wav(kind))).collect())
}

fn find_sound(file_name: &str) -> Option<(&'static str, &'static [u8])> {
    #[cfg(feature = "bundle-osu-defaults")]
    {
        DEFAULT_SOUNDS.iter().copied().find(|(name, _)| name.eq_ignore_ascii_case(file_name))
    }
    #[cfg(not(feature = "bundle-osu-defaults"))]
    {
        fallback_sounds().iter().find(|(name, _)| name.eq_ignore_ascii_case(file_name)).map(|(name, bytes)| (*name, bytes.as_slice()))
    }
}

/// Returns the in-memory Classic WAV bytes for `file_name` (case-insensitive) without touching disk.
pub(crate) fn sound_bytes(file_name: &str) -> Option<&'static [u8]> {
    find_sound(file_name).map(|(_, bytes)| bytes)
}

fn content_hash() -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    let mut mix = |bytes: &[u8]| {
        for &b in bytes {
            hash = (hash ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    #[cfg(feature = "bundle-osu-defaults")]
    for (name, bytes) in DEFAULT_SOUNDS {
        mix(name.as_bytes());
        mix(bytes);
    }
    #[cfg(not(feature = "bundle-osu-defaults"))]
    for (name, bytes) in fallback_sounds() {
        mix(name.as_bytes());
        mix(bytes);
    }
    hash
}

/// The folder in dawsu!'s own data folder (one per user, never a shared temporary folder) the
/// fallback sounds are written to, so the audio code can read them like any other file. Its name
/// carries a hash of the sounds, so another dawsu! version or build variant never collides.
fn folder() -> &'static PathBuf {
    static FOLDER: OnceLock<PathBuf> = OnceLock::new();
    FOLDER.get_or_init(|| {
        let hash = content_hash();
        crate::data_folder().join(format!("default-sounds-{hash:016x}"))
    })
}

/// The default sound named `file_name` (any letter case, such as `soft-hitclap.wav`), on
/// disk. It is written again when the file is missing or changed. `None` when dawsu! has no
/// default sound by that name, or the folder can't be written.
pub(crate) fn path(file_name: &str) -> Option<PathBuf> {
    path_in(folder(), file_name)
}

fn path_in(folder: &Path, file_name: &str) -> Option<PathBuf> {
    let (name, bytes) = find_sound(file_name)?;
    let target = folder.join(name);
    let intact = || std::fs::read(&target).is_ok_and(|on_disk| on_disk == bytes);
    if intact() {
        return Some(target);
    }
    std::fs::create_dir_all(folder).ok()?;
    // Each writer has its own part file, so two tests or two dawsu! windows never mix bytes.
    static PART: AtomicU64 = AtomicU64::new(0);
    let part = folder.join(format!("{name}.{}-{}.part", std::process::id(), PART.fetch_add(1, Ordering::Relaxed)));
    // `create_new` never follows a link or reuses a file someone else left under that name.
    let written = std::fs::OpenOptions::new().write(true).create_new(true).open(&part).and_then(|mut file| std::io::Write::write_all(&mut file, bytes));
    if written.is_err() {
        let _ = std::fs::remove_file(&part);
        return None;
    }
    let moved = std::fs::rename(&part, &target).is_ok();
    if !moved {
        let _ = std::fs::remove_file(&part);
    }
    (moved || intact()).then_some(target)
}

#[cfg(test)]
mod tests {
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
        for name in ["soft-hitclap2.wav", "soft-sliderslide2.wav", "taiko-soft-hitnormal.wav", "combobreak.wav", "soft-sliderslide.ogg", "sliderslide.wav", ""]
        {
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
}

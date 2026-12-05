//! osu! Ranking Criteria file-format rules for active hitsounds: the container must be WAV or OGG
//! (never MP3) and the sample rate must be at most 48 kHz. Song audio is never passed through here
//! (`audit_folder` skips it before any check runs).

use super::SampleHealthIssue;
use std::path::Path;

/// Highest sample rate osu! Ranking Criteria allow for an active hitsound.
pub const MAX_SAMPLE_RATE_HZ: u32 = 48_000;

/// `SampleRateTooHigh` when `sample_rate` is above 48 kHz; 44.1 and 48 kHz pass.
pub(super) fn sample_rate_issue(sample_rate: u32) -> Option<SampleHealthIssue> {
    (sample_rate > MAX_SAMPLE_RATE_HZ).then_some(SampleHealthIssue::SampleRateTooHigh { hz: sample_rate })
}

/// `Mp3ActiveHitsound` when `path` has an `.mp3` extension (any case). Based on the file name only,
/// so an MP3 is flagged even when it cannot be decoded.
pub(super) fn container_issue(path: &Path) -> Option<SampleHealthIssue> {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("mp3"))
        .then_some(SampleHealthIssue::Mp3ActiveHitsound)
}

/// Lower-case, forward-slash form of a mapset-relative path, for case-insensitive comparison.
pub(super) fn normalize_relative(relative: &str) -> String {
    relative.trim().replace('\\', "/").to_ascii_lowercase()
}

/// Song audio of every `.osu` difficulty in `files` (their `[General] AudioFilename`), normalized
/// with `normalize_relative`. Reads only the `[General]` section; unreadable files are skipped.
pub(super) fn song_audio_files(root: &Path, files: &[String]) -> Vec<String> {
    files
        .iter()
        .filter(|relative| relative.to_ascii_lowercase().ends_with(".osu"))
        .filter_map(|relative| crate::safe_child(root, &relative.replace('\\', "/")).ok())
        .filter_map(|path| audio_filename(&path))
        .map(|song| normalize_relative(&song))
        .collect()
}

fn audio_filename(path: &Path) -> Option<String> {
    use std::io::BufRead;
    let mut reader = std::io::BufReader::new(std::fs::File::open(path).ok()?);
    let mut raw = Vec::new();
    let mut in_general = false;
    loop {
        raw.clear();
        if reader.read_until(b'\n', &mut raw).ok()? == 0 {
            return None;
        }
        let line = String::from_utf8_lossy(&raw);
        let line = line.trim_start_matches('\u{feff}').trim();
        if line.starts_with('[') {
            if in_general {
                return None;
            }
            in_general = line.eq_ignore_ascii_case("[General]");
            continue;
        }
        if in_general
            && let Some((key, value)) = line.split_once(':')
            && key.trim() == "AudioFilename"
        {
            let value = value.trim();
            return (!value.is_empty()).then(|| value.to_owned());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{encode_pcm16_wav, inspect_file, inspect_pcm, inspect_wav_bytes};
    use super::*;
    use std::fs;

    /// 80 ms decaying 180 Hz hit with an immediate transient: healthy at any common rate.
    fn hit_pcm(rate: u32) -> Vec<f32> {
        let frames = (80.0 * f64::from(rate) / 1000.0).round() as usize;
        let mut samples: Vec<f32> = (0..frames)
            .map(|frame| {
                let t = frame as f32 / rate as f32;
                (2.0 * std::f32::consts::PI * 180.0 * t).sin() * (-t * 45.0).exp() * 0.6
            })
            .collect();
        samples[0] = 0.62;
        samples
    }

    fn has_rate_issue(issues: &[SampleHealthIssue]) -> bool {
        issues.iter().any(|i| matches!(i, SampleHealthIssue::SampleRateTooHigh { .. }))
    }

    fn has_mp3_issue(issues: &[SampleHealthIssue]) -> bool {
        issues.contains(&SampleHealthIssue::Mp3ActiveHitsound)
    }

    #[test]
    fn wav_at_96_khz_is_flagged_with_its_rate_and_a_plain_english_warning() {
        let wav = encode_pcm16_wav(&hit_pcm(96_000), 96_000, 1).unwrap();
        let report = inspect_wav_bytes("soft-hitclap.wav", &wav).unwrap();
        assert_eq!(report.issues, vec![SampleHealthIssue::SampleRateTooHigh { hz: 96_000 }]);
        assert_eq!(
            report.warnings(),
            ["soft-hitclap.wav uses a 96 kHz sample rate (above 48 kHz) — osu! plays it, but it may fail osu! Ranking Criteria. Resample it to 44.1 or 48 kHz."]
        );
    }

    #[test]
    fn wav_and_ogg_at_44_1_and_48_khz_have_no_rate_or_mp3_warning() {
        for rate in [44_100, 48_000] {
            let wav = encode_pcm16_wav(&hit_pcm(rate), rate, 1).unwrap();
            let report = inspect_wav_bytes("normal-hitnormal.wav", &wav).unwrap();
            assert!(report.is_healthy(), "{rate} Hz WAV: {:?}", report.issues);

            // Decoded OGG takes the same path with `is_wav = false`.
            let pcm = hit_pcm(rate);
            let ogg = inspect_pcm("normal-hitnormal.ogg", &pcm, rate, 1, 8_000, false);
            assert!(ogg.is_healthy(), "{rate} Hz OGG: {:?}", ogg.issues);
        }
        let hot_ogg = inspect_pcm("drum-hitclap.ogg", &hit_pcm(96_000), 96_000, 1, 8_000, false);
        assert_eq!(hot_ogg.issues, vec![SampleHealthIssue::SampleRateTooHigh { hz: 96_000 }]);
    }

    #[test]
    fn mp3_hitsound_on_disk_is_flagged_with_wav_or_ogg_warning() {
        let scratch = dawsu_test_support::Scratch::new("rc-mp3-hitsound");
        // PCM content behind an `.mp3` name: the rule is about the file type osu! sees.
        let path = scratch.path("soft-hitwhistle.MP3");
        fs::write(&path, encode_pcm16_wav(&hit_pcm(44_100), 44_100, 1).unwrap()).unwrap();
        let report = inspect_file(&path).unwrap();
        assert!(has_mp3_issue(&report.issues), "{:?}", report.issues);
        assert!(!has_rate_issue(&report.issues), "{:?}", report.issues);
        assert_eq!(
            report.warnings(),
            ["soft-hitwhistle.MP3 is an MP3 — osu! plays it, but the Ranking Criteria allow only WAV or OGG hitsounds. Convert it to WAV or OGG."]
        );
    }

    #[test]
    fn mp3_hitsound_is_flagged_even_when_it_cannot_be_decoded() {
        let scratch = dawsu_test_support::Scratch::new("rc-mp3-undecodable");
        let path = scratch.path("normal-hitfinish.mp3");
        fs::write(&path, vec![0x55_u8; 4_096]).unwrap();
        let report = inspect_file(&path).unwrap();
        assert_eq!(
            report.issues,
            vec![SampleHealthIssue::Mp3ActiveHitsound, SampleHealthIssue::Unreadable]
        );
        // Nothing was measured, so no length or peak is reported.
        assert_eq!((report.duration_ms, report.peak, report.impact_ms), (None, None, None));
        assert_eq!(
            report.warnings()[1],
            "normal-hitfinish.mp3 could not be read — its length, timing and loudness were not checked."
        );
    }

    #[test]
    fn audit_skips_the_song_audio_of_every_difficulty_in_the_folder() {
        let scratch = dawsu_test_support::Scratch::new("rc-format-two-songs");
        let osu = |song: &str, version: &str| {
            format!(
                "\u{feff}osu file format v14\r\n[General]\r\nAudioFilename: {song}\r\nMode: 0\r\n[Metadata]\r\nVersion:{version}\r\n[TimingPoints]\r\n0,500,4,1,0,100,1,0\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n"
            )
        };
        let normal = scratch.path("Artist - Song (Mapper) [Normal].osu");
        fs::write(&normal, osu("audio.mp3", "Normal")).unwrap();
        fs::write(scratch.path("Artist - Song (Mapper) [Cut].osu"), osu("Audio-Cut.MP3", "Cut")).unwrap();
        let song = encode_pcm16_wav(&hit_pcm(96_000), 96_000, 2).unwrap();
        fs::write(scratch.path("audio.mp3"), &song).unwrap();
        fs::write(scratch.path("audio-cut.mp3"), &song).unwrap();
        fs::write(
            scratch.path("soft-hitclap.mp3"),
            encode_pcm16_wav(&hit_pcm(44_100), 44_100, 1).unwrap(),
        )
        .unwrap();

        let mut app = crate::Application::headless();
        app.document = Some(crate::Document::read(&normal).unwrap());
        let reports = app.audit_mapset_samples().unwrap();
        let names: Vec<&str> = reports.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["soft-hitclap.mp3"], "{reports:?}");
    }

    #[test]
    fn audit_flags_mp3_and_96_khz_hitsounds_but_never_song_audio() {
        let scratch = dawsu_test_support::Scratch::new("rc-format-audit");
        let map = scratch.path("Artist - Song (Mapper) [Normal].osu");
        fs::write(
            &map,
            b"osu file format v14\n[General]\nAudioFilename: Song.MP3\nMode:0\n[Metadata]\nVersion:Normal\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n",
        )
        .unwrap();
        // Song audio is an MP3 with 96 kHz content (name differs only in case) and must stay silent.
        let song = encode_pcm16_wav(&hit_pcm(96_000), 96_000, 2).unwrap();
        fs::write(scratch.path("song.mp3"), &song).unwrap();
        fs::write(
            scratch.path("normal-hitnormal.wav"),
            encode_pcm16_wav(&hit_pcm(48_000), 48_000, 1).unwrap(),
        )
        .unwrap();
        fs::write(
            scratch.path("soft-hitclap.mp3"),
            encode_pcm16_wav(&hit_pcm(44_100), 44_100, 1).unwrap(),
        )
        .unwrap();
        fs::write(
            scratch.path("drum-hitwhistle.wav"),
            encode_pcm16_wav(&hit_pcm(96_000), 96_000, 1).unwrap(),
        )
        .unwrap();

        let mut app = crate::Application::headless();
        app.document = Some(crate::Document::read(&map).unwrap());
        let mut reports = app.audit_mapset_samples().unwrap();
        reports.sort_by(|a, b| a.name.cmp(&b.name));
        let names: Vec<&str> = reports.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["drum-hitwhistle.wav", "soft-hitclap.mp3"], "{reports:?}");
        assert_eq!(reports[0].issues, vec![SampleHealthIssue::SampleRateTooHigh { hz: 96_000 }]);
        assert!(has_mp3_issue(&reports[1].issues), "{:?}", reports[1].issues);
    }
}

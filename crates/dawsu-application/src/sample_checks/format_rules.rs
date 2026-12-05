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
        let warning = report.warnings().join(" ");
        assert!(
            warning.contains("soft-hitclap.wav") && warning.contains("96 kHz") && warning.contains("48 kHz"),
            "{warning}"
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
        let warning = report.warnings().join(" ");
        assert!(
            warning.contains("soft-hitwhistle.MP3") && warning.contains("MP3") && warning.contains("WAV or OGG"),
            "{warning}"
        );
    }

    #[test]
    fn mp3_hitsound_is_flagged_even_when_it_cannot_be_decoded() {
        let scratch = dawsu_test_support::Scratch::new("rc-mp3-undecodable");
        let path = scratch.path("normal-hitfinish.mp3");
        fs::write(&path, vec![0x55_u8; 4_096]).unwrap();
        let report = inspect_file(&path).unwrap();
        assert_eq!(report.issues, vec![SampleHealthIssue::Mp3ActiveHitsound]);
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

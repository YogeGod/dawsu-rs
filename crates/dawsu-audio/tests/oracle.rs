//! Audio decode parity against osu!lazer's BASS oracle (`tools/lazer-oracle --audio`).
//!
//! Verifies `sample_rate` and `channels` exactly, and `decoded_frames` length and `first_frame_above` onsets within `<= 1.0 ms`
//! across committed synthetic MP3 (Xing/Info-tagged and untagged) and OGG fixtures.

use dawsu_audio::decode;
use dawsu_test_support::{oracle_result, workspace_root};
use std::fs;
use std::path::PathBuf;

const MAX_ONSET_DIFF_MS: f64 = 1.0;

fn audio_fixtures() -> Vec<(String, PathBuf)> {
    let dir = workspace_root().join("tests").join("fixtures").join("audio-oracle");
    let mut files: Vec<(String, PathBuf)> = fs::read_dir(&dir)
        .expect("audio-oracle fixtures folder")
        .map(|e| e.expect("audio-oracle entry").path())
        .filter(|p| matches!(p.extension().and_then(|e| e.to_str()), Some("mp3" | "ogg" | "wav")))
        .map(|p| (p.file_name().unwrap().to_string_lossy().into_owned(), p))
        .collect();
    files.sort();
    files
}

fn first_frame_above(samples: &[f32], channels: usize, threshold: f32) -> Option<usize> {
    samples.chunks_exact(channels).position(|frame| frame.iter().any(|&s| s.abs() > threshold))
}

#[test]
fn decoded_audio_matches_lazer_oracle_within_one_ms() {
    let fixtures = audio_fixtures();
    assert!(fixtures.len() >= 3, "expected synthetic MP3 (Xing + untagged) and OGG fixtures, found {}", fixtures.len());
    let results_dir = workspace_root().join("tests").join("fixtures").join("lazer-oracle-audio");
    let mut failures = Vec::new();

    for (name, path) in fixtures {
        let bytes = fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        let expected = oracle_result(&results_dir, "audio-oracle", &name, &bytes);
        let clip = decode(&path).unwrap_or_else(|e| panic!("decode {name}: {e}"));

        let exp_rate = expected["sample_rate"].as_u64().unwrap() as u32;
        let exp_channels = expected["channels"].as_u64().unwrap() as usize;
        if clip.sample_rate != exp_rate {
            failures.push(format!("{name}: sample_rate ours={} lazer={exp_rate}", clip.sample_rate));
        }
        if clip.channels != exp_channels {
            failures.push(format!("{name}: channels ours={} lazer={exp_channels}", clip.channels));
        }

        let exp_frames = expected["decoded_frames"].as_u64().expect("decoded_frames") as usize;
        let got_frames = clip.samples.len() / clip.channels.max(1);
        let len_diff_ms = (got_frames.abs_diff(exp_frames) as f64) * 1000.0 / f64::from(exp_rate);
        if len_diff_ms > MAX_ONSET_DIFF_MS {
            failures.push(format!("{name}: decoded_frames ours={got_frames} lazer={exp_frames} ({len_diff_ms:.3} ms > {MAX_ONSET_DIFF_MS} ms)"));
        }

        let thresholds = expected["first_frame_above"].as_array().expect("first_frame_above array");
        assert_eq!(thresholds.len(), 4, "{name}: the oracle reports four thresholds (0, 0.0001, 0.001, 0.01)");
        for entry in thresholds {
            let threshold = entry["threshold"].as_f64().unwrap() as f32;
            let exp_frame = entry["frame"].as_u64().map(|f| f as usize);
            let got_frame = first_frame_above(&clip.samples, clip.channels, threshold);
            match (got_frame, exp_frame) {
                (Some(got), Some(exp)) => {
                    let diff_frames = got.abs_diff(exp);
                    let diff_ms = (diff_frames as f64) * 1000.0 / f64::from(exp_rate);
                    if diff_ms > MAX_ONSET_DIFF_MS {
                        failures.push(format!(
                            "{name}: first_frame_above({threshold}) ours={got} lazer={exp} (diff={diff_frames} frames / {diff_ms:.3} ms > {MAX_ONSET_DIFF_MS} ms)"
                        ));
                    }
                }
                (None, None) => {}
                (got, exp) => {
                    failures.push(format!("{name}: first_frame_above({threshold}) ours={got:?} lazer={exp:?}"));
                }
            }
        }
    }

    assert!(failures.is_empty(), "lazer audio oracle parity mismatches:\n{}", failures.join("\n"));
}

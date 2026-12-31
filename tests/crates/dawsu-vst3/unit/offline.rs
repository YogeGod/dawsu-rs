use super::*;
use crate::types::{VelocityExportMode, Vst3DrumHit, plan_vst3_drum_export};
use dawsu_test_support::Scratch;
use std::fs;

#[test]
fn forced_failure_on_second_job_cleans_up_tmp_and_partial_wavs() {
    let scratch = Scratch::new("vst3-offline-drum-export-failure-cleanup");
    let root = scratch.dir();
    let unrelated = root.join("keep-me.wav");
    fs::write(&unrelated, b"unrelated").unwrap();

    let hits = vec![
        Vst3DrumHit { time_ms: 0.0, pitch: 36, volume: 73, name: "Kick".into() },
        Vst3DrumHit { time_ms: 250.0, pitch: 38, volume: 80, name: "Snare".into() },
    ];
    let plan = plan_vst3_drum_export(&hits, VelocityExportMode::default());
    assert_eq!(plan.jobs.len(), 2);

    let mut call_count = 0usize;
    let err = execute_vst3_drum_export_with_options(&plan, root, 44_100, true, None, |_events, raw_path, _opts| {
        call_count += 1;
        if call_count == 1 {
            let mut bytes = Vec::new();
            for sample in [0.5_f32, -0.5, 0.25, -0.25] {
                bytes.extend_from_slice(&sample.to_le_bytes());
            }
            fs::write(raw_path, bytes).unwrap();
            Ok(false)
        } else {
            fs::write(raw_path, b"partial-raw-data").unwrap();
            Err(Vst3Error::Bounce("simulated second job failure".into()))
        }
    })
    .unwrap_err();

    assert!(err.to_string().contains("simulated second job failure"), "{err}");
    let entries: Vec<String> = fs::read_dir(root).unwrap().filter_map(Result::ok).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    assert_eq!(entries, vec!["keep-me.wav".to_string()], "all .f32.tmp and partial WAV files from the failed render must be removed");
}

#[test]
fn drum_export_auto_trim_and_cancel_work_as_configured() {
    let scratch = Scratch::new("vst3-offline-autotrim-cancel");
    let hits = vec![Vst3DrumHit { time_ms: 0.0, pitch: 36, volume: 100, name: "Kick".into() }];
    let plan = plan_vst3_drum_export(&hits, VelocityExportMode::default());

    let render_one = |_events: Vec<MidiEvent>, raw_path: &Path, _opts: &BounceOptions| -> Result<bool, Vst3Error> {
        let mut bytes = Vec::with_capacity(48_000 * 2 * 4);
        for i in 0..48_000usize {
            let s = if i < 12_000 { 0.5 * (i as f32 * 0.05).sin() } else { 0.0 };
            bytes.extend_from_slice(&s.to_le_bytes());
            bytes.extend_from_slice(&s.to_le_bytes());
        }
        fs::write(raw_path, bytes).map_err(|e| Vst3Error::Bounce(e.to_string()))?;
        Ok(false)
    };

    let trimmed_dir = scratch.path("trimmed");
    let untrimmed_dir = scratch.path("untrimmed");
    let cancel = BounceCancelToken::new();
    let trimmed = execute_vst3_drum_export_with_options(&plan, &trimmed_dir, 48_000, true, Some(&cancel), render_one).unwrap();
    let untrimmed = execute_vst3_drum_export_with_options(&plan, &untrimmed_dir, 48_000, false, Some(&cancel), render_one).unwrap();

    let trimmed_clip = dawsu_audio::decode(&trimmed[0].path).unwrap();
    let untrimmed_clip = dawsu_audio::decode(&untrimmed[0].path).unwrap();
    assert!(
        trimmed_clip.samples.len() < untrimmed_clip.samples.len() / 2,
        "auto_trim=true ({} samples) must trim trailing silence compared to auto_trim=false ({} samples)",
        trimmed_clip.samples.len(),
        untrimmed_clip.samples.len()
    );

    cancel.cancel();
    let cancelled = execute_vst3_drum_export_with_options(&plan, &scratch.path("cancelled"), 48_000, true, Some(&cancel), render_one);
    assert!(cancelled.is_err(), "pre-cancelled bounce token must abort drum export");
}

use super::*;

const RATE: u32 = 48_000;

fn drum_hit_pcm(duration_ms: f64, leading_silence_ms: f64, channels: usize) -> Vec<f32> {
    let lead_frames = (leading_silence_ms * f64::from(RATE) / 1000.0).round() as usize;
    let total_frames = (duration_ms * f64::from(RATE) / 1000.0).round() as usize;
    let mut samples = vec![0.0_f32; total_frames * channels];
    for frame in lead_frames..total_frames {
        let t = (frame - lead_frames) as f32 / RATE as f32;
        let env = (-t * 45.0).exp();
        let value = (2.0 * std::f32::consts::PI * 180.0 * t).sin() * env * 0.85;
        for ch in 0..channels {
            samples[frame * channels + ch] = value;
        }
    }
    // Put an immediate crisp transient right at `lead_frames`.
    if lead_frames < total_frames {
        for ch in 0..channels {
            samples[lead_frames * channels + ch] = 0.9;
        }
    }
    samples
}

/// The check of the mapset's sample files that opening the difficulty `map` runs.
pub(super) fn audit_map(map: &Path) -> Vec<SampleHealthReport> {
    let document = crate::Document::read(map).unwrap();
    let song = document.file.value("General", "AudioFilename");
    audit_folder(document.path.parent().unwrap(), &document.files, song.as_deref())
}

#[test]
fn healthy_drum_hit_passes_with_zero_issues() {
    let pcm = drum_hit_pcm(80.0, 0.0, 2);
    let wav = encode_pcm16_wav(&pcm, RATE, 2).unwrap();
    assert!(wav.len() >= MIN_STABLE_BYTES);
    let report = inspect_wav_bytes("normal-hitnormal2.wav", &wav).unwrap();
    assert!(report.is_healthy(), "expected healthy, got {:?}", report.issues);
    assert!(report.duration_ms.unwrap() >= MIN_DURATION_MS);
    assert!(report.impact_ms.unwrap() <= MAX_IMPACT_DELAY_MS);
}

#[test]
fn short_sample_triggers_too_short_and_auto_fix_pads_to_rc_and_stable_minimums() {
    // 10 ms mono @ 48 kHz = 480 frames = 960 data bytes + 44 header = 1004 bytes (< 25 ms AND < 1024 bytes).
    let pcm = drum_hit_pcm(10.0, 0.0, 1);
    let wav = encode_pcm16_wav(&pcm, RATE, 1).unwrap();
    assert!(wav.len() < MIN_STABLE_BYTES);

    let report = inspect_wav_bytes("short-clap.wav", &wav).unwrap();
    assert!(report.issues.iter().any(|i| matches!(i, SampleHealthIssue::TooShort { .. })), "expected TooShort, got {:?}", report.issues);
    assert!(report.issues.iter().any(|i| matches!(i, SampleHealthIssue::TooSmallForStable { .. })), "expected TooSmallForStable, got {:?}", report.issues);

    let fixed = auto_fix_wav_pcm(&pcm, RATE, 1).unwrap();
    assert!(!fixed.replaced_with_silent_wav);
    assert!(fixed.padded_ms > 0.0);
    assert!(fixed.wav.len() >= MIN_STABLE_BYTES);
    let after = inspect_wav_bytes("short-clap.wav", &fixed.wav).unwrap();
    assert!(after.is_healthy(), "fixed sample still has issues: {:?}", after.issues);
    assert!(after.duration_ms.unwrap() >= MIN_DURATION_MS);
}

#[test]
fn leading_15ms_silence_triggers_late_impact_and_auto_fix_trims_without_clipping_transient() {
    let pcm = drum_hit_pcm(90.0, 15.0, 2);
    let wav = encode_pcm16_wav(&pcm, RATE, 2).unwrap();
    let report = inspect_wav_bytes("soft-hitclap2.wav", &wav).unwrap();
    assert!(
        report.issues.iter().any(|i| matches!(i, SampleHealthIssue::LateImpact { impact_ms } if *impact_ms >= 14.5)),
        "expected LateImpact >= 14.5 ms, got {:?}",
        report.issues
    );
    let warnings = report.warnings();
    assert!(warnings[0].contains("soft-hitclap2.wav") && warnings[0].contains("leading silence"), "{warnings:?}");

    let fixed = auto_fix_wav_pcm(&pcm, RATE, 2).unwrap();
    assert!(fixed.trimmed_ms >= 14.0 && fixed.trimmed_ms <= 15.0, "trimmed_ms={}", fixed.trimmed_ms);
    let after = inspect_wav_bytes("soft-hitclap2.wav", &fixed.wav).unwrap();
    assert!(after.is_healthy(), "fixed sample still has issues: {:?}", after.issues);
    assert!(after.impact_ms.unwrap() <= MAX_IMPACT_DELAY_MS);
    // Transient peak (~0.9) must not be clipped away.
    let after_peak = after.peak.unwrap();
    assert!(after_peak >= 0.85, "transient peak was clipped: {after_peak}");
}

#[test]
fn silent_bloated_wav_triggers_non_standard_silence_and_auto_fix_produces_44_byte_wav() {
    let silent = vec![0.0_f32; 48_000 * 2];
    let wav = encode_pcm16_wav(&silent, RATE, 2).unwrap();
    assert!(wav.len() > STANDARD_SILENT_WAV_BYTES);

    let report = inspect_wav_bytes("normal-hitnormal5.wav", &wav).unwrap();
    assert_eq!(report.issues, vec![SampleHealthIssue::NonStandardSilence { bytes: wav.len() }]);

    let fixed = auto_fix_wav_pcm(&silent, RATE, 2).unwrap();
    assert!(fixed.replaced_with_silent_wav);
    assert_eq!(fixed.wav.len(), STANDARD_SILENT_WAV_BYTES);
    let after = inspect_wav_bytes("normal-hitnormal5.wav", &fixed.wav).unwrap();
    assert!(after.is_healthy(), "44-byte blank WAV must be healthy, got {:?}", after.issues);
}

#[test]
fn tiny_non_blank_wav_under_1024_bytes_triggers_too_small_for_stable() {
    // 8 kHz mono, 40 ms -> 320 frames -> 640 data bytes + 44 header = 684 bytes (>= 25 ms, < 1024 bytes).
    let rate = 8_000u32;
    let frames = 320usize;
    let mut pcm = vec![0.0_f32; frames];
    pcm[0] = 0.8;
    pcm[1] = -0.6;
    let wav = encode_pcm16_wav(&pcm, rate, 1).unwrap();
    assert!(wav.len() < MIN_STABLE_BYTES);

    let report = inspect_wav_bytes("tiny-hit.wav", &wav).unwrap();
    assert_eq!(report.issues, vec![SampleHealthIssue::TooSmallForStable { bytes: wav.len() }]);

    let fixed = auto_fix_wav_pcm(&pcm, rate, 1).unwrap();
    assert!(fixed.wav.len() >= MIN_STABLE_BYTES);
    let after = inspect_wav_bytes("tiny-hit.wav", &fixed.wav).unwrap();
    assert!(after.is_healthy(), "{:?}", after.issues);
}

#[test]
fn inspect_file_handles_44_byte_silent_wav_on_disk() {
    let scratch = dawsu_test_support::Scratch::new("rc-silent-44");
    let path = scratch.path("normal-hitnormal2.wav");
    fs::write(&path, silent_wav_44(RATE, 2)).unwrap();
    let report = inspect_file(&path).unwrap();
    assert!(report.is_healthy(), "{:?}", report.issues);
    assert_eq!(report.bytes, STANDARD_SILENT_WAV_BYTES);
}

#[test]
fn audit_mapset_samples_flags_unhealthy_samples_without_mutating_files_and_skips_song() {
    let scratch = dawsu_test_support::Scratch::new("rc-audit-mapset");
    let map = scratch.path("Artist - Song (Mapper) [Normal].osu");
    fs::write(
        &map,
        b"osu file format v14\n[General]\nAudioFilename: song.wav\nMode:0\n[Metadata]\nVersion:Normal\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n",
    )
    .unwrap();

    // Song audio with leading silence must be skipped by sample audit.
    let song_wav = encode_pcm16_wav(&drum_hit_pcm(100.0, 20.0, 2), RATE, 2).unwrap();
    fs::write(scratch.path("song.wav"), &song_wav).unwrap();

    // Healthy hitsound.
    let healthy_wav = encode_pcm16_wav(&drum_hit_pcm(80.0, 0.0, 2), RATE, 2).unwrap();
    fs::write(scratch.path("normal-hitnormal2.wav"), &healthy_wav).unwrap();

    // Unhealthy hitsound (leading 15 ms silence).
    let late_wav = encode_pcm16_wav(&drum_hit_pcm(80.0, 15.0, 2), RATE, 2).unwrap();
    let late_path = scratch.path("soft-hitclap2.wav");
    fs::write(&late_path, &late_wav).unwrap();

    let reports = audit_map(&map);
    assert_eq!(reports.len(), 1, "{reports:?}");
    assert_eq!(reports[0].name, "soft-hitclap2.wav");
    assert!(reports[0].issues.iter().any(|i| matches!(i, SampleHealthIssue::LateImpact { .. })));
    // Existing files on disk are never mutated by audit.
    assert_eq!(fs::read(&late_path).unwrap(), late_wav);
}

#[test]
fn generate_trims_a_late_staged_mix_with_or_without_auto_fix() {
    let scratch = dawsu_test_support::Scratch::new("rc-generate-staged-mix");
    let map = scratch.path("Artist - Song (Mapper) [Hard].osu");
    fs::write(
        &map,
        b"osu file format v14\n[General]\nMode:0\n[Metadata]\nVersion:Hard\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:50:late1.wav\n300,192,1000,1,0,0:0:0:50:late2.wav\n",
    )
    .unwrap();
    let late = encode_pcm16_wav(&drum_hit_pcm(60.0, 15.0, 2), RATE, 2).unwrap();
    fs::write(scratch.path("late1.wav"), &late).unwrap();
    fs::write(scratch.path("late2.wav"), &late).unwrap();

    let doc = crate::Document::read(&map).unwrap();
    let source = crate::output::Source::from_document(&doc);

    // A mix dawsu! makes is always trimmed (owner Q10, 2026-12-10); Export lists the trim.
    let plan_default = crate::output::generate(&source, &|| false).unwrap();
    assert_eq!(plan_default.mixes.len(), 1);
    assert!(plan_default.sample_warnings.is_empty(), "the trimmed mix is healthy, got {:?}", plan_default.sample_warnings);
    let warning_lines = plan_default.sample_warning_lines();
    assert!(warning_lines.iter().any(|line| line.contains("trimmed 15.0 ms of silence")), "{warning_lines:?}");

    // Opt-in (auto_fix = true) gives the same healthy mix.
    let plan_fixed = crate::output::generate_report_with_options_and_format(
        &source,
        Path::new(""),
        None,
        None,
        false,
        true,
        crate::MixFormat::Wav16,
        Some(&[]),
        &|| false,
        &mut Vec::new(),
        &mut |_, _| {},
    )
    .unwrap();
    assert_eq!(plan_fixed.mixes.len(), 1);
    assert!(plan_fixed.sample_warnings.is_empty(), "auto-fixed staged mix should be healthy, got {:?}", plan_fixed.sample_warnings);
}

#[test]
fn true_peak_warning_distinguishes_a_barely_hot_sample_from_the_limit() {
    let warning = |amplitude| {
        let report = inspect_pcm("snare.wav", &[amplitude], RATE, 1, 2048, true);
        report.issues.iter().find(|i| matches!(i, SampleHealthIssue::TruePeakHot { .. })).map(|i| i.plain_english("snare.wav"))
    };
    assert!(warning(MAX_TRUE_PEAK_LINEAR.next_down()).is_none());
    assert!(warning(MAX_TRUE_PEAK_LINEAR).is_none());
    let near = warning(MAX_TRUE_PEAK_LINEAR.next_up()).expect("one step above the limit");
    assert!(near.contains("just above -0.3 dBTP"), "{near}");
    assert!(!near.contains("-0.3 dBTP (above -0.3 dBTP)"), "{near}");
    let loud = warning(1.0).expect("a full-scale peak");
    assert!(loud.contains("snare.wav") && loud.contains("+0.00 dBTP") && loud.contains("-0.3 dBTP"), "{loud}");
}

#[test]
fn true_peak_hot_triggers_for_intersample_overshoot_but_not_healthy_hits() {
    // +0.5 dBTP fs/4 cosine at pi/4 phase: discrete samples sit near +-0.749, below 0 dBFS,
    // while 4x BS.1770 reconstruction peaks near 1.059 (+0.5 dBTP > -0.3 dBTP).
    let frames = (RATE as usize / 10).max(2048); // ~100 ms >= 25 ms
    let amp = 10.0_f32.powf(0.5 / 20.0);
    let samples: Vec<f32> = (0..frames).map(|n| amp * (std::f32::consts::FRAC_PI_2 * n as f32 - std::f32::consts::FRAC_PI_4).cos()).collect();
    let report = inspect_pcm("hot-cymbal.wav", &samples, RATE, 1, 64_000, true);
    let peak = report.peak.unwrap();
    assert!(peak < 0.80, "discrete sample peak should stay well below 0 dBFS, got {peak}");
    assert!(
        report.issues.iter().any(|i| matches!(i, SampleHealthIssue::TruePeakHot { true_peak_dbtp } if *true_peak_dbtp > 0.0)),
        "expected TruePeakHot > 0 dBTP, got {:?}",
        report.issues
    );
    let msg = report.warnings().join(" ");
    assert!(msg.contains("dBTP") && msg.contains("hot-cymbal.wav"), "{msg}");
}

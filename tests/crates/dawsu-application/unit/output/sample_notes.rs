use super::*;

fn note(peak: Option<f32>, notes: MixNotes) -> SampleNote {
    let issues = peak.map(|true_peak_dbtp| SampleHealthIssue::TruePeakHot { true_peak_dbtp }).into_iter().collect();
    SampleNote { file_name: "a.wav".into(), name_is_digits: false, first_use: None, issues, notes }
}

#[test]
fn every_problem_of_a_new_sound_file_is_told_once() {
    // Turned down and still too loud: one warning with both numbers.
    let both = note(Some(-0.2999), MixNotes { quieter_db: 0.7, ..MixNotes::default() });
    assert_eq!(
        both.lines("a.wav"),
        [
            "a.wav: dawsu! already turned it down 0.7 dB. It still peaks just above -0.3 dBTP and may clip during playback. Listen to it. If it crackles, lower its volume."
        ]
    );
    assert!(!both.only_adjusted());

    // One of the two alone says only that.
    let peak = note(Some(0.5), MixNotes::default());
    assert_eq!(
        peak.lines("a.wav"),
        ["a.wav peaks at +0.50 dBTP (above -0.3 dBTP) and may clip during playback. Listen to it. If it crackles, lower its volume."]
    );
    let done = note(None, MixNotes { quieter_db: 1.6, ..MixNotes::default() });
    assert_eq!(done.lines("a.wav"), ["a.wav: dawsu! already turned it down 1.6 dB to prevent clipping. Check that it is still loud enough."]);
    assert!(done.only_adjusted() && !peak.only_adjusted());

    // Other problems stay beside the level.
    let mut all = note(Some(0.5), MixNotes { trimmed_ms: 3.0, late_impact_ms: Some(9.0), quiet: true, quieter_db: 0.05 });
    all.issues.push(SampleHealthIssue::TooShort { duration_ms: 10.0 });
    let lines = all.lines("a.wav");
    assert_eq!(lines.len(), 5, "{lines:?}");
    assert!(lines.iter().all(|line| line.starts_with("a.wav")) && !lines.iter().any(|line| line.contains("already turned")), "{lines:?}");
    assert!(note(None, MixNotes { quieter_db: 0.05, ..MixNotes::default() }).lines("a.wav").is_empty());
}

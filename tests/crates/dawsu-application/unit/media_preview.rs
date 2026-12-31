use super::*;

fn wait_for_preview(app: &mut Application, expected_key: &str) -> MediaPreviewSnapshot {
    crate::tests::poll_until(app, "the preview", |app| app.media_preview_snapshot().is_some_and(|snap| snap.key == expected_key && !snap.loading));
    app.media_preview_snapshot().unwrap()
}

#[test]
fn silent_44_byte_wav_previews_cleanly_without_error() {
    let scratch = dawsu_test_support::Scratch::new("preview-silent-wav");
    let wav = scratch.path("silent.wav");
    let bytes = crate::sample_checks::encode_pcm16_wav(&[], 44_100, 1).unwrap();
    assert_eq!(bytes.len(), 44);
    std::fs::write(&wav, bytes).unwrap();

    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.request_media_preview_file("silent.wav".into(), "silent.wav".into(), wav, None, true);
    let snap = wait_for_preview(&mut app, "silent.wav");
    assert!(snap.error.is_none(), "unexpected error: {:?}", snap.error);
    let outline = snap.outline.expect("silent wav outline");
    assert_eq!(outline.ms, 0.0);
    assert_eq!(outline.peaks.len(), PREVIEW_BARS);
    assert!(!snap.playing);
}

#[test]
fn preview_auto_plays_stops_and_close_document_cancels() {
    let scratch = dawsu_test_support::Scratch::new("preview-owner");
    let wav = scratch.path("snare.wav");
    let samples: Vec<f32> = (0..22_050).map(|i| (i as f32 * 0.05).sin() * 0.6).collect();
    let bytes = crate::sample_checks::encode_pcm16_wav(&samples, 44_100, 1).unwrap();
    std::fs::write(&wav, bytes).unwrap();

    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.request_media_preview_file("snare.wav".into(), "snare.wav".into(), wav, None, true);
    let snap = wait_for_preview(&mut app, "snare.wav");
    assert!(snap.error.is_none());
    assert!(snap.playing, "expected headless preview to be playing");
    assert!(app.media_preview_playback().is_some());

    // Explicit stop clears MediaPreview cleanly.
    app.stop_media_preview();
    assert!(app.media_preview_playback().is_none());

    // Starting again then close_document cancels/stops playback.
    app.play_media_preview();
    assert!(app.media_preview_playback().is_some());
    app.close_document();
    assert!(app.media_preview_playback().is_none());
}

#[test]
fn newer_preview_request_discards_stale_in_flight_decode() {
    let scratch = dawsu_test_support::Scratch::new("preview-stale");
    let a = scratch.path("a.wav");
    let b = scratch.path("b.wav");
    let bytes_a = crate::sample_checks::encode_pcm16_wav(&vec![0.3; 8_820], 44_100, 1).unwrap();
    let bytes_b = crate::sample_checks::encode_pcm16_wav(&vec![0.8; 4_410], 44_100, 1).unwrap();
    std::fs::write(&a, bytes_a).unwrap();
    std::fs::write(&b, bytes_b).unwrap();

    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.request_media_preview_file("a.wav".into(), "a.wav".into(), a, None, false);
    app.request_media_preview_file("b.wav".into(), "b.wav".into(), b, None, false);
    let snap = wait_for_preview(&mut app, "b.wav");
    assert_eq!(snap.key, "b.wav");
    assert!((snap.duration_ms - 100.0).abs() < 2.0, "got {}", snap.duration_ms);
}

use super::*;
fn view(revision: u64) -> View {
    View {
        open: Some(1),
        beatmap_save_revision: revision,
        outcome: Some(BeatmapSaveOutcome::Clean("Saved with backup".into())),
        remind_reload: true,
        status: "Opening next difficulty".into(),
        ..Default::default()
    }
}

#[test]
fn a_written_output_is_announced_once_and_never_asks_for_a_reload() {
    let mut seen = Seen::default();
    seen.observe(view(0));
    for status in [
        "Saved Keysound project.",
        "Saved Keysound project (x.dawsuks).",
        "Saved a copy of the keysounds: x.dawsuks",
        "Saved edited WAV to x.wav",
        "Saved master volume curve (2 points).",
    ] {
        let after = View { status: status.into(), lazer: true, ..view(0) };
        assert_eq!(seen.observe(after.clone()), Some(("Saved", status.into())));
        assert_eq!(seen.observe(after), None);
    }
    for status in [
        "Saved with backup",
        "Saved drum map to x",
        "Saved hit x",
        "Saved the earlier revision. Newer edits are still open.",
        "Save did not complete; edits kept",
    ] {
        assert_eq!(seen.observe(View { status: status.into(), ..view(0) }), None);
    }

    // The same words a second time are a second write.
    for status in ["Saved Keysound project.", "Saved edited WAV to x.wav", "Saved master volume curve (2 point(s))."] {
        let mut seen = Seen::default();
        seen.observe(view(0));
        for output_save_revision in 1..=2 {
            let after = View { status: status.into(), output_save_revision, lazer: true, ..view(0) };
            assert_eq!(seen.observe(after.clone()), Some(("Saved", status.into())));
            assert_eq!(seen.observe(after), None);
        }
    }
}

#[test]
fn a_map_save_is_announced_once_and_a_failed_save_or_a_switch_never() {
    let mut seen = Seen::default();
    assert_eq!(seen.observe(view(1)), None);
    for revision in 2..=3 {
        let (_, body) = seen.observe(view(revision)).unwrap();
        assert!(body.starts_with("Saved with backup") && body.contains("Ctrl+L"));
        assert_eq!(seen.observe(view(revision)), None);
    }
    let (title, body) = seen.observe(View { lazer: true, ..view(4) }).unwrap();
    assert_eq!(title, "Saved to osu!lazer");
    assert!(body.contains("Finish") && !body.contains("Ctrl+L"));
    assert_eq!(seen.observe(View { remind_reload: false, ..view(5) }), Some(("Saved", "Saved with backup".into())));

    // A warning, an error and another difficulty.
    let mut seen = Seen::default();
    seen.observe(view(0));
    for revision in 1..=4 {
        let mut now = view(revision);
        now.error = revision != 3;
        if revision != 1 {
            now.outcome = Some(BeatmapSaveOutcome::Warning("Difficulty saved.".into()));
        }
        assert_eq!(seen.observe(now.clone()), None);
        now.error = false;
        assert_eq!(seen.observe(now), None);
    }
    assert!(seen.observe(view(5)).is_some());
    let switched = View { open: Some(2), ..view(6) };
    assert_eq!(seen.observe(switched.clone()), None);
    assert_eq!(seen.observe(switched), None);
}

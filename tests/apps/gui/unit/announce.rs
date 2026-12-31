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
fn t9_keysound_save_does_not_prompt_reload() {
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
}

#[test]
fn identical_output_saves_announce_once_per_write_without_reload() {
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
fn confirmed_writes_only_once_even_with_identical_status_and_pending_open() {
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
}

#[test]
fn warnings_errors_and_switches_are_consumed_without_replay() {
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

#[test]
fn writes_are_named_by_their_status() {
    assert_eq!(output_announcement("Wrote 3 reviewed files.").map(|t| t.0), Some("Files written"));
    assert_eq!(output_announcement("Wrote 1 reviewed file").map(|t| t.0), Some("Files written"));
    assert_eq!(output_announcement("Exported 2 hitsound-only files to x").map(|t| t.0), Some("Hitsound-only export written"));
    assert_eq!(output_announcement("Exported 1 hitsound-only file to x").map(|t| t.0), Some("Hitsound-only export written"));
    assert_eq!(output_announcement("Exported Artist - Song.osz (1.2 MB)").map(|t| t.0), Some("Exported .osz"));
    assert_eq!(toast_tone("Exported .osz", "Exported Song.osz (12.0 MB / 20.0 MB Bancho limit)"), "success");
    assert_eq!(toast_tone("Exported .osz", "Exported Song.osz (25.0 MB / 20.0 MB Bancho limit — over limit)"), "warning");
    assert_eq!(output_announcement("Savedgame"), None);
    assert_eq!(output_announcement("Wrote files"), None);
}
